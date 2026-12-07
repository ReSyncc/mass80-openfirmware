import sidebar from "../components/Sidebar.module.css";
import styles from "./Lifecycle.module.css";
import { useService } from "../state/ServiceProvider";
import { useServiceView } from "./view";
import { rowWords } from "./strings";
import type { LifecycleState, ServiceLifecycle } from "./types";

type Dot = "ok" | "warn" | "off" | "error";

/** The service row's dot and words by state (sidebar.md "States"); the version only while `running`. */
export function serviceState(
  state: LifecycleState,
  o: { stopping?: boolean; managed?: ServiceLifecycle["managed"]; version?: string | null } = {},
): { dot: Dot; word: string; version: string | null } {
  const word = rowWords(state, { stopping: o.stopping, own: o.managed !== "elsewhere" });
  switch (state) {
    case "running":
      return o.stopping ? { dot: "off", word, version: null } : { dot: "ok", word, version: o.version ?? null };
    case "not_responding":
    case "wrong_version":
      return { dot: "warn", word, version: null };
    case "failed_to_start":
    case "crashed":
      return { dot: "error", word, version: null };
    default:
      return { dot: "off", word, version: null };
  }
}

/** The service state pinned at the bottom of the sidebar (design/components/desktop/sidebar.md): status only. */
export function ServiceRow() {
  const { lifecycle, state } = useServiceView();
  const { status } = useService();
  const s = serviceState(state, {
    stopping: state === "running" && lifecycle?.stopping,
    managed: lifecycle?.managed,
    version: lifecycle?.service?.version ?? status?.service.version,
  });
  return (
    <div className={sidebar.service} role="status" aria-label="Service">
      <span className={`${styles.dot} ${styles[s.dot] ?? ""}`} aria-hidden="true" />
      <span className={styles.rowWord}>{s.word}</span>
      {s.version ? <span className={sidebar.version}>{s.version}</span> : null}
    </div>
  );
}
