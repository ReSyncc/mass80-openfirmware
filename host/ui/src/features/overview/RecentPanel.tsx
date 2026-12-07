import { useEffect, useState, type CSSProperties } from "react";
import { Icon } from "../../components/Icon";
import { Btn, LinkButton } from "../../lifecycle/Parts";
import { clockText } from "../../lifecycle/format";
import { describeEntry, type RowWords } from "../activity/words";
import type { ActivityState } from "../activity/useActivity";
import styles from "./Overview.module.css";

function tileStyle(hue: RowWords["tile"]["hue"]): CSSProperties {
  return {
    "--hue": `var(--m80-hue-${hue})`,
    "--hue-fill": `var(--m80-hue-${hue}-fill)`,
    "--hue-edge": `var(--m80-hue-${hue}-edge)`,
  } as CSSProperties;
}

/** "Loading…" only after 300 ms, so a fast answer causes no flicker (panel.md). */
function useAfter(ms: number, on: boolean): boolean {
  const [late, setLate] = useState(false);
  useEffect(() => {
    if (!on) {
      setLate(false);
      return;
    }
    const t = setTimeout(() => setLate(true), ms);
    return () => clearTimeout(t);
  }, [ms, on]);
  return late;
}

/** The Recent panel (overview.md): the five newest activity entries, each worded by its kind. */
export function RecentPanel({ activity, computer, onOpenActivity }: { activity: ActivityState; computer: string | null; onOpenActivity: () => void }) {
  const { entries, error, retry } = activity;
  const loadingLate = useAfter(300, entries === null && error === null);
  return (
    <section className={styles.panel} aria-labelledby="ov-recent" aria-busy={entries === null && error === null ? true : undefined}>
      <div className={styles.head}>
        <h2 id="ov-recent">Recent</h2>
        <span className={styles.headRight}>
          <LinkButton onClick={onOpenActivity}>Activity</LinkButton>
        </span>
      </div>
      {entries === null ? (
        error ? (
          <div className={styles.panelError} role="alert">
            <Icon name="alert" size={16} />
            <span>Could not load recent activity: {error}.</span>
            <Btn small quiet onClick={retry}>
              Try again
            </Btn>
          </div>
        ) : loadingLate ? (
          <p className={styles.muted}>Loading…</p>
        ) : null
      ) : entries.length === 0 ? (
        <p className={styles.empty}>Nothing has happened yet.</p>
      ) : (
        <ul className={styles.list} aria-label="Recent activity">
          {entries.map((e) => {
            const w = describeEntry(e, computer);
            return (
              <li key={e.id} className={styles.item}>
                <span className={`${styles.tile} ${w.tile.tone ? styles[w.tile.tone] : ""}`} style={tileStyle(w.tile.hue)}>
                  <Icon name={w.tile.glyph} size={16} />
                </span>
                <span className={styles.itemText}>
                  <span className={styles.itemTitle} title={w.title}>
                    {w.title}
                  </span>
                  <span className={styles.itemSub} title={w.sub}>
                    {w.sub}
                  </span>
                </span>
                <span className={styles.itemTime}>{clockText(e.t_ms)}</span>
              </li>
            );
          })}
        </ul>
      )}
    </section>
  );
}
