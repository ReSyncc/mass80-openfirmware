import { useCallback, useEffect, useId, useRef, useState } from "react";
import { Panel, SettingRow } from "../../components/Panel";
import { Stepper, type InvalidReason } from "../../components/Stepper";
import { Tooltip } from "../../components/Tooltip";
import { Pill } from "../../lifecycle/Parts";
import { ServiceError, describeError } from "../../service/errors";
import { formatSettingDuration } from "../../service/units";
import { useService } from "../../state/ServiceProvider";
import { useToast } from "../../state/Toasts";
import { useNotification } from "../../state/useNotification";
import { UNLINKED_KEY } from "./policy";
import styles from "./Sleep.module.css";

/**
 * "Without a computer" (display-sleep.md): the keyboard's own `power.unlinked_off_s`, the same with every computer and
 * with no scope. The stepper's top rung "Never" is 0 on the wire; inside the stepper it is `NEVER`, one second past 24 h,
 * so that plus reaches it, End goes to it and a typed value can never be it by accident.
 */
export const UNLINKED_DEBOUNCE_MS = 500;
export const NEVER = 86401;
/** The keyboard's five choices (clock contract K2): 5 min, 15 min, 30 min, 1 h, Never. */
export const UNLINKED_RUNGS: readonly number[] = [300, 900, 1800, 3600, NEVER];
const MIN_S = 60;
const MAX_S = 86400;
const RANGE_TEXT = "Use 1 min to 24 h.";

const toStepper = (wire: number): number => (wire === 0 ? NEVER : wire);
const toWire = (v: number): number => (v === NEVER ? 0 : v);
const words = (v: number): string => (v === NEVER ? "never" : formatSettingDuration(v));
const format = (v: number): string => (v === NEVER ? "Never" : formatSettingDuration(v));

/** A `-32001` with `device_code` 4: a firmware before the clock contract has no such key. */
const isUnknownKey = (e: unknown): boolean =>
  e instanceof ServiceError && e.code === -32001 && (e.data as { device_code?: unknown } | undefined)?.device_code === 4;

type Reading = "loading" | "ok" | "unsupported";

export function Unlinked({ linked }: { linked: boolean }) {
  const { client } = useService();
  const toast = useToast();
  const uid = useId();
  /** The keyboard's value in stepper units; kept (not cleared) while the keyboard is away. */
  const [value, setValue] = useState<number | null>(null);
  const [reading, setReading] = useState<Reading>("loading");
  const [error, setError] = useState<string | null>(null);
  const confirmed = useRef<number | null>(null);
  const pending = useRef<number | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const chain = useRef<Promise<void>>(Promise.resolve());
  const alive = useRef(true);
  const unsupported = useRef(false);

  const take = useCallback((wire: number) => {
    const v = toStepper(wire);
    confirmed.current = v;
    setValue(v);
  }, []);

  const read = useCallback(async () => {
    try {
      const r = await client.settingsGet(UNLINKED_KEY);
      if (!alive.current) return;
      if (typeof r.value === "number") take(r.value);
      unsupported.current = false;
      setReading("ok");
    } catch (e) {
      if (!alive.current) return;
      if (isUnknownKey(e)) {
        unsupported.current = true;
        confirmed.current = null;
        setValue(null);
        setReading("unsupported");
      } else if (confirmed.current === null) {
        setReading("loading");
      }
    }
  }, [client, take]);

  useEffect(() => {
    alive.current = true;
    return () => {
      alive.current = false;
      if (timer.current) clearTimeout(timer.current);
    };
  }, []);

  // Read when the keyboard is there (again): the value lives on the keyboard.
  useEffect(() => {
    if (linked) void read();
  }, [linked, read]);

  // A change made on the keyboard (or by another computer) arrives as `settings_device`; a pending edit of ours stays.
  useNotification<{ key?: string; value?: unknown; outcome?: string }>("settings_device", (n) => {
    if (!n || n.key !== UNLINKED_KEY || typeof n.value !== "number" || n.outcome === "refused") return;
    if (pending.current !== null) return;
    unsupported.current = false;
    setReading("ok");
    setError(null);
    take(n.value);
  });

  const send = (v: number) => {
    chain.current = chain.current.then(async () => {
      try {
        await client.settingsSet(UNLINKED_KEY, toWire(v));
        confirmed.current = v;
      } catch (e) {
        if (!alive.current) return;
        toast.error(`Could not save sleep settings: ${describeError(e)}`);
        // The value goes back to the keyboard's own.
        if (pending.current === null) setValue(confirmed.current);
      }
    });
  };

  const change = (v: number) => {
    if (v !== NEVER && (v < MIN_S || v > MAX_S || v % MIN_S !== 0)) {
      // Typed seconds that are not whole minutes: refused before sending, the value stays.
      setError(RANGE_TEXT);
      return;
    }
    setError(null);
    setValue(v);
    pending.current = v;
    if (timer.current) clearTimeout(timer.current);
    timer.current = setTimeout(() => {
      timer.current = null;
      const p = pending.current;
      pending.current = null;
      if (p !== null) send(p);
    }, UNLINKED_DEBOUNCE_MS);
  };
  // Leaving the page sends a pending change instead of dropping it.
  useEffect(
    () => () => {
      if (timer.current && pending.current !== null) void client.settingsSet(UNLINKED_KEY, toWire(pending.current)).catch(() => {});
    },
    [client],
  );

  const gone = reading === "unsupported";
  const away = !linked;
  const disabled = away || gone;
  const label = "Turn off the screen after";
  const caption = error ? <span role="alert">{error}</span> : "While no computer with the MASS80 service is connected. Touch still wakes it.";
  const stepper = (
    <Stepper
      id={`${uid}-unlinked`}
      aria-labelledby={`${uid}-unlinked-label`}
      aria-describedby={`${uid}-unlinked-cap`}
      value={gone ? null : value}
      min={MIN_S}
      max={NEVER}
      rungs={UNLINKED_RUNGS}
      format={format}
      words={words}
      invalid={Boolean(error)}
      disabled={disabled}
      onChange={change}
      onInvalid={(reason: InvalidReason | null) => setError(reason ? RANGE_TEXT : null)}
    />
  );
  return (
    <Panel
      title="Without a computer"
      id={`${uid}-without`}
      keepTitle
      right={
        <>
          {away ? <span className={styles.headCaption}>Connect the keyboard to change this</span> : null}
          <Pill tip="Kept on the keyboard, the same with every computer.">This keyboard</Pill>
        </>
      }
    >
      <SettingRow label={label} labelId={`${uid}-unlinked-label`} caption={caption} captionId={`${uid}-unlinked-cap`} captionError={Boolean(error)} disabled={disabled}>
        {gone ? (
          <Tooltip text="Not available yet">
            <span tabIndex={0} className={styles.anchor}>
              {stepper}
            </span>
          </Tooltip>
        ) : (
          stepper
        )}
      </SettingRow>
    </Panel>
  );
}
