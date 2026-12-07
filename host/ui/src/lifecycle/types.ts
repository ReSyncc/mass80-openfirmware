// The app's view of the service it manages (docs/contracts/lifecycle/ipc.md §3): the Supervisor's state
// (`service_state`, event `m80:service`), the login item and the log tail. Wire types of the bridge's app commands.

export type LifecycleState =
  | "checking"
  | "starting"
  | "running"
  | "not_responding"
  | "stopped"
  | "failed_to_start"
  | "crashed"
  | "restarting"
  | "wrong_version";

/** Who keeps the service running. */
export type Managed = "login_item" | "app" | "elsewhere";

export type ReasonKind =
  | "not_found"
  | "spawn_failed"
  | "no_answer"
  | "already_running"
  | "config_invalid"
  | "socket"
  | "failed"
  | "usage"
  | "panic"
  | "crashed"
  | "killed"
  | "terminated"
  | "exited"
  | "stopped"
  | "stopped_by_user"
  | "unknown"
  | "wrong_api"
  | "not_responding";

/** Why the service is not running or not usable. */
export interface Reason {
  kind: ReasonKind;
  /** The plain sentence for people. */
  text: string;
  /** The service's own message (multi-line, at most 2048 bytes) or the app's explanation. */
  detail: string | null;
  file: string | null;
  line: number | null;
  exit: { code: number; name?: string } | { signal: number; name: string } | null;
  source: "exit_record" | "process" | "launchd" | "diagnose" | "app";
}

/** What the app offers now, in this order. */
export type LifecycleAction = "start" | "restart" | "stop" | "show_config" | "open_logs" | "copy_details";

export interface ServiceLifecycle {
  state: LifecycleState;
  /** When `state` was entered. */
  since_ms: number;
  managed: Managed | null;
  /** The running service, or the last one seen in this app run, from its `status`. */
  service: {
    version: string;
    api_major: number;
    pid: number;
    exe: string | null;
    started_by: "login_item" | "app" | "other";
    log_path: string | null;
    uptime_ms: number;
  } | null;
  /** The app and the m80d it carries. */
  app: {
    version: string;
    api_major: number;
    m80d: string | null;
    m80d_version: string | null;
    platform: "macos" | "windows" | "linux";
  };
  update: boolean;
  reason: Reason | null;
  incident: { at_ms: number | null; recovered: boolean; reason: Reason } | null;
  restarts: { recent: number; limit: number; window_s: number; gave_up: boolean };
  notice: "login_item_enabled" | "login_item_repaired" | null;
  stopping: boolean;
  actions: LifecycleAction[];
}

export type LoginItemHealth = "off" | "ok" | "other_program" | "missing_program" | "blocked" | "unsupported" | "unknown";

/** `m80d login-item` (ipc.md §2). */
export interface LoginItem {
  supported: boolean;
  enabled: boolean;
  path: string | null;
  program: string | null;
  health: LoginItemHealth;
  mechanism: "launch_agent" | "run_key" | null;
}

/** `service_log`. */
export interface LogTail {
  path: string;
  exists: boolean;
  lines: string[];
  truncated: boolean;
}
