import { useEffect, useId, useRef, useState } from "react";
import { useLifecycleActions } from "./actions";
import { exitText, tildePath, whenText } from "./format";
import { useLifecycle } from "./LifecycleProvider";
import styles from "./Lifecycle.module.css";
import { Btn } from "./Parts";
import { S } from "./strings";
import type { LogTail, Reason } from "./types";

/** What the dialog shows, fixed when it opens ("Its content does not change while it is open"). */
export interface Details {
  reason: Reason;
  /** `since_ms`, or the incident's `at_ms`; null: it happened while the app was closed. */
  whenMs: number | null;
  platform: string;
  /** "service 2 · this app 1" for `wrong_api`, else null. */
  protocol: string | null;
}

const LINES = 50;

/** The details view, "What happened" (dialog.md "Details"). */
export function DetailsDialog({ details, onClose }: { details: Details; onClose: () => void }) {
  const { client } = useLifecycle();
  const actions = useLifecycleActions();
  const ref = useRef<HTMLDivElement>(null);
  const closeRef = useRef<HTMLButtonElement>(null);
  const logRef = useRef<HTMLPreElement>(null);
  const titleId = useId();
  const reasonId = useId();
  const [log, setLog] = useState<LogTail | null>(null);
  const { reason } = details;

  useEffect(() => {
    const prev = document.activeElement as HTMLElement | null;
    closeRef.current?.focus();
    return () => prev?.focus?.();
  }, []);

  useEffect(() => {
    let alive = true;
    client
      .log(LINES)
      .then((l) => {
        if (alive) setLog(l);
      })
      .catch(() => {
        if (alive) setLog({ path: "", exists: false, lines: [], truncated: false });
      });
    return () => {
      alive = false;
    };
  }, [client]);

  // Opened scrolled to the end: the newest line is at the bottom.
  useEffect(() => {
    const el = logRef.current;
    if (el) el.scrollTop = el.scrollHeight;
  }, [log]);

  // Escape is heard on the document: while Copy details runs its button is disabled, and a disabled button that
  // had the focus receives no key events, so a handler on the dialog alone would miss the key.
  useEffect(() => {
    const onDocKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        onClose();
      }
    };
    document.addEventListener("keydown", onDocKey, true);
    return () => document.removeEventListener("keydown", onDocKey, true);
  }, [onClose]);

  const onKeyDown = (e: React.KeyboardEvent) => {
    if (e.key === "Tab") {
      const els = ref.current?.querySelectorAll<HTMLElement>("button:not(:disabled), [tabindex='0']");
      if (!els || els.length === 0) return;
      const first = els[0]!;
      const last = els[els.length - 1]!;
      if (e.shiftKey && document.activeElement === first) {
        e.preventDefault();
        last.focus();
      } else if (!e.shiftKey && document.activeElement === last) {
        e.preventDefault();
        first.focus();
      }
    }
  };

  const message = reason.detail;
  return (
    <div className={styles.backdrop} onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div
        ref={ref}
        className={styles.dialog}
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        aria-describedby={reasonId}
        onKeyDown={onKeyDown}
      >
        <h2 id={titleId}>{S.whatHappened}</h2>
        <p id={reasonId} className={styles.reason}>
          {reason.text}
        </p>
        <dl className={styles.facts}>
          <div>
            <dt className={styles.label}>{S.when}</dt>
            <dd>{details.whenMs === null ? S.whileClosed : whenText(details.whenMs)}</dd>
          </div>
          {reason.exit ? (
            <div>
              <dt className={styles.label}>{S.exit}</dt>
              <dd>{exitText(reason.exit, details.platform)}</dd>
            </div>
          ) : null}
          {details.protocol ? (
            <div>
              <dt className={styles.label}>{S.protocol}</dt>
              <dd>{details.protocol}</dd>
            </div>
          ) : null}
        </dl>
        {message ? (
          <>
            <div className={styles.section}>
              <span className={styles.label}>{S.serviceMessage}</span>
            </div>
            <pre className={styles.messageBox} role="region" aria-label={S.serviceMessage} tabIndex={0}>
              {message}
            </pre>
          </>
        ) : null}
        <div className={styles.section}>
          <span className={styles.label}>{S.lastLines}</span>
          {log?.exists && log.path ? <span className={styles.path}>{tildePath(log.path)}</span> : null}
        </div>
        {log && !log.exists ? (
          <pre className={`${styles.logBox} ${styles.none}`} role="log" aria-label={S.lastLines}>
            {S.noLog}
          </pre>
        ) : (
          <pre ref={logRef} className={styles.logBox} role="log" aria-label={S.lastLines} tabIndex={0}>
            {log ? log.lines.join("\n") : ""}
          </pre>
        )}
        <div className={styles.dialogActions}>
          <Btn onClick={() => void actions.copyDetails()} disabled={actions.busy !== null}>
            {S.copyDetails}
          </Btn>
          {log?.exists ? (
            <Btn glyph="file" onClick={() => void actions.reveal("log")}>
              {S.openLogs}
            </Btn>
          ) : null}
          <span className={styles.spacer} />
          <button ref={closeRef} type="button" className="btn" onClick={onClose}>
            {S.close}
          </button>
        </div>
      </div>
    </div>
  );
}
