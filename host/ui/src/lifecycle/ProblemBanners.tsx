import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { Icon } from "../components/Icon";
import { useEffectiveSafeMode, useFwOptional } from "../fw/context";
import { Tooltip } from "../components/Tooltip";
import { parseHash } from "../hashRoute";
import { describeError } from "../service/errors";
import type { Problem, ProblemAction } from "../service/types";
import { useNotification } from "../state/useNotification";
import { useService } from "../state/ServiceProvider";
import { useToast } from "../state/Toasts";
import { useLifecycleActions } from "./actions";
import { DetailsDialog, type Details } from "./Details";
import { clockText, errorMessage } from "./format";
import { useLifecycle } from "./LifecycleProvider";
import styles from "./Lifecycle.module.css";
import { Btn } from "./Parts";
import { S } from "./strings";
import { useServiceView } from "./view";

/** The page the app shows now (`#/<id>`). */
function usePageId(): string {
  const read = () => parseHash(window.location.hash).id || "overview";
  const [id, setId] = useState(read);
  useEffect(() => {
    const on = () => setId(read());
    window.addEventListener("hashchange", on);
    return () => window.removeEventListener("hashchange", on);
  }, []);
  return id;
}

/** The areas of problems that belong to a page besides the errors (banner.md "Where each shows"). Overview: all. */
const PAGE_AREAS: Record<string, readonly string[]> = {
  device: ["devices", "time", "service", "fw"],
  files: ["files"],
  profiles: ["profile"],
  computers: ["profile"],
  stats: ["stats"],
};

/** An `open` target (the contract's page names) to this app's route id; a page this app does not have: Overview. */
const OPEN_ROUTES: Record<string, string> = {
  overview: "overview",
  device: "device",
  files: "files",
  computers: "profiles",
  display_sleep: "sleep",
  stats: "stats",
  appearance: "appearance",
  quick_actions: "deck",
  plugins: "plugins",
};

export function openRoute(target: string): string {
  return OPEN_ROUTES[target] ?? "overview";
}

/** Whether a problem shows on `page` (Overview shows every one). */
export function showsOn(p: Problem, page: string): boolean {
  if (page === "overview") return true;
  return p.severity === "error" || (PAGE_AREAS[page] ?? []).includes(p.feature);
}

const RANK = { error: 0, warning: 1, notice: 2, info: 3 } as const;
type Kind = keyof typeof RANK;
const GLYPH: Record<Kind, string> = { error: "alert", warning: "warn", notice: "about", info: "about" };
const WORD: Partial<Record<Kind, string>> = { error: S.error, warning: S.warning };

interface Item {
  key: string;
  kind: Kind;
  title: string;
  detail: string;
  end?: React.ReactNode;
}

/**
 * The toast form of an error (banner.md): the reason as it comes; where only a sentence exists, the first letter is
 * lowered when the first word is an ordinary word (not a name, a path or an acronym) and one final full stop is
 * dropped. Nothing else changes.
 */
export function toastReason(e: unknown): string {
  const s = describeError(e).trim().replace(/\.$/, "");
  const [first = "", second = ""] = s.split(/\s+/);
  // "Studio Mac": a capitalised second word makes the first part of a name.
  const ordinary = /^[A-Z][a-z]+$/.test(first) && !/^[A-Z]/.test(second);
  return ordinary ? s[0]!.toLowerCase() + s.slice(1) : s;
}

function Banner({ item }: { item: Item }) {
  const detailRef = useRef<HTMLParagraphElement>(null);
  const [cut, setCut] = useState(false);
  useLayoutEffect(() => {
    const el = detailRef.current;
    setCut(!!el && el.scrollHeight > el.clientHeight + 1);
  }, [item.detail]);
  const word = WORD[item.kind];
  // The full detail is the tooltip of a banner whose detail is cut; such a banner is one tab stop.
  return (
    <Tooltip text={cut ? item.detail : undefined}>
    <li className={styles.banner} aria-label={item.title} tabIndex={cut ? 0 : undefined}>
      <span className={`${styles.tile} ${styles[item.kind]}`}>
        <Icon name={GLYPH[item.kind]} size={16} />
      </span>
      <div className={styles.bannerText}>
        <span className={styles.bannerTitle}>
          {word ? <span className={styles.sr}>{word} </span> : null}
          {item.title}
        </span>
        {item.detail ? (
          <p ref={detailRef} className={styles.bannerDetail}>
            {item.detail}
          </p>
        ) : null}
      </div>
      {item.end ? <div className={styles.bannerEnd}>{item.end}</div> : null}
    </li>
    </Tooltip>
  );
}

/**
 * The problem banners and the app's notices as one stack under the page header (README "Notices and banners",
 * banner.md): errors, warnings, notices, infos. Notices only on Overview. Never above a service body.
 */
export function ProblemBanners() {
  const view = useServiceView();
  const { client, status } = useService();
  const safeMode = useEffectiveSafeMode();
  const fwState = useFwOptional();
  const recovering = !!fwState?.status?.recovery;
  // The service offers firmware updates: `fw.status` answers and the app carries an image (R-L2).
  const offersUpdates = fwState?.available === true && !!fwState.status?.bundled;
  const { client: lc, lifecycle, adopt, adoptLoginItem } = useLifecycle();
  const lifecycleActions = useLifecycleActions();
  const toast = useToast();
  const page = usePageId();
  const [list, setList] = useState<Problem[]>(status?.problems ?? []);
  const [running, setRunning] = useState<ReadonlySet<string>>(new Set());
  const [details, setDetails] = useState<Details | null>(null);
  const [announce, setAnnounce] = useState("");
  const seen = useRef<Set<string> | null>(null);

  useEffect(() => {
    setList(status?.problems ?? []);
  }, [status]);
  useNotification<{ problems?: Problem[] }>("problems", (p) => {
    if (Array.isArray(p?.problems)) setList(p.problems);
  });

  // A newly set error or warning is announced once (not the first list, not infos or notices).
  useEffect(() => {
    if (seen.current === null) {
      seen.current = new Set(list.map((p) => p.id));
      return;
    }
    const fresh = list.filter((p) => !seen.current!.has(p.id) && (p.severity === "error" || p.severity === "warning"));
    for (const p of list) seen.current.add(p.id);
    if (fresh.length > 0) setAnnounce(fresh.map((p) => `${p.severity === "error" ? S.error : S.warning} ${p.title}`).join(". "));
  }, [list]);

  const runAction = useCallback(
    async (p: Problem, a: ProblemAction) => {
      switch (a.kind) {
        case "open":
          window.location.hash = `/${openRoute(a.target)}`;
          return;
        case "app":
          if (a.target === "restart_service") await lifecycleActions.restart();
          else if (a.target === "open_logs") await lifecycleActions.reveal("log");
          return;
        case "call": {
          setRunning((s) => new Set(s).add(p.id));
          try {
            await client.problemCall(a.target, a.params);
            toast.success(S.done);
          } catch (e) {
            toast.error(S.actionFailed(a.label, toastReason(e)));
          } finally {
            setRunning((s) => {
              const n = new Set(s);
              n.delete(p.id);
              return n;
            });
          }
        }
      }
    },
    [client, toast, lifecycleActions],
  );

  const ackThen = useCallback(
    async (turnOff: boolean) => {
      try {
        if (turnOff) adoptLoginItem(await lc.setLoginItem(false));
        adopt(await lc.ackNotice());
      } catch (e) {
        toast.error(S.loginError(errorMessage(e)));
      }
    },
    [lc, adopt, adoptLoginItem, toast],
  );

  if (!view.up) return null;

  // The service sorts its list (severity, newest first, id); sorting again keeps the stack right whatever arrives.
  const ordered = [...list].sort(
    (a, b) => RANK[a.severity] - RANK[b.severity] || b.since_ms - a.since_ms || (a.id < b.id ? -1 : a.id > b.id ? 1 : 0),
  );
  const items: Item[] = [];
  for (const p of ordered) {
    if (!showsOn(p, page)) continue;
    // `devices.safe_mode` is not a banner where the safe-mode banner shows (banner.md): Overview, and Device.
    // Nor while a firmware recovery is pending: the `fw.recovery` banner says what is wrong (banner.md, FU-DC4).
    if (p.id === "devices.safe_mode" && recovering) continue;
    if (p.id === "devices.safe_mode" && safeMode && (page === "overview" || page === "device")) continue;
    let a = p.action;
    // The older-firmware banner has the action "Open Device" when the service offers firmware updates, and none otherwise
    // (R-L2: the service sends no action for it, so the app draws it); the newer and other cases keep the service's own.
    if (!a && p.id === "link.incompatible" && offersUpdates) a = { kind: "open", target: "device", label: S.openDevice };
    // A problem's `open` action is not drawn on the page it opens (banner.md): `fw.recovery` and `fw.unconfirmed` on Device.
    if (a?.kind === "open" && openRoute(a.target) === page) a = undefined;
    // `call` is shown and sent only when the method is in the problem's own area.
    const ok = a && (a.kind !== "call" || a.target.startsWith(`${p.feature}.`));
    items.push({
      key: p.id,
      kind: p.severity,
      title: p.title,
      detail: p.detail,
      end:
        a && ok ? (
          <Btn small disabled={running.has(p.id)} aria-busy={running.has(p.id) || undefined} onClick={() => void runAction(p, a)}>
            {a.label}
          </Btn>
        ) : undefined,
    });
  }

  if (page === "overview" && lifecycle) {
    if (lifecycle.notice === "login_item_enabled") {
      items.push({
        key: "notice.first_run",
        kind: "notice",
        title: S.firstRunTitle,
        detail: S.firstRunDetail,
        end: (
          <>
            <Btn small onClick={() => void ackThen(true)}>
              {S.turnOff}
            </Btn>
            <Btn small primary onClick={() => void ackThen(false)}>
              {S.keepOn}
            </Btn>
          </>
        ),
      });
    }
    if (lifecycle.notice === "login_item_repaired") {
      items.push({
        key: "notice.repaired",
        kind: "notice",
        title: S.repairedTitle,
        detail: S.repairedDetail,
        end: (
          <Btn small onClick={() => void ackThen(false)}>
            {S.dismiss}
          </Btn>
        ),
      });
    }
    const inc = lifecycle.incident;
    if (inc && lifecycle.state === "running") {
      items.push({
        key: "notice.incident",
        kind: "notice",
        title: S.incidentTitle,
        detail: inc.at_ms === null ? `${inc.reason.text} ${S.incidentWhileClosed}` : inc.reason.text,
        end: (
          <>
            {inc.at_ms === null ? null : <span className={styles.bannerTime}>{clockText(inc.at_ms)}</span>}
            <Btn
              small
              onClick={() =>
                setDetails({ reason: inc.reason, whenMs: inc.at_ms, platform: lifecycle.app.platform, protocol: null })
              }
            >
              {S.showDetails}
            </Btn>
            <Btn small quiet onClick={() => void lc.dismissIncident().then(adopt, () => {})}>
              {S.dismiss}
            </Btn>
          </>
        ),
      });
    }
  }

  const sorted = items
    .map((it, i) => ({ it, i }))
    .sort((a, b) => RANK[a.it.kind] - RANK[b.it.kind] || a.i - b.i)
    .map((x) => x.it);
  const limit = page === "overview" ? Infinity : 3;
  const shown = sorted.slice(0, limit);
  const more = sorted.length - shown.length;

  return (
    <>
      <span className={styles.sr} role="status" aria-live="polite">
        {announce}
      </span>
      {shown.length > 0 ? (
        <div className={styles.stackWrap}>
          <ul className={styles.stack} aria-label={S.problems}>
            {shown.map((it) => (
              <Banner key={it.key} item={it} />
            ))}
          </ul>
          {more > 0 ? (
            <div className={styles.more}>
              <button
                type="button"
                className={`${styles.link} ${styles.small}`}
                onClick={() => {
                  window.location.hash = "/overview";
                }}
              >
                {S.moreOnOverview(more)}
              </button>
            </div>
          ) : null}
        </div>
      ) : null}
      {details ? <DetailsDialog details={details} onClose={() => setDetails(null)} /> : null}
    </>
  );
}
