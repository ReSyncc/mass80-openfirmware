import { useFwOptional } from "../fw/context";
import { T as FW } from "../fw/strings";
import type { ReactNode } from "react";
import { Tooltip } from "../components/Tooltip";
import { useService } from "../state/ServiceProvider";
import { useLifecycleActions } from "./actions";
import { formatDuration } from "../service/units";
import { useLifecycle } from "./LifecycleProvider";
import styles from "./Lifecycle.module.css";
import { Btn, LinkButton, Mono, Note, Pill } from "./Parts";
import { LoginRow } from "./StartAtLogin";
import { S } from "./strings";
import type { LifecycleAction } from "./types";

export function Row({ label, compact, children, tip }: { label: string; compact?: boolean; children: ReactNode; tip?: string }) {
  return (
    <div className={`${styles.row} ${compact ? styles.compact : ""}`}>
      <span className={styles.rowLabel}>
        <b>{label}</b>
      </span>
      <span className={styles.rowValue}>
        {tip ? (
          <Tooltip text={tip}>
            <span className={styles.tipAnchor} tabIndex={0}>
              {children}
            </span>
          </Tooltip>
        ) : (
          children
        )}
      </span>
    </div>
  );
}

/**
 * The Service panel (the Overview's, and later the Device page's; README "The Service panel"): the pill, Version with
 * the update note, Started by and Running for (Overview), Start at login with its notes, then the actions row (the
 * Device form of it; on Overview it is the interim row, `overview.md` "Open points"). It exists only while the
 * service runs: every other state replaces the page body.
 */
export function ServicePanel(props: { variant: "overview" | "device"; /** Rows of the Device form after Version (Port in use, Keyboard clock). */ children?: ReactNode }) {
  const { status } = useService();
  const { lifecycle: lc, loginItem } = useLifecycle();
  const actions = useLifecycleActions();
  const fw = useFwOptional();
  const compact = props.variant === "overview";
  const heading = props.variant === "overview" ? "ov-svc" : "dev-svc";

  const stopping = lc?.stopping ?? false;
  const offered = (a: LifecycleAction) => !!lc?.actions.includes(a);
  const elsewhere = lc?.managed === "elsewhere";
  const version = lc?.service?.version ?? status?.service.version ?? null;
  const uptime = status?.service.uptime_ms ?? lc?.service?.uptime_ms ?? null;
  const own = !elsewhere;
  const exe = lc?.service?.exe ?? status?.service.exe ?? null;
  const otherCopy = loginItem?.health === "other_program";
  const canRestart = offered("restart");
  const startedBy = lc?.managed === "login_item" ? S.startedByLogin : lc?.managed === "app" ? S.startedByApp : elsewhere ? S.startedByOutside : "—";

  const carried = lc?.app.m80d_version ?? "";
  const note = otherCopy ? S.updateNoteOther(carried) : S.updateNote(carried);
  // While the interim actions row is on Overview, the note has no Restart of its own (a panel never shows two
  // Restart buttons; overview.md "Open points"); the "Use this app's copy" link stays, it is not a Restart.
  const updateNote =
    lc?.update && own ? (
      <Note
        end={
          compact && otherCopy ? (
            <LinkButton small disabled={actions.busy !== null || stopping} onClick={() => void actions.useThisCopy(canRestart)}>
              {S.useThisCopy}
            </LinkButton>
          ) : undefined
        }
      >
        {note.before}
        <Mono>{note.v}</Mono>
        {note.after}
      </Note>
    ) : null;

  // A firmware job running is the reason Restart and Stop are not offered (README FU-C1, R-L3).
  const updating = !!fw?.status?.job && !fw.status.job.result;
  const lockedTip = updating ? FW.notWhileUpdating : elsewhere ? S.outsideTip : undefined;
  const off = stopping || actions.busy !== null;

  return (
    <section className={styles.panel} aria-labelledby={heading}>
      <div className={styles.panelHead}>
        <h2 id={heading}>{S.service}</h2>
        <span className={styles.panelRight} aria-live="polite">
          {stopping ? <Pill dot="off">{S.stopping}</Pill> : <Pill dot="ok">{S.running}</Pill>}
        </span>
      </div>

      {compact ? null : <LoginRow variant="device" actions={actions} canRestart={canRestart} />}
      <Row label={S.version} compact={compact}>
        <span className={styles.mono}>{version ?? "—"}</span>
      </Row>
      {updateNote}
      {compact ? null : props.children}
      {compact ? (
        <>
          <Row label={S.startedBy} compact tip={elsewhere && exe ? exe : undefined}>
            {startedBy}
          </Row>
          <Row label={S.runningFor} compact>
            <span className={styles.mono}>{uptime === null ? "—" : formatDuration(uptime)}</span>
          </Row>
          <LoginRow variant="overview" actions={actions} canRestart={canRestart} />
        </>
      ) : null}

      <div className={`${styles.actions} ${compact ? styles.actionsTwo : ""}`}>
        <div className={styles.actionLine}>
          <Btn
            small
            glyph="restart"
            disabled={off || !offered("restart")}
            reason={!off && !offered("restart") ? lockedTip : undefined}
            onClick={() => void actions.restart()}
          >
            {S.restart}
          </Btn>
          <Btn
            small
            disabled={off || !offered("stop")}
            reason={!off && !offered("stop") ? lockedTip : undefined}
            onClick={() => void actions.stop()}
          >
            {stopping ? S.stopping : S.stop}
          </Btn>
          <Btn
            small
            glyph="file"
            disabled={off || !offered("open_logs")}
            reason={!off && !offered("open_logs") ? S.noLogTip : undefined}
            onClick={() => void actions.reveal("log")}
          >
            {S.openLogs}
          </Btn>
        </div>
        <div className={styles.actionLine}>
          <LinkButton disabled={stopping || actions.busy !== null || !offered("copy_details")} onClick={() => void actions.copyDetails()}>
            {S.copyDetails}
          </LinkButton>
        </div>
      </div>
    </section>
  );
}
