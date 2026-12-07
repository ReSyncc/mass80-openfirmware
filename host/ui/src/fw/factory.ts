import type { FwClient } from "./types";
import { MockFwClient } from "./mockFw";
import { TauriFwClient } from "./tauriFw";

/**
 * Inside the Tauri webview: the bridge's commands. In a plain browser (`npm run dev`): a demo mock built from the
 * contract's fixtures: `?fw=<name>` takes `ipc_fw_status_<name>.json` as the status (for example `?fw=idle_update`,
 * `?fw=writing`), `?fwcheck=<name>` makes `fw.check` answer `ipc_fw_check_<name>.json`, and `?fwopen=bundled|recovery|
 * previous|job` opens the flow at start (a review, or the running job). Nothing is known without them.
 */
export function createFwClient(): FwClient {
  if (typeof window !== "undefined" && "__TAURI_INTERNALS__" in window) return new TauriFwClient();
  const mock = new MockFwClient();
  if (import.meta.env.DEV && typeof window !== "undefined") {
    const q = new URLSearchParams(window.location.search);
    void import("./demo").then((d) => d.applyDemo(mock, { fw: q.get("fw"), check: q.get("fwcheck"), open: q.get("fwopen") }));
  }
  return mock;
}
