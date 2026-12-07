import { useEffect, useRef, useState, type ReactNode } from "react";
import { Icon } from "../components/Icon";
import { useLifecycleActions } from "./actions";
import { DetailsDialog, type Details } from "./Details";
import styles from "./Lifecycle.module.css";
import { Btn, LinkButton, Mono } from "./Parts";
import { LoginLine } from "./StartAtLogin";
import { S } from "./strings";
import type { LifecycleAction, ServiceLifecycle } from "./types";
import { useServiceView } from "./view";

/** One line "Connecting to the MASS80 service", only after 300 ms: the body stays empty until then, so a start that
 *  connects at once shows no line (states.md "Connecting"). */
export function ConnectingLine() {
  const [shown, setShown] = useState(false);
  useEffect(() => {
    const t = setTimeout(() => setShown(true), 300);
    return () => clearTimeout(t);
  }, []);
  return (
    <div className={styles.connectingWrap}>
      {shown ? (
        <p className={styles.connecting} role="status">
          {S.connecting}
        </p>
      ) : null}
    </div>
  );
}

const hasMessage = (lc: ServiceLifecycle) => !!lc.reason && !!lc.reason.detail && lc.reason.source !== "app";

/** "Show details" shows when the dialog has something the body does not: the service's message, an exit record,
 *  a protocol difference or a log file (states.md "Show details"). */
function showsDetails(lc: ServiceLifecycle): boolean {
  const r = lc.reason;
  if (!r) return false;
  return !!r.detail || !!r.exit || r.kind === "wrong_api" || lc.actions.includes("open_logs");
}

export function detailsOf(lc: ServiceLifecycle): Details | null {
  if (!lc.reason) return null;
  return {
    reason: lc.reason,
    whenMs: lc.since_ms,
    platform: lc.app.platform,
    protocol:
      lc.reason.kind === "wrong_api" && lc.service ? `service ${lc.service.api_major} · this app ${lc.app.api_major}` : null,
  };
}

interface Content {
  glyph: string;
  sev?: "error" | "warn";
  title: string;
  text: ReactNode;
  foot?: "terminal" | "answers";
  login: boolean;
}

/** The reason sentence with the running service's version (its `service.version`) in Geist Mono wherever the
 *  sentence contains it; the words are not changed (`reason.text` arrives as one string). */
export function withVersion(sentence: string, version: string | null | undefined): ReactNode {
  if (!version) return sentence;
  const at = sentence.indexOf(version);
  if (at < 0) return sentence;
  return (
    <>
      {sentence.slice(0, at)}
      <Mono>{version}</Mono>
      {sentence.slice(at + version.length)}
    </>
  );
}

function contentOf(lc: ServiceLifecycle): Content | null {
  const r = lc.reason;
  // The service's own message goes in a mono block; the app's own explanation follows the sentence.
  const appDetail = r?.source === "app" && r.detail ? ` ${r.detail}` : "";
  const sentence = r ? `${r.text}${appDetail}` : "";
  switch (lc.state) {
    case "starting":
      return { glyph: "power", title: S.startingTitle, text: S.startingText, login: false };
    case "restarting": {
      const after = lc.incident && !lc.incident.recovered ? `${lc.incident.reason.text} ${S.restartingAgain}` : S.startingText;
      return { glyph: "restart", title: S.restartingTitle, text: after, login: false };
    }
    case "stopped":
      return { glyph: "power", title: S.stoppedTitle, text: `${sentence} ${S.stoppedMeans}`.trim(), foot: "terminal", login: true };
    case "failed_to_start":
      return { glyph: "alert", sev: "error", title: S.failedTitle, text: sentence, foot: "terminal", login: true };
    case "crashed": {
      const why = lc.restarts.gave_up ? S.gaveUp(lc.restarts.limit, lc.restarts.window_s) : S.crashedOutside;
      return { glyph: "alert", sev: "error", title: S.crashedTitle, text: `${sentence} ${why}`.trim(), foot: "terminal", login: true };
    }
    case "not_responding": {
      const alone = lc.managed === "elsewhere" ? ` ${S.leftAlone}` : "";
      return { glyph: "warn", sev: "warn", title: S.notRespondingTitle, text: `${sentence}${alone}`, foot: "answers", login: false };
    }
    case "wrong_version": {
      const own = lc.managed !== "elsewhere";
      const tail = own ? (
        <>
          {S.wrongVersionOwn} <Mono>{lc.app.m80d_version ?? ""}</Mono>.
        </>
      ) : (
        <>
          {S.wrongVersionElsewhereFrom} <Mono>{lc.service?.exe ?? ""}</Mono>
          {S.wrongVersionElsewhereRest}
        </>
      );
      return {
        glyph: "warn",
        sev: "warn",
        title: S.wrongVersionTitle,
        text: (
          <>
            {withVersion(sentence, lc.service?.version)} {tail}
          </>
        ),
        login: true,
      };
    }
    default:
      return null;
  }
}

/**
 * A page's body while the service is not running: the service body of the state (states.md). Everything it says
 * about why comes from `reason.text` and `reason.detail`; its buttons are the `actions` the bridge offers, in order.
 */
export function ServiceBody() {
  const { lifecycle: lc, state } = useServiceView();
  const actions = useLifecycleActions();
  const [details, setDetails] = useState<Details | null>(null);
  // The browser demo opens the details view with `?details` (headless screenshots cannot click). Never inside Tauri.
  const demoOpen = typeof window !== "undefined" && !("__TAURI_INTERNALS__" in window) && new URLSearchParams(window.location.search).has("details");
  const opened = useRef(false);
  useEffect(() => {
    if (!demoOpen || opened.current || !lc) return;
    const d = detailsOf(lc);
    if (d) {
      opened.current = true;
      setDetails(d);
    }
  }, [demoOpen, lc]);

  if (state === "checking" || !lc) return <ConnectingLine />;
  const c = contentOf(lc);
  if (!c) return <ConnectingLine />;

  const offered = (a: LifecycleAction) => lc.actions.includes(a);
  const gaveUpOrFailed = lc.state === "failed_to_start" || (lc.state === "crashed" && lc.restarts.gave_up);
  const buttons: { key: string; label: string; glyph?: string; run: () => void }[] = [];
  for (const a of lc.actions) {
    if (a === "start") buttons.push({ key: a, label: gaveUpOrFailed ? S.tryAgain : S.start, glyph: gaveUpOrFailed ? "restart" : "playo", run: () => void actions.start() });
    else if (a === "restart") buttons.push({ key: a, label: S.restartBody, glyph: "restart", run: () => void actions.restart() });
    else if (a === "stop") buttons.push({ key: a, label: S.stopBody, run: () => void actions.stop() });
    else if (a === "show_config") buttons.push({ key: a, label: S.showConfig, run: () => void actions.reveal("config") });
    else if (a === "open_logs") buttons.push({ key: a, label: S.openLogs, glyph: "file", run: () => void actions.reveal("log") });
  }
  const links = showsDetails(lc) || offered("copy_details");
  const d = detailsOf(lc);

  return (
    <section className={styles.body} aria-labelledby="svc-title">
      <span className={`${styles.hero} ${c.sev ? styles[c.sev] : ""}`}>
        <Icon name={c.glyph} size={28} />
      </span>
      <h2 id="svc-title">{c.title}</h2>
      <p>{c.text}</p>
      {hasMessage(lc) ? <pre className={styles.monoblock}>{lc.reason!.detail}</pre> : null}
      {buttons.length > 0 ? (
        <div className={styles.buttons}>
          {buttons.map((b, i) => (
            <Btn key={b.key} primary={i === 0} glyph={b.glyph} disabled={actions.busy !== null} onClick={b.run}>
              {b.label}
            </Btn>
          ))}
        </div>
      ) : null}
      {links ? (
        <div className={styles.links}>
          {showsDetails(lc) && d ? <LinkButton onClick={() => setDetails(d)}>{S.showDetails}</LinkButton> : null}
          {offered("copy_details") ? (
            <LinkButton disabled={actions.busy !== null} onClick={() => void actions.copyDetails()}>
              {S.copyDetails}
            </LinkButton>
          ) : null}
        </div>
      ) : null}
      {c.foot === "terminal" ? (
        <p className={styles.foot}>
          {S.footBefore}
          <Mono>{S.footCommand}</Mono>
          {S.footAfter}
        </p>
      ) : null}
      {c.foot === "answers" ? <p className={styles.foot}>{S.notRespondingFoot}</p> : null}
      {c.login ? <LoginLine actions={actions} /> : null}
      {details ? <DetailsDialog details={details} onClose={() => setDetails(null)} /> : null}
    </section>
  );
}
