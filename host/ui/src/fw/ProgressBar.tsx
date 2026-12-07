import { useRef } from "react";
import { amountText, percentOf } from "./format";
import styles from "./Flow.module.css";
import type { FwProgress } from "./types";

const SEGMENTS = 24;

/**
 * The line (the amount at the left, the percentage at the right) over a 6 px bar (design/components/desktop/
 * progress-bar.md). It only moves forward within a stage and starts again at 0 in the next one; the bar is
 * segmented (24) or solid by the theme's `bar-style`.
 */
export function ProgressBar({ stage, value, labelledBy }: { stage: string; value: FwProgress; labelledBy: string }) {
  const best = useRef<{ stage: string; done: number }>({ stage, done: 0 });
  if (best.current.stage !== stage) best.current = { stage, done: 0 };
  best.current.done = Math.max(best.current.done, value.done);
  const shown: FwProgress = { done: best.current.done, total: value.total };
  const pct = percentOf(shown);
  const fraction = pct === null ? 0 : Math.min(1, shown.done / shown.total);
  const lit = Math.round(fraction * SEGMENTS);
  return (
    <div className={styles.progress}>
      <div className={styles.progressLine}>
        <span className={styles.amount}>{amountText(shown)}</span>
        {pct !== null ? <span className={styles.percent}>{pct}%</span> : null}
      </div>
      <div
        className={styles.bar}
        role="progressbar"
        aria-labelledby={labelledBy}
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={pct ?? undefined}
        aria-valuetext={pct === null ? undefined : `${pct}%`}
      >
        <span className={styles.segments} aria-hidden="true">
          {Array.from({ length: SEGMENTS }, (_, i) => (
            <i key={i} className={i < lit ? styles.lit : undefined} />
          ))}
        </span>
        <span className={styles.solid} aria-hidden="true">
          <b style={{ width: `${fraction * 100}%` }} />
        </span>
      </div>
    </div>
  );
}
