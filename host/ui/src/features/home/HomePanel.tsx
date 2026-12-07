import { useCallback, useEffect, useId, useRef, useState, type ComponentType } from "react";
import { Icon } from "../../components/Icon";
import { Panel, SettingRow } from "../../components/Panel";
import { SegmentedControl } from "../../components/SegmentedControl";
import { Switch } from "../../components/Switch";
import { Tooltip } from "../../components/Tooltip";
import { describeError } from "../../service/errors";
import { useService } from "../../state/ServiceProvider";
import { useToast } from "../../state/Toasts";
import { useNotification } from "../../state/useNotification";
import { Menu, MenuItem } from "../imaging/Menu";
import type { PanelProps } from "../feature";
import {
  CLOCK_KEY,
  LOADING_MS,
  MAX_STRIPS,
  addStrip,
  isClockChange,
  isHome,
  isUnknownKey,
  mediaCaption,
  moveStrip,
  offendingSelect,
  removeStrip,
  saveFailure,
  setStripKey,
  statName,
} from "./logic";
import type { Home, HomeSet, StatKey } from "./types";
import styles from "./Home.module.css";

const CLOCK_NOTE = "Kept on the keyboard, the same with every computer.";
const CLOCK_OPTIONS = [
  { value: "24", label: "24-hour" },
  { value: "12", label: "12-hour" },
] as const;

type Err = { strip: number; col: number } | null;

/** A select of the six stat keys (field.md "select"): the Stats page's name, the keyboard's label as the item's caption. */
function StatSelect({
  value,
  keys,
  label,
  error,
  onChange,
}: {
  value: string;
  keys: readonly StatKey[];
  label: string;
  error: boolean;
  onChange: (key: string) => void;
}) {
  const [open, setOpen] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  const name = statName(value, keys);
  return (
    <span className={styles.selectWrap}>
      <button
        ref={button}
        type="button"
        className={`${styles.select} ${error ? styles.selectError : ""}`}
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-label={`${label}: ${name}`}
        aria-invalid={error || undefined}
        title={name}
        onClick={() => setOpen((o) => !o)}
        onKeyDown={(e) => {
          if (e.key === "ArrowDown" || e.key === "ArrowUp") {
            e.preventDefault();
            setOpen(true);
          }
        }}
      >
        <span className={styles.selectValue}>{name}</span>
        <span className={styles.chev}>
          <Icon name="chev" size={14} />
        </span>
      </button>
      {open ? (
        <Menu
          role="listbox"
          label={label}
          className={styles.menuSelect}
          onClose={(refocus) => {
            setOpen(false);
            if (refocus) button.current?.focus();
          }}
        >
          {keys.map((k) => (
            <MenuItem
              key={k.key}
              role="option"
              title={statName(k.key, keys)}
              selected={k.key === value}
              end={<span className={styles.keyLabel}>{k.label}</span>}
              onSelect={() => {
                setOpen(false);
                button.current?.focus();
                if (k.key !== value) onChange(k.key);
              }}
            />
          ))}
        </Menu>
      ) : null}
    </span>
  );
}

/**
 * The "Home screen" panel on the Appearance page: the `appearance` slot, order 200 (docs/contracts/home/README.md "The
 * app (home-ui)", design/screens/desktop/appearance.md, which this follows where the contract differs). The Clock row
 * (the keyboard's own `clock.h12`, through `settings.get` / `settings.set`), Media on Home and the stats strips
 * (`home.get` / `home.set`). `home` notifications keep it current. The page's scope view does not matter: the panel is
 * always this computer's. The sound switches are the Sound panel's.
 */
export const HomePanel: ComponentType<PanelProps> = ({ computer }) => {
  const { client, connection, link } = useService();
  const toast = useToast();
  const uid = useId();
  const linked = link?.state === "linked";

  const [home, setHome] = useState<Home | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [slow, setSlow] = useState(false);
  const [name, setName] = useState<string | null>(null);
  const [error, setError] = useState<Err>(null);
  /** Clock: the keyboard's value (null = not read), whether the firmware has the key. */
  const [h12, setH12] = useState<boolean | null>(null);
  const [clockSupported, setClockSupported] = useState(true);

  const alive = useRef(true);
  const stored = useRef<Home | null>(null);
  const inflight = useRef(0);
  const chain = useRef<Promise<void>>(Promise.resolve());
  const pushed = useRef(false);
  const clockStored = useRef<boolean | null>(null);
  const clockPending = useRef(0);
  const clockChain = useRef<Promise<void>>(Promise.resolve());

  useEffect(() => {
    alive.current = true;
    return () => {
      alive.current = false;
    };
  }, []);

  const adopt = useCallback((h: Home) => {
    stored.current = h;
    if (inflight.current === 0) setHome(h);
  }, []);

  const load = useCallback(async () => {
    setLoadError(null);
    pushed.current = false;
    try {
      const h = await client.homeGet();
      if (!alive.current || pushed.current) return;
      adopt(h);
    } catch (e) {
      if (alive.current) setLoadError(describeError(e));
    }
  }, [client, adopt]);

  useEffect(() => {
    if (connection === "up") void load();
  }, [load, connection]);

  // The computer's name when the page did not give it.
  useEffect(() => {
    if (computer !== null || connection !== "up") return;
    let live = true;
    client.homeComputerName().then((n) => live && setName(n));
    return () => {
      live = false;
    };
  }, [client, computer, connection]);

  useNotification<unknown>("home", (p) => {
    if (!isHome(p)) return;
    pushed.current = true;
    adopt(p);
  });

  // "Loading…" after 300 ms.
  const waiting = !loadError && home === null;
  useEffect(() => {
    if (!waiting) return setSlow(false);
    const t = setTimeout(() => setSlow(true), LOADING_MS);
    return () => clearTimeout(t);
  }, [waiting]);

  // ---- the Clock: the keyboard's own setting ----
  const readClock = useCallback(async () => {
    try {
      const r = await client.settingsGet(CLOCK_KEY);
      if (!alive.current) return;
      setClockSupported(true);
      if (typeof r.value === "boolean" && clockPending.current === 0) {
        clockStored.current = r.value;
        setH12(r.value);
      }
    } catch (e) {
      if (alive.current && isUnknownKey(e)) {
        setClockSupported(false);
        clockStored.current = null;
        setH12(null);
      }
    }
  }, [client]);

  useEffect(() => {
    if (linked) void readClock();
  }, [linked, readClock]);

  // A change made on the keyboard (or by another computer) moves the selection in place.
  useNotification<unknown>("settings_device", (n) => {
    if (!isClockChange(n)) return;
    setClockSupported(true);
    clockStored.current = n.value;
    if (clockPending.current === 0) setH12(n.value);
  });

  const changeClock = (v: "24" | "12") => {
    const on = v === "12";
    setH12(on);
    clockPending.current += 1;
    clockChain.current = clockChain.current.then(async () => {
      try {
        await client.settingsSet(CLOCK_KEY, on);
        clockStored.current = on;
      } catch (e) {
        if (!alive.current) return;
        toast.error(saveFailure(e));
        if (clockPending.current === 1) setH12(clockStored.current);
      } finally {
        clockPending.current -= 1;
      }
    });
  };

  // ---- home.set: each change sends what changed; a refusal puts the controls back to the stored values ----
  const send = (params: HomeSet, shown: Home) => {
    setHome(shown);
    setError(null);
    inflight.current += 1;
    chain.current = chain.current.then(async () => {
      try {
        const h = await client.homeSet(params);
        stored.current = h;
        if (alive.current && inflight.current === 1) setHome(h);
      } catch (e) {
        if (!alive.current) return;
        toast.error(saveFailure(e));
        setError(offendingSelect(e));
        if (inflight.current === 1 && stored.current) setHome(stored.current);
      } finally {
        inflight.current -= 1;
      }
    });
  };
  const sendWidgets = (widgets: Home["widgets"]) => home && send({ widgets }, { ...home, widgets });
  const setMedia = (media: boolean) => home && send({ media }, { ...home, media });

  // ---- render ----
  const who = computer ?? name;
  const head = (
    <Tooltip text="Home screen settings are per computer, except 12 or 24 hour time.">
      <span className={styles.fixed} tabIndex={0}>
        <Icon name="monitor" size={16} />
        <span>{`${who ?? "This computer"} only`}</span>
      </span>
    </Tooltip>
  );

  let body;
  if (loadError) {
    body = (
      <div className={styles.retry} role="alert">
        <p>Could not load: {loadError}</p>
        <button type="button" className="btn small" onClick={() => void load()}>
          Retry
        </button>
      </div>
    );
  } else if (home === null) {
    body = slow ? <p className={styles.loading}>Loading…</p> : null;
  } else {
    const clockOff = !linked || !clockSupported;
    const strips = home.widgets;
    const full = strips.length >= MAX_STRIPS;
    body = (
      <>
        <SettingRow
          label="Clock"
          labelId={`${uid}-clock`}
          caption={linked ? CLOCK_NOTE : "Connect the keyboard to change this."}
          captionId={`${uid}-clock-cap`}
          disabled={clockOff}
        >
          <Tooltip text={CLOCK_NOTE}>
            <span className={`badge ${styles.keyboardPill}`} tabIndex={0}>
              This keyboard
            </span>
          </Tooltip>
          <SegmentedControl
            options={CLOCK_OPTIONS}
            value={h12 === null ? null : h12 ? "12" : "24"}
            onChange={changeClock}
            disabled={!linked && clockSupported}
            refused={linked && !clockSupported}
            reason="Not available yet"
            aria-labelledby={`${uid}-clock`}
          />
        </SettingRow>
        <SettingRow
          label="Media on Home"
          labelId={`${uid}-media`}
          caption={mediaCaption(home.media)}
          captionId={`${uid}-media-cap`}
          as="label"
        >
          <Switch checked={home.media} onChange={setMedia} aria-labelledby={`${uid}-media`} aria-describedby={`${uid}-media-cap`} />
        </SettingRow>
        <div className={styles.strips} role="group" aria-labelledby={`${uid}-strips`}>
          <span id={`${uid}-strips`} className={styles.stripsLabel}>
            Stats strips
          </span>
          {strips.length > 0 ? (
            <div className={styles.grid}>
              {strips.map((s, i) => (
                <div key={i} className={styles.stripRow} role="group" aria-label={`Strip ${i + 1}`}>
                  {s.keys.map((k, c) => (
                    <StatSelect
                      key={c}
                      value={k}
                      keys={home.stat_keys}
                      label={`Strip ${i + 1}, value ${c + 1}`}
                      error={error?.strip === i && error.col === c}
                      onChange={(key) => sendWidgets(setStripKey(strips, i, c, key))}
                    />
                  ))}
                  <span className={styles.fill} />
                  <span className={styles.stripButtons}>
                    <button type="button" className="btn quiet small" aria-label="Move up" title="Move up" disabled={i === 0} onClick={() => sendWidgets(moveStrip(strips, i, -1))}>
                      <Icon name="arrup" size={16} />
                    </button>
                    <button type="button" className="btn quiet small" aria-label="Move down" title="Move down" disabled={i === strips.length - 1} onClick={() => sendWidgets(moveStrip(strips, i, 1))}>
                      <Icon name="arrdn" size={16} />
                    </button>
                    <button type="button" className="btn quiet small" aria-label="Remove" title="Remove" onClick={() => sendWidgets(removeStrip(strips, i))}>
                      <Icon name="x" size={16} />
                    </button>
                  </span>
                </div>
              ))}
            </div>
          ) : null}
          <div className={styles.addRow}>
            <Tooltip text={full ? "Home has room for three strips." : null}>
              <button
                type="button"
                className={`btn small ${styles.add}`}
                aria-disabled={full || undefined}
                onClick={() => {
                  if (!full) sendWidgets(addStrip(strips));
                }}
              >
                <Icon name="plus" size={14} />
                Add strip
              </button>
            </Tooltip>
            {strips.length > 0 ? <span className={styles.note}>While media plays, only the first strip shows.</span> : null}
          </div>
        </div>
      </>
    );
  }

  return (
    <Panel title="Home screen" id="appearance-home" right={head}>
      {body}
    </Panel>
  );
};
