import type { CSSProperties, ReactNode } from "react";
import { Bar } from "./Bar";
import { Icon } from "./Icon";
import styles from "./StatCard.module.css";

export type StatHue = "blue" | "purple" | "green" | "orange" | "red" | "teal" | "neutral";
/** live: a fresh value; waiting: no sample yet; stale: no sample for 3 intervals; absent: the computer has no such value. */
export type StatState = "live" | "waiting" | "stale" | "absent";

const hueVars = (hue: StatHue): CSSProperties =>
  ({ "--hue": `var(--m80-hue-${hue})`, "--hue-fill": `var(--m80-hue-${hue}-fill)`, "--hue-edge": `var(--m80-hue-${hue}-edge)` }) as CSSProperties;

export const DASH = "—";

/** What stands in the note's place in the states without a live note (stat-card.md "States"). */
function noteFor(state: StatState, note: ReactNode, staleSeconds: number | null): ReactNode {
  if (state === "waiting") return "Waiting for data";
  if (state === "absent") return "Not available";
  if (state === "stale")
    return (
      <>
        <span className={styles.warnDot} aria-hidden="true" />
        No data {staleSeconds ?? 0} s
      </>
    );
  return note;
}

/**
 * The stat of design/components/desktop/stat-card.md: one measured value with its label, note and bar, in the tile style
 * (`glyph` rows or `tinted` cards) and bar style of the theme. A `group`; `summary` is what it reads ("CPU, 12 percent,
 * 3.20 gigahertz, 45 degrees"). Not a control: no focus, no pointer target. `value` and `unit` are strings of at most four
 * characters; `fraction` null draws the track only. In `waiting` and `absent` the value is a dash in muted and the unit
 * is hidden; in `stale` the last values stay in muted and the note is "No data <n> s" beside a warn dot.
 */
export function StatCard({
  label,
  hue,
  state = "live",
  value,
  unit,
  note,
  fraction,
  staleSeconds = null,
  summary,
  first,
}: {
  label: string;
  hue: StatHue;
  state?: StatState;
  value: string;
  unit?: string;
  note?: ReactNode;
  fraction: number | null;
  staleSeconds?: number | null;
  summary: string;
  first?: boolean;
}) {
  const live = state === "live" || state === "stale";
  return (
    <div role="group" aria-label={summary} className={`${styles.card} ${styles[state]} ${first ? styles.first : ""}`} style={hueVars(hue)}>
      <div className={styles.head}>
        <span className={styles.square} aria-hidden="true" />
        <span className={styles.label}>{label}</span>
        <span className={styles.note}>{noteFor(state, note, staleSeconds)}</span>
      </div>
      <div className={styles.valueLine}>
        <span className={styles.value}>{live ? value : DASH}</span>
        {live && unit ? <span className={styles.unit}>{unit}</span> : null}
      </div>
      <Bar size="stat" fraction={live ? fraction : null} className={styles.bar} />
    </div>
  );
}

export interface RateValue {
  value: string;
  unit: string;
}

/** The network stat: two values (up, down), no bar; the second starts at a fixed 144 so the first never moves it. */
export function NetworkCard({
  label,
  state = "live",
  up,
  down,
  staleSeconds = null,
  summary,
  first,
}: {
  label: string;
  state?: StatState;
  up: RateValue | null;
  down: RateValue | null;
  staleSeconds?: number | null;
  summary: string;
  first?: boolean;
}) {
  const block = (arrow: string, tone: "up" | "down", v: RateValue | null) => (
    <div className={`${styles.rate} ${styles[tone]}`}>
      <span className={styles.arrow}>
        <Icon name={arrow} size={20} />
      </span>
      <span className={styles.value}>{v ? v.value : DASH}</span>
      {v ? <span className={styles.unit}>{v.unit}</span> : null}
    </div>
  );
  return (
    <div role="group" aria-label={summary} className={`${styles.card} ${styles.network} ${styles[state]} ${first ? styles.first : ""}`} style={hueVars("orange")}>
      <div className={styles.head}>
        <span className={styles.square} aria-hidden="true" />
        <span className={styles.label}>{label}</span>
        <span className={styles.note}>{noteFor(state, null, staleSeconds)}</span>
      </div>
      <div className={styles.rates}>
        {block("arrup", "up", state === "absent" || state === "waiting" ? null : up)}
        {block("arrdn", "down", state === "absent" || state === "waiting" ? null : down)}
      </div>
    </div>
  );
}

/**
 * The core strip of stat-card.md: one column per core (percent, a vertical bar, the core number), equal widths, a 12 gap,
 * up to 16 to a row. A `list` of "Core 1, 31 percent". `cores` are whole percent; stale draws everything in muted.
 */
export function CoreStrip({ cores, hue = "blue", stale, label = "CPU cores" }: { cores: readonly number[]; hue?: StatHue; stale?: boolean; label?: string }) {
  return (
    <ul className={`${styles.cores} ${stale ? styles.stale : ""}`} aria-label={label} style={{ ...hueVars(hue), gridTemplateColumns: `repeat(${Math.min(16, Math.max(1, cores.length))}, minmax(0, 1fr))` }}>
      {cores.map((c, i) => (
        <li key={i} className={styles.core} aria-label={`Core ${i + 1}, ${c} percent`}>
          <span className={styles.corePercent} aria-hidden="true">{c}%</span>
          <Bar vertical segments={10} fraction={c / 100} className={styles.coreBar} />
          <span className={styles.coreNumber} aria-hidden="true">{i + 1}</span>
        </li>
      ))}
    </ul>
  );
}
