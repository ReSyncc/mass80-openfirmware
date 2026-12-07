import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { FwCheck, FwClient, FwConfirm, FwSource, FwStatus } from "./types";

/**
 * The bridge's `fw_*` commands and the `m80:fw` event (ipc.md §3). A failed command rejects with the bridge's
 * `UiError` (`service_down`, `rpc`, `internal`). Stub (pre-commit FU-U1): the bridge's commands are stubs too
 * (FU-B1, every one answers `service_down`), and nothing here calls them yet.
 */
export class TauriFwClient implements FwClient {
  status = () => invoke<FwStatus>("fw_status");
  check = (source: FwSource) => invoke<FwCheck>("fw_check", { source });
  start = (source: FwSource, confirm: FwConfirm) => invoke<{ job_id: number }>("fw_start", { source, confirm });
  cancel = (jobId: number) => invoke<FwStatus>("fw_cancel", { job_id: jobId });
  retry = (jobId: number) => invoke<FwStatus>("fw_retry", { job_id: jobId });
  dismiss = (jobId: number) => invoke<FwStatus>("fw_dismiss", { job_id: jobId });
  subscribe = (handler: (s: FwStatus) => void) => {
    const off = listen<FwStatus>("m80:fw", (e) => handler(e.payload));
    return () => void off.then((un) => un());
  };
}
