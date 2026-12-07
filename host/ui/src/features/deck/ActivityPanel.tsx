import { Tooltip } from "../../components/Tooltip";
import { Icon } from "../../components/Icon";
import { ResultGlyph } from "./Inspector";
import { MiniTile } from "./Tile";
import { actionLine, clockTime, entryName, resultWords } from "./format";
import { usePlatform } from "./platform";
import { findButton } from "./model";
import { S } from "./strings";
import type { DeckEditor } from "./useDeckEditor";
import styles from "./Activity.module.css";

/** The Activity panel (design/screens/desktop/quick-actions.md "Activity panel"): replaces the inspector. */
export function ActivityPanel({ ed }: { ed: DeckEditor }) {
  const platform = usePlatform();
  return (
    <section className={`card ${styles.panel}`} aria-labelledby="deck-activity-title">
      <div className={styles.head}>
        <h2 id="deck-activity-title">{S.activity}</h2>
        <span className={styles.spacer} />
        <button type="button" className="btn quiet small" onClick={() => void ed.clearLog()}>
          {S.clearLog}
        </button>
        <button type="button" className="btn quiet small" aria-label={S.closeActivity} onClick={() => ed.setPanel("inspector")}>
          <Icon name="x" size={16} />
        </button>
      </div>
      <p className={styles.description}>{S.activityDescription(ed.computer)}</p>
      {ed.log.length === 0 ? (
        <p className="muted">{S.lastRunNone(ed.computer)}</p>
      ) : (
        <ul className={styles.list} aria-label={S.activity}>
          {ed.log.map((e) => {
            const f = findButton(ed.draft, e.button) ?? findButton(ed.baseline, e.button);
            return (
              <Tooltip key={`${e.t_ms}-${e.button ?? "test"}-${e.source}`} text={`${actionLine(e.action, ed.types, platform)}. ${resultWords(e.result, e.detail, e.ms)}`}>
              <li className={styles.row} tabIndex={0}>
                <MiniTile button={f?.button ?? { hue: 0 }} size={28} />
                <div className={styles.what}>
                  <div className={styles.name}>{entryName(e)}</div>
                  <div className={styles.line}>{actionLine(e.action, ed.types, platform)}</div>
                </div>
                <div className={styles.outcome}>
                  <div className={styles.words}>
                    <ResultGlyph result={e.result} />
                    <span>{resultWords(e.result, e.detail, e.ms)}</span>
                  </div>
                  <time className={styles.time}>{clockTime(e.t_ms)}</time>
                </div>
              </li>
              </Tooltip>
            );
          })}
        </ul>
      )}
    </section>
  );
}
