import { useCallback, useEffect, useId, useRef, useState, type ReactNode } from "react";
import { Icon } from "../../components/Icon";
import { PageHeader } from "../../components/PageHeader";
import { Panel, SettingRow } from "../../components/Panel";
import { SegmentedControl, type SegmentOption } from "../../components/SegmentedControl";
import { Slider } from "../../components/Slider";
import { Stepper, type InvalidReason } from "../../components/Stepper";
import { ConnectingState, ServiceDownState } from "../../components/States";
import { Switch } from "../../components/Switch";
import { Tooltip } from "../../components/Tooltip";
import { ServiceError, describeError } from "../../service/errors";
import { formatElapsed } from "../../service/units";
import { useService } from "../../state/ServiceProvider";
import { useNotification } from "../../state/useNotification";
import { useToast } from "../../state/Toasts";
import { ScopePill } from "../theme/ScopePill";
import { Unlinked } from "./Unlinked";
import {
  DIM_LEVEL_RANGE,
  DISPLAY_LABEL,
  DURATION_RANGES,
  noFullStop,
  rangeText,
  userText,
  whyText,
  type DurationKey,
} from "./policy";
import type {
  DisplayInfo,
  HistoryEvent,
  OnLock,
  OverrideInfo,
  PartialPolicy,
  Policy,
  PowerNotification,
  PowerState,
  Scope,
  UserInfo,
} from "./types";
import styles from "./Sleep.module.css";

export const SLEEP_DEBOUNCE_MS = 500;
/** The brightness slider sends this long after the last change, and at once on release (display-sleep.md). */
export const BRIGHTNESS_DEBOUNCE_MS = 250;
export const KEEP_AWAKE_S = 3600;
export const SAVED_PILL_MS = 2000;
/** "Clearing…" shows this long after the keyboard answered (the pass runs on the keyboard). */
export const CLEARING_MS = 2000;
/** The history shows this many events; "Show more" lists all the service sent (up to 32). */
export const HISTORY_SHORT = 4;

export const WAKE_FIRST = "Wake the keyboard first";
export const OFF_SHORTER = "Never shorter than the dim time";

/** "Every page opens on All computers when the app starts; the choice is remembered per page while it runs." */
let viewMemory: Scope = "global";
/** For tests: the state of a fresh app start. */
export const resetSleepView = () => {
  viewMemory = "global";
};

interface Form {
  dim_after_s: number;
  off_after_s: number;
  touch_awake_s: number;
  static_limit_s: number;
  dim_level: number;
  on_lock: OnLock;
  wake_on_touch: boolean;
  always_on_clock: boolean;
  pixel_shift: boolean;
  /** The slot's level, null while the slot sets none (the keyboard keeps its own). */
  brightness: number | null;
}
type Key = keyof Policy;

const LOCK_OPTIONS: readonly SegmentOption<OnLock>[] = [
  { value: "off", label: "Turn off" },
  { value: "dim", label: "Dim" },
  { value: "stay", label: "Stay on" },
];

function formFromPolicy(p: Policy): Form {
  return {
    dim_after_s: p.dim_after_s,
    off_after_s: p.off_after_s,
    touch_awake_s: p.touch_awake_s,
    static_limit_s: p.static_limit_s,
    dim_level: p.dim_level,
    on_lock: p.on_lock,
    wake_on_touch: p.wake_on_touch,
    always_on_clock: p.always_on_clock,
    pixel_shift: p.pixel_shift,
    brightness: p.brightness ?? null,
  };
}

function valueOf(f: Form, k: Key): number | string | boolean | null {
  return f[k as keyof Form];
}

/**
 * Client-side validation of what the form holds (a typed value that is not a duration, or is out of range, never gets
 * into the form: the stepper reports it). `blocked` keys are not sent (a cross-field error blocks both fields).
 */
function checkForm(f: Form): { errors: Partial<Record<Key, string>>; blocked: Set<Key> } {
  const errors: Partial<Record<Key, string>> = {};
  const blocked = new Set<Key>();
  if (f.off_after_s < f.dim_after_s) {
    errors.off_after_s = OFF_SHORTER;
    blocked.add("off_after_s");
    blocked.add("dim_after_s");
  }
  return { errors, blocked };
}

/** What the page says under a stepper whose typed value was refused. */
const typedMessage = (k: DurationKey, reason: InvalidReason): string => (reason === "format" ? "Enter a whole number of seconds." : `Use ${rangeText(k)}.`);

const isKeyed = (e: unknown): e is ServiceError & { data: { key: string } } =>
  e instanceof ServiceError &&
  e.code === -32602 &&
  typeof (e.data as { key?: unknown } | undefined)?.key === "string";

function clock(ms: number): string {
  return new Date(ms).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", hour12: false });
}

/** What a failed `power.refresh` says (display-sleep.md "Data and actions"); `unavailable`: the firmware cannot do it. */
export function ghostingProblem(e: unknown): { text: string; unavailable: boolean } {
  if (e instanceof ServiceError && e.kind === "rpc") {
    if (e.code === -32003) return { text: "Not available yet", unavailable: true };
    if (e.code === -32001) {
      // `device_msg` carries the device's words; `device_error` is only the name of its ERR code (3 is "busy" for both).
      const msg = (e.data as { device_msg?: unknown } | undefined)?.device_msg;
      if (msg === "busy") return { text: "Clearing is already running", unavailable: false };
      if (msg === "display not on") return { text: WAKE_FIRST, unavailable: false };
    }
  }
  return { text: `Could not clear ghosting: ${describeError(e)}`, unavailable: false };
}

// ---------------------------------------------------------------------------------------------

function Err({ id, text }: { id: string; text?: string }) {
  return text ? (
    <span id={id} className="error-text" role="alert">
      {text}
    </span>
  ) : null;
}

/** The slot to read for a view: the shared one while this computer uses its own (only a service that has slots). */
const slotFor = (v: Scope, a: Scope, sup: boolean): Scope | undefined => (v === "global" && a === "this_computer" && sup ? "global" : undefined);

// ---------------------------------------------------------------------------------------------

type Save = "idle" | "saving" | "saved" | "failed";

function SleepBody({ linked }: { linked: boolean }) {
  const { client, status } = useService();
  const toast = useToast();
  const uid = useId();
  const fid = (k: string) => `${uid}-${k}`;

  const [view, setViewState] = useState<Scope>(viewMemory);
  const [computer, setComputer] = useState<string | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [loaded, setLoaded] = useState(false);
  const [display, setDisplay] = useState<DisplayInfo | null>(null);
  const [user, setUser] = useState<UserInfo | null>(null);
  const [override, setOverride] = useState<OverrideInfo | null>(null);
  /** The scope in effect on this computer, and whether the service answers `slot` (it reported one). */
  const [active, setActive] = useState<Scope>("global");
  const [slotSupport, setSlotSupport] = useState(false);
  const [form, setFormState] = useState<Form | null>(null);
  const formRef = useRef<Form | null>(null);
  const activeRef = useRef<Scope>("global");
  const slotRef = useRef(false);
  const viewRef = useRef<Scope>(view);
  /** A service before gaps1 row 6 has no `brightness` in its policy: the level then goes through settings.set. */
  const legacyRef = useRef(false);
  const [serverErrors, setServerErrors] = useState<Partial<Record<Key, string>>>({});
  /** Typed durations the stepper refused (not a duration, or out of range), with what the page says about them. */
  const [typed, setTyped] = useState<Partial<Record<DurationKey, string>>>({});
  const [save, setSave] = useState<Save>("idle");
  const [history, setHistory] = useState<HistoryEvent[] | null>(null);
  const [historyError, setHistoryError] = useState<string | null>(null);
  const [showAll, setShowAll] = useState(false);
  const [busy, setBusy] = useState(false);
  const [now, setNow] = useState(() => Date.now());
  const [clearing, setClearing] = useState(false);
  const [refreshGone, setRefreshGone] = useState(false);

  const touched = useRef<Set<Key>>(new Set());
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const chain = useRef<Promise<void>>(Promise.resolve());
  const alive = useRef(true);
  const savedTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const clearTimer = useRef<ReturnType<typeof setTimeout> | null>(null);

  const setForm = useCallback((next: Form) => {
    formRef.current = next;
    setFormState(next);
  }, []);

  const markSaved = useCallback(() => {
    setSave("saved");
    if (savedTimer.current) clearTimeout(savedTimer.current);
    savedTimer.current = setTimeout(() => alive.current && setSave((s) => (s === "saved" ? "idle" : s)), SAVED_PILL_MS);
  }, []);

  const loadHistory = useCallback(async () => {
    try {
      const h = await client.powerHistory();
      if (!alive.current) return;
      setHistory(h.events);
      setHistoryError(null);
    } catch (e) {
      if (alive.current) setHistoryError(describeError(e));
    }
  }, [client]);

  const applyLive = useCallback((s: PowerState) => {
    setDisplay(s.display);
    setUser(s.user);
    setOverride(s.override);
    setActive(s.scope);
    activeRef.current = s.scope;
    const sup = s.slot !== undefined;
    setSlotSupport(sup);
    slotRef.current = sup;
  }, []);

  /** Reads the policy the view shows (a second `power.get` with `slot` when the view is the shared one). */
  const loadPolicy = useCallback(
    async (live: PowerState, v: Scope): Promise<boolean> => {
      let policy = live.policy;
      const slot = slotFor(v, live.scope, live.slot !== undefined);
      if (slot) policy = (await client.powerGet(slot)).policy;
      if (!alive.current) return false;
      legacyRef.current = !("brightness" in policy);
      setForm(formFromPolicy(policy));
      touched.current.clear();
      setServerErrors({});
      setTyped({});
      if (legacyRef.current) {
        // The keyboard's own level, as the old Settings screen read it.
        void client.settingsGet("brightness").then(
          (r) => {
            if (!alive.current || typeof r.value !== "number" || touched.current.has("brightness") || !formRef.current) return;
            setForm({ ...formRef.current, brightness: r.value });
          },
          () => {},
        );
      }
      return true;
    },
    [client, setForm],
  );

  const load = useCallback(async () => {
    setLoadError(null);
    try {
      const s = await client.powerGet();
      if (!alive.current) return;
      applyLive(s);
      if (!(await loadPolicy(s, viewRef.current))) return;
      setLoaded(true);
    } catch (e) {
      if (alive.current) setLoadError(describeError(e));
      return;
    }
    void loadHistory();
  }, [client, applyLive, loadPolicy, loadHistory]);

  /** Refreshes the live parts only; leaves the form (and unsaved edits) alone. */
  const refresh = useCallback(async () => {
    try {
      const s = await client.powerGet();
      if (alive.current) applyLive(s);
    } catch {
      /* the next notification or reload will correct it */
    }
  }, [client, applyLive]);

  useEffect(() => {
    alive.current = true;
    void load();
    void client.themeProfileName().then((n) => alive.current && setComputer(n));
    return () => {
      alive.current = false;
      if (savedTimer.current) clearTimeout(savedTimer.current);
      if (clearTimer.current) clearTimeout(clearTimer.current);
    };
  }, [load, client]);

  // The keyboard appearing or going away changes what Now shows and what can be done.
  const firstLink = useRef(true);
  useEffect(() => {
    if (firstLink.current) {
      firstLink.current = false;
      return;
    }
    void refresh();
    if (linked) void loadHistory();
  }, [linked, refresh, loadHistory]);

  /** Re-reads what the view shows (after a view change, or when the scope in effect moved under it). */
  const reloadView = useCallback(
    async (v: Scope) => {
      try {
        const s = await client.powerGet();
        if (!alive.current) return;
        applyLive(s);
        await loadPolicy(s, v);
      } catch (e) {
        if (alive.current) toast.error(`Could not show those settings: ${describeError(e)}`);
      }
    },
    [client, applyLive, loadPolicy, toast],
  );

  // ---- live updates ----
  useNotification<PowerNotification>("power", (p) => {
    if (!p || typeof p !== "object") return;
    if ("display" in p && p.display !== undefined) {
      setDisplay(p.display);
      if (p.display) void loadHistory();
    }
    if (p.user) setUser(p.user);
    if ("override" in p && p.override !== undefined) setOverride(p.override);
    if (p.policy && p.scope) {
      // A change made on the keyboard (brightness), a scope switch, or the echo of our own save.
      const scopeChanged = p.scope !== activeRef.current;
      setActive(p.scope);
      activeRef.current = p.scope;
      if (scopeChanged && formRef.current && slotRef.current) {
        void reloadView(viewRef.current);
      } else if (formRef.current && slotFor(viewRef.current, p.scope, slotRef.current) === undefined) {
        // The view shows the slot in effect: take the new values, keeping the keys being edited.
        const merged: Form = { ...formFromPolicy(p.policy) };
        for (const k of touched.current) (merged as unknown as Record<string, unknown>)[k] = (formRef.current as unknown as Record<string, unknown>)[k];
        setForm(merged);
      }
    }
  });

  // ---- clock for "since" and the override countdown ----
  useEffect(() => {
    const id = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(id);
  }, []);
  const untilMs = override?.until_ms ?? null;
  useEffect(() => {
    if (untilMs !== null && now >= untilMs) {
      setOverride(null);
      void refresh();
    }
  }, [now, untilMs, refresh]);

  // ---- saving ----
  /** Where an edit goes, from the view and the scope in effect (display-sleep.md "Scope on this page"). */
  const target = useCallback((): { scope?: Scope; slot?: Scope } => {
    const v = viewRef.current;
    const a = activeRef.current;
    if (v === "global") return a === "this_computer" && slotRef.current ? { slot: "global" } : {};
    return a === "global" ? { scope: "this_computer" } : {};
  }, []);

  const send = useCallback(
    (partial: PartialPolicy): Promise<void> => {
      const run = async (p: PartialPolicy): Promise<void> => {
        if (Object.keys(p).length === 0) return;
        if (alive.current) setSave("saving");
        if ("brightness" in p && legacyRef.current) {
          const { brightness, ...rest } = p;
          try {
            await client.settingsSet("brightness", brightness);
            if (alive.current && Object.keys(rest).length === 0) markSaved();
          } catch (e) {
            if (alive.current) setSave("failed");
            toast.error(`Could not set brightness: ${describeError(e)}`);
          }
          if (Object.keys(rest).length > 0) await run(rest);
          return;
        }
        try {
          const t = target();
          await client.powerSetPolicy(p, t.scope, t.slot);
          if (!alive.current) return;
          if (t.scope) {
            // The first edit in "<Computer> only" gave this computer its own value.
            setActive(t.scope);
            activeRef.current = t.scope;
          }
          markSaved();
        } catch (e) {
          if (isKeyed(e) && alive.current) {
            const key = e.data.key as Key;
            setServerErrors((cur) => ({ ...cur, [key]: e.message }));
            setSave("failed");
            // The rest of the batch was probably not applied either; try it without the bad key.
            const { [key]: _bad, ...rest } = p;
            void _bad;
            if (Object.keys(rest).length > 0) await run(rest);
            return;
          }
          if (alive.current) setSave("failed");
          toast.error(`Could not save sleep settings: ${describeError(e)}`);
        }
      };
      chain.current = chain.current.then(() => run(partial));
      return chain.current;
    },
    [client, toast, markSaved, target],
  );

  const flush = useCallback((): Promise<void> => {
    if (timer.current) {
      clearTimeout(timer.current);
      timer.current = null;
    }
    const f = formRef.current;
    if (!f || touched.current.size === 0) return chain.current;
    const { errors, blocked } = checkForm(f);
    const partial: Record<string, unknown> = {};
    for (const k of [...touched.current]) {
      if (blocked.has(k) || errors[k]) continue;
      partial[k] = valueOf(f, k);
      touched.current.delete(k);
    }
    return send(partial as PartialPolicy);
  }, [send]);

  // Leaving the screen sends a pending change instead of dropping it.
  useEffect(
    () => () => {
      void flush();
    },
    [flush],
  );

  const edit = (key: Key, next: Form, delay = SLEEP_DEBOUNCE_MS) => {
    setForm(next);
    touched.current.add(key);
    setServerErrors((cur) => {
      if (!(key in cur)) return cur;
      const { [key]: _gone, ...rest } = cur;
      void _gone;
      return rest;
    });
    setSave("idle");
    if (timer.current) clearTimeout(timer.current);
    timer.current = setTimeout(() => {
      timer.current = null;
      void flush();
    }, delay);
  };

  const changeView = async (next: Scope) => {
    if (next === viewRef.current) return;
    await flush();
    viewMemory = next;
    viewRef.current = next;
    setViewState(next);
    // Nothing is applied: the page only reads the slot the view shows.
    await reloadView(next);
  };

  const switchToShared = async () => {
    await flush();
    setSave("saving");
    try {
      const r = await client.powerSetPolicy({}, "global");
      if (!alive.current) return;
      setActive("global");
      activeRef.current = "global";
      setForm(formFromPolicy(r.policy));
      touched.current.clear();
      setServerErrors({});
      setTyped({});
      markSaved();
    } catch (e) {
      if (!alive.current) return;
      setSave("failed");
      toast.error(`Could not switch: ${describeError(e)}`);
    }
  };

  // ---- overrides ----
  const doOverride = async (mode: "awake" | "sleep" | "none") => {
    setBusy(true);
    try {
      if (mode === "awake") await client.powerOverride("awake", KEEP_AWAKE_S);
      else await client.powerOverride(mode);
      await refresh();
    } catch (e) {
      toast.error(`Could not change the override: ${describeError(e)}`);
    } finally {
      if (alive.current) setBusy(false);
    }
  };

  // ---- Clear ghosting ----
  const canClear = linked && display?.state === "on" && !refreshGone && !clearing;
  const clearGhosting = async () => {
    if (!canClear) return;
    try {
      await client.powerRefresh();
      if (!alive.current) return;
      setClearing(true);
      if (clearTimer.current) clearTimeout(clearTimer.current);
      clearTimer.current = setTimeout(() => alive.current && setClearing(false), CLEARING_MS);
    } catch (e) {
      if (!alive.current) return;
      const p = ghostingProblem(e);
      if (p.unavailable) setRefreshGone(true);
      else toast.error(p.text);
    }
  };

  // ---- render ----
  const savePill =
    save === "saving" ? (
      <span className={styles.savePill} role="status">Saving…</span>
    ) : save === "saved" ? (
      <span className={styles.savePill} role="status"><span className={styles.dot} aria-hidden="true" />Saved</span>
    ) : save === "failed" ? (
      <span className={styles.savePill} role="status"><span className={`${styles.dot} ${styles.dotError}`} aria-hidden="true" />Could not save</span>
    ) : null;
  const header = (
    <PageHeader title="Display & Sleep">
      {savePill}
      <ScopePill value={view} computer={computer} disabled={save === "saving"} onChange={(v) => void changeView(v)} />
    </PageHeader>
  );

  if (loadError) {
    return (
      <>
        {header}
        <div className="card" role="alert">
          <p className="error-text">Could not load sleep settings: {loadError}</p>
          <button type="button" className="btn" onClick={() => void load()}>
            Retry
          </button>
        </div>
      </>
    );
  }
  if (!loaded || !form) {
    return (
      <>
        {header}
        <p className="muted" role="status">
          Loading…
        </p>
      </>
    );
  }

  const name = computer ?? "This computer";
  const { errors: clientErrors } = checkForm(form);
  const err = (k: Key) => serverErrors[k] ?? typed[k as DurationKey] ?? clientErrors[k];
  /** A stepper's value: sets the key (and raises Turn off after with Dim after when it would fall below it, in one save). */
  const setDur = (k: DurationKey) => (v: number) => {
    const next: Form = { ...form, [k]: v };
    const raise = k === "dim_after_s" && v > form.off_after_s;
    if (raise) next.off_after_s = v;
    setTyped((cur) => (k in cur || (raise && "off_after_s" in cur) ? { ...cur, [k]: undefined, ...(raise ? { off_after_s: undefined } : {}) } : cur));
    edit(k, next);
    if (raise) touched.current.add("off_after_s");
  };
  const typedFor = (k: DurationKey) => (reason: InvalidReason | null) => setTyped((cur) => ({ ...cur, [k]: reason ? typedMessage(k, reason) : undefined }));
  const dot = display ? (display.state === "on" ? styles.dotOn : display.state === "dim" ? styles.dotDim : styles.dotOff) : styles.dotOff;
  const remaining = untilMs !== null ? Math.max(0, Math.ceil((untilMs - now) / 1000)) : null;

  const differs = view === "global" && active === "this_computer";
  const overrides = view === "this_computer" && active === "this_computer";
  const same = view === "this_computer" && active === "global";
  const interim = differs && !slotSupport;

  const scopeNote = (withAction: boolean): ReactNode => (
    <>
      {differs ? <span className={styles.note}>{name} differs</span> : null}
      {overrides ? <span className={`${styles.note} ${styles.accentText}`}>Overrides all computers</span> : null}
      {same ? <span className={styles.muted}>Same as all computers</span> : null}
      {withAction && differs ? (
        <button type="button" className={styles.small} onClick={() => void changeView("this_computer")}>
          Show
        </button>
      ) : null}
      {withAction && overrides ? (
        <button type="button" className={styles.small} disabled={save === "saving"} onClick={() => void switchToShared()}>
          Use all computers
        </button>
      ) : null}
    </>
  );
  const interimLine = <p className={styles.line}>{name} uses its own settings, so the shared ones are not shown here.</p>;

  // Brightness: the slot's value, or the keyboard's own while the slot has none.
  const statusBrightness = status?.link.device?.status?.brightness ?? null;
  const brightnessValue = form.brightness ?? statusBrightness;
  const setBrightness = (v: number) => edit("brightness", { ...form, brightness: v }, BRIGHTNESS_DEBOUNCE_MS);
  const releaseBrightness = () => {
    if (touched.current.has("brightness")) void flush();
  };

  const ghostTip = !linked || display?.state !== "on" ? WAKE_FIRST : refreshGone ? "Not available yet" : undefined;

  /** A stepper row: the label names the spin button, the caption (or the error that replaces it) describes it. */
  const durationRow = (k: DurationKey, label: string, hint: string, extra: { lowest?: number; disabled?: boolean } = {}) => {
    const e = err(k);
    const shorter = e === OFF_SHORTER;
    const cap = e && !shorter ? <span role="alert">{e}</span> : (shorter ? e : hint);
    return (
      <SettingRow label={label} labelId={`${fid(k)}-label`} caption={cap} captionId={`${fid(k)}-cap`} captionError={Boolean(e)} disabled={extra.disabled}>
        <Stepper
          id={fid(k)}
          aria-labelledby={`${fid(k)}-label`}
          aria-describedby={`${fid(k)}-cap`}
          value={form[k]}
          min={DURATION_RANGES[k].min}
          max={DURATION_RANGES[k].max}
          lowest={extra.lowest}
          invalid={Boolean(e)}
          disabled={extra.disabled}
          onChange={setDur(k)}
          onInvalid={typedFor(k)}
        />
      </SettingRow>
    );
  };
  /** A switch row: the whole row toggles it; a refused key shows its message under the row. */
  const switchRow = (k: "wake_on_touch" | "always_on_clock" | "pixel_shift", label: string, hint: string) => (
    <SettingRow label={label} labelId={`${fid(k)}-label`} caption={serverErrors[k] ? <span role="alert">{serverErrors[k]}</span> : hint} captionId={`${fid(k)}-cap`} captionError={Boolean(serverErrors[k])} as="label">
      <Switch id={fid(k)} aria-labelledby={`${fid(k)}-label`} aria-describedby={`${fid(k)}-cap`} checked={form[k]} onChange={(v) => edit(k, { ...form, [k]: v })} />
    </SettingRow>
  );

  return (
    <>
      {header}
      <div className={styles.page}>
        <div className={styles.col}>
          <Panel title="Brightness" id={fid("brightness")} right={scopeNote(true)}>
            {interim ? (
              interimLine
            ) : (
              <>
                <Slider
                  id={fid("brightness-slider")}
                  aria-label="Brightness"
                  value={brightnessValue}
                  onChange={setBrightness}
                  onCommit={releaseBrightness}
                  invalid={Boolean(err("brightness"))}
                  aria-describedby={err("brightness") ? `${fid("brightness")}-err` : undefined}
                />
                <Err id={`${fid("brightness")}-err`} text={err("brightness")} />
              </>
            )}
          </Panel>

          <Panel title="Sleep" id={fid("policy")} right={scopeNote(false)}>
            {interim ? (
              interimLine
            ) : (
              <>
                {durationRow("dim_after_s", "Dim after", "No activity on the computer or the screen")}
                {durationRow("off_after_s", "Turn off after", form.always_on_clock ? "Then the dim clock shows instead" : OFF_SHORTER, { lowest: form.dim_after_s })}
                <SettingRow label="Dim level" labelId={`${fid("dim_level")}-label`}>
                  <Slider
                    id={fid("dim_level")}
                    aria-labelledby={`${fid("dim_level")}-label`}
                    aria-describedby={err("dim_level") ? `${fid("dim_level")}-err` : undefined}
                    min={DIM_LEVEL_RANGE.min}
                    max={DIM_LEVEL_RANGE.max}
                    segments={12}
                    width={180}
                    value={form.dim_level}
                    invalid={Boolean(err("dim_level"))}
                    onChange={(v) => edit("dim_level", { ...form, dim_level: v })}
                  />
                </SettingRow>
                <Err id={`${fid("dim_level")}-err`} text={err("dim_level")} />
                <SettingRow label="When the computer locks" labelId={`${fid("on_lock")}-label`}>
                  <SegmentedControl
                    id={fid("on_lock")}
                    aria-labelledby={`${fid("on_lock")}-label`}
                    options={LOCK_OPTIONS}
                    value={form.on_lock}
                    onChange={(v) => edit("on_lock", { ...form, on_lock: v })}
                  />
                </SettingRow>
                <Err id={`${fid("on_lock")}-err`} text={err("on_lock")} />
                {switchRow("wake_on_touch", "Wake on touch", "The first touch only wakes the screen")}
                {durationRow(
                  "touch_awake_s",
                  "Stay awake after a touch",
                  form.wake_on_touch ? "" : "Only when wake on touch is on",
                  { disabled: !form.wake_on_touch },
                )}
                {switchRow("always_on_clock", "Always-on clock", "A dim clock that moves, instead of turning off")}
              </>
            )}
          </Panel>

          <Unlinked linked={linked} />
        </div>

        <div className={styles.col}>
          <Panel title="Now" id={fid("now")}>
            <div role="status" aria-live="polite">
              {!linked ? (
                <>
                  <p className={styles.stateLine}>Not connected</p>
                  <p className="muted">The keyboard is not connected.</p>
                </>
              ) : display ? (
                <>
                  <p className={styles.stateLine}>
                    <span className={`${styles.dot} ${dot}`} aria-hidden="true" />
                    <span data-testid="display-state">{DISPLAY_LABEL[display.state]}</span>
                    <span className={styles.since}>
                      since {clock(display.since_ms)} · {formatElapsed((now - display.since_ms) / 1000)}
                    </span>
                  </p>
                  <p>
                    {override === null
                      ? `${whyText(display.why)} No override is on.`
                      : override.mode === "awake"
                        ? remaining !== null
                          ? `Kept awake for another ${formatElapsed(remaining)}. The screen follows the settings again at ${clock(untilMs!)}.`
                          : "Kept awake until you cancel."
                        : "Asleep until the next touch or activity on the computer."}
                  </p>
                </>
              ) : (
                <p className="muted">The keyboard has not reported its screen state yet.</p>
              )}
            </div>
            <dl className="kv" style={{ marginTop: 8 }}>
              <dt>Computer reports</dt>
              <dd data-testid="user-state">{user ? userText(user) : "Unknown"}</dd>
            </dl>
            <div className="row" style={{ marginTop: 12 }}>
              {override ? (
                <button type="button" className="btn" disabled={busy || !linked} onClick={() => void doOverride("none")}>
                  Cancel
                </button>
              ) : (
                <>
                  <button type="button" className="btn" disabled={busy || !linked} onClick={() => void doOverride("sleep")}>
                    <Icon name="moon" size={16} />
                    Sleep now
                  </button>
                  <button type="button" className="btn" disabled={busy || !linked} onClick={() => void doOverride("awake")}>
                    <Icon name="awake" size={16} />
                    Keep awake for 1 hour
                  </button>
                </>
              )}
            </div>

            <h3 className={styles.subhead}>Why did it sleep?</h3>
            {!linked ? (
              <p className="muted">History appears when the keyboard is connected.</p>
            ) : historyError ? (
              <p className="error-text" role="alert">
                Could not load history: {historyError}
              </p>
            ) : history === null ? (
              <p className="muted">Loading…</p>
            ) : history.length === 0 ? (
              <p className="muted">No changes recorded yet.</p>
            ) : (
              <>
                <ol className={styles.history} aria-label="Recent screen changes">
                  {(showAll ? history : history.slice(0, HISTORY_SHORT)).map((h, i) => (
                    <li key={`${h.t_ms}-${i}`} className={styles.historyRow}>
                      <span className={styles.historyTime}>{clock(h.t_ms)}</span>
                      <strong>{DISPLAY_LABEL[h.state]}</strong>
                      <span className={styles.historyWhy}>{noFullStop(whyText(h.why))}</span>
                    </li>
                  ))}
                </ol>
                {!showAll && history.length > HISTORY_SHORT ? (
                  <button type="button" className={styles.small} style={{ marginTop: 8 }} onClick={() => setShowAll(true)}>
                    Show more
                  </button>
                ) : null}
              </>
            )}
          </Panel>

          <Panel title="Screen protection" id={fid("protect")} right={scopeNote(false)}>
            {interim ? (
              interimLine
            ) : (
              <>
                {switchRow("pixel_shift", "Pixel shift", "Moves the picture a few pixels now and then")}
                {durationRow("static_limit_s", "Static content limit", "Then the ambient clock takes over")}
              </>
            )}
            <SettingRow label="Ghosting" labelId={`${fid("ghost")}-label`} caption="Clears faint leftover images in 2 seconds" captionId={`${fid("ghost")}-cap`}>
              <Tooltip text={ghostTip}>
                <button
                  type="button"
                  className="btn small"
                  aria-disabled={!canClear && !clearing ? true : undefined}
                  disabled={clearing}
                  onClick={() => void clearGhosting()}
                >
                  <Icon name="ghosting" size={16} />
                  {clearing ? "Clearing…" : "Clear ghosting"}
                </button>
              </Tooltip>
            </SettingRow>
          </Panel>
        </div>
      </div>
    </>
  );
}

export function Sleep() {
  const { availability } = useService();
  if (availability === "service-down" || availability === "connecting") {
    return (
      <>
        <PageHeader title="Display & Sleep" />
        {availability === "service-down" ? <ServiceDownState /> : <ConnectingState />}
      </>
    );
  }
  // No keyboard: the policy stays editable (the service sends it when the keyboard connects), Now and Clear ghosting do not.
  return <SleepBody linked={availability === "linked"} />;
}
