import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { LifecycleClient } from "./client";
import { EMPTY_LOG, UNKNOWN_LOGIN_ITEM, lifecycleIn } from "./states";
import type { LoginItem, LogTail, ServiceLifecycle } from "./types";

/**
 * The bridge's app commands (ipc.md §3) and the `m80:service` event. Stub (pre-commit U1): while the bridge does not
 * have the commands yet (lifecycle-bridge adds them), every call answers as if the app had not decided yet
 * (`checking`, the login item `unknown`, an empty log).
 */
async function cmd<T>(name: string, fallback: T, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(name, args);
  } catch {
    return fallback;
  }
}

const checking = () => lifecycleIn("checking");

export class TauriLifecycleClient implements LifecycleClient {
  state = () => cmd<ServiceLifecycle>("service_state", checking());
  start = () => cmd<ServiceLifecycle>("start_service", checking());
  stop = () => cmd<ServiceLifecycle>("stop_service", checking());
  restart = () => cmd<ServiceLifecycle>("restart_service", checking());
  loginItem = () => cmd<LoginItem>("login_item", UNKNOWN_LOGIN_ITEM);
  setLoginItem = (enabled: boolean) => cmd<LoginItem>("set_login_item", UNKNOWN_LOGIN_ITEM, { enabled });
  useThisCopy = () => cmd<LoginItem>("use_this_copy", UNKNOWN_LOGIN_ITEM);
  log = (lines?: number) => cmd<LogTail>("service_log", EMPTY_LOG, lines === undefined ? {} : { lines });
  reveal = async (what: "log" | "config") => {
    await cmd<unknown>("reveal", null, { what });
  };
  details = () => cmd<{ text: string }>("service_details", { text: "" }).then((r) => r.text);
  ackNotice = () => cmd<ServiceLifecycle>("ack_notice", checking());
  dismissIncident = () => cmd<ServiceLifecycle>("dismiss_incident", checking());
  subscribe = (handler: (s: ServiceLifecycle) => void) => {
    const off = listen<ServiceLifecycle>("m80:service", (e) => handler(e.payload));
    return () => void off.then((un) => un());
  };
}
