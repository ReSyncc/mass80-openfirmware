import { Tooltip } from "../../components/Tooltip";
import { useEffect, useState } from "react";
import { ConnectingState, ServiceDownState } from "../../components/States";
import { Icon } from "../../components/Icon";
import { PageHeader } from "../../components/PageHeader";
import { useService } from "../../state/ServiceProvider";
import { ActivityPanel } from "./ActivityPanel";
import { DeviceGrid } from "./DeviceGrid";
import { INSPECTOR_ID, Inspector, ResultGlyph } from "./Inspector";
import { PageTabs } from "./PageTabs";
import { entryName, lastRunText } from "./format";
import { gridHolds, misfits } from "./model";
import { PREVIEW_SIZE } from "./geometry";
import { S } from "./strings";
import { useDeckEditor, type DeckEditor } from "./useDeckEditor";
import styles from "./DeckScreen.module.css";

const LOADING_AFTER_MS = 300;

/** The caption under the preview: the delivery caption while it applies, else the plain one (States). */
export function Caption({ ed }: { ed: DeckEditor }) {
  const d = ed.delivery;
  const text =
    d.state === "sending" ? S.captionSending
    : d.state === "failed" ? S.captionFailed(d.message ?? "")
    : d.state === "unsupported" ? S.captionUnsupported
    : d.state === "waiting" ? S.captionWaiting
    : S.captionDelivered;
  return (
    <div className={styles.caption}>
      <span className={d.state === "failed" ? styles.captionError : undefined} data-testid="delivery-caption">{text}</span>
      <span className={styles.size}>{ed.page ? `${ed.page.cols} × ${ed.page.rows}` : ""}</span>
    </div>
  );
}

function LastRun({ ed }: { ed: DeckEditor }) {
  const e = ed.log[0];
  const on = ed.panel === "activity";
  const text = e ? `${entryName(e)} ${lastRunText(e)}` : "";
  return (
    <div className={styles.lastRun} data-testid="last-run">
      {e ? (
        <>
          <ResultGlyph result={e.result} />
          <Tooltip text={text}>
            <span className={styles.lastText} tabIndex={0}>
              <span className={styles.lastName}>{entryName(e)}</span> <span className={styles.lastOutcome}>{lastRunText(e)}</span>
            </span>
          </Tooltip>
        </>
      ) : (
        <span className={styles.lastNone}>{S.lastRunNone(ed.computer)}</span>
      )}
      <span className={styles.spacer} />
      <button type="button" className={`${styles.link} ${on ? styles.linkOn : ""}`} aria-pressed={on} onClick={() => ed.setPanel(on ? "inspector" : "activity")}>
        {S.activity}
      </button>
    </div>
  );
}

function SavePill({ ed }: { ed: DeckEditor }) {
  if (ed.save === "saving") return <span className="badge">{S.saving}</span>;
  if (ed.save === "saved") return <span className="badge ok">{S.saved}</span>;
  if (ed.save === "error") return <span className="badge">{S.couldNotSave}</span>;
  return ed.dirty ? <span className="badge">{S.notSaved}</span> : null;
}

function GridSelect({ ed }: { ed: DeckEditor }) {
  const page = ed.page;
  if (!page) return null;
  const options: { c: number; r: number }[] = [];
  for (let r = 1; r <= 6; r++) for (let c = 1; c <= 6; c++) options.push({ c, r });
  return (
    <label className={styles.gridSelect}>
      <span>{S.grid}</span>
      <select
        className={`input mono ${styles.select}`}
        value={`${page.cols}x${page.rows}`}
        onChange={(e) => {
          const [c, r] = e.target.value.split("x").map(Number);
          ed.setGrid(c!, r!);
        }}
      >
        {options.map(({ c, r }) => {
          const n = misfits(page, c, r);
          return (
            <option key={`${c}x${r}`} value={`${c}x${r}`} disabled={!gridHolds(page, c, r)}>
              {c} × {r}
              {n > 0 ? ` (${S.gridSizeNoFit(n)})` : ""}
            </option>
          );
        })}
      </select>
    </label>
  );
}

function Body({ ed }: { ed: DeckEditor }) {
  const [slow, setSlow] = useState(false);
  useEffect(() => {
    if (ed.status !== "loading") return setSlow(false);
    const t = setTimeout(() => setSlow(true), LOADING_AFTER_MS);
    return () => clearTimeout(t);
  }, [ed.status]);

  if (ed.status === "error") {
    return (
      <div className="card" role="alert">
        <p className="error-text">{S.loadFailed(ed.loadError ?? "")}</p>
        <button type="button" className="btn" onClick={() => void ed.load()}>
          {S.retry}
        </button>
      </div>
    );
  }

  const ready = ed.status === "ready" && ed.page;
  return (
    <div className={styles.body}>
      <div className={styles.left}>
        <div className={styles.toolbar}>
          {ready ? <PageTabs ed={ed} /> : <span />}
          {ready ? <GridSelect ed={ed} /> : null}
        </div>
        <section className={`card ${styles.gridPanel}`} aria-label={S.title}>
          {ready ? (
            <DeviceGrid
              page={ed.page!}
              pageIndex={ed.pageIndex}
              selectedId={ed.selectedId}
              controls={INSPECTOR_ID}
              onSelect={(id) => ed.select(id)}
              onAddAt={(x, y) => ed.addButton(x, y)}
              onMove={ed.moveButtons}
              onOpenFolder={(id) => ed.setPageId(id)}
              onRemove={ed.remove}
            />
          ) : (
            <div className={styles.placeholder} style={{ width: PREVIEW_SIZE, height: PREVIEW_SIZE }} data-testid="preview-placeholder" />
          )}
          {ready ? <Caption ed={ed} /> : null}
          <span className={styles.spacer} />
          {ready ? <LastRun ed={ed} /> : null}
        </section>
      </div>
      <div className={styles.right}>
        {ready ? (
          ed.panel === "activity" ? <ActivityPanel ed={ed} /> : <Inspector ed={ed} />
        ) : slow ? (
          <p className="muted" role="status">{S.loading}</p>
        ) : null}
      </div>
    </div>
  );
}

export function DeckScreen() {
  const { availability } = useService();
  const ed = useDeckEditor();
  const full = ed.pageFull;
  return (
    <>
      <PageHeader title={S.title} description={S.description}>
        <SavePill ed={ed} />
        <Tooltip text={S.scopeTooltip}>
          <span className="badge" tabIndex={0}>
            {ed.computer} only
          </span>
        </Tooltip>
        <Tooltip text={full && ed.status === "ready" ? S.pageFull : undefined}>
          <button
            type="button"
            className="btn"
            aria-disabled={full ? true : undefined}
            disabled={ed.status !== "ready"}
            onClick={() => !full && ed.addButton()}
          >
            <Icon name="plus" size={16} />
            {S.addButton}
          </button>
        </Tooltip>
      </PageHeader>
      {availability === "service-down" ? <ServiceDownState /> : availability === "connecting" && ed.status !== "ready" ? <ConnectingState /> : <Body ed={ed} />}
    </>
  );
}
