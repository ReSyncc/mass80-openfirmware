import type { LifecycleAction, LoginItem, LogTail, ServiceLifecycle } from "./types";

const RUNNING_ACTIONS: LifecycleAction[] = ["restart", "stop", "open_logs", "copy_details"];

/** A lifecycle in `state`, with no service seen and no reason (the stubs' starting point). `running` is the app's own. */
export function lifecycleIn(state: ServiceLifecycle["state"]): ServiceLifecycle {
  const running = state === "running";
  return {
    state,
    since_ms: 0,
    managed: running ? "app" : null,
    service: null,
    app: { version: "", api_major: 1, m80d: null, m80d_version: null, platform: "macos" },
    update: false,
    reason: null,
    incident: null,
    restarts: { recent: 0, limit: 3, window_s: 60, gave_up: false },
    notice: null,
    stopping: false,
    actions: running ? [...RUNNING_ACTIONS] : [],
  };
}

/** The login item when the app cannot tell. */
export const UNKNOWN_LOGIN_ITEM: LoginItem = {
  supported: false,
  enabled: false,
  path: null,
  program: null,
  health: "unknown",
  mechanism: null,
};

export const EMPTY_LOG: LogTail = { path: "", exists: false, lines: [], truncated: false };
