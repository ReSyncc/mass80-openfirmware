import type { LifecycleClient } from "./client";
import { STATE_FIXTURES, stateFixture } from "./demoData";
import { MockLifecycleClient } from "./mockLifecycle";
import { TauriLifecycleClient } from "./tauriLifecycle";

/**
 * Inside the Tauri webview: the bridge's commands. In a plain browser (`npm run dev`): a demo mock built from the
 * contract's fixtures. It is `running` unless the address says otherwise: `?svc=<fixture>` names one of
 * `app_service_state_<fixture>.json` (for example `?svc=running_update`), and `?demo=down` (the service demo's
 * switch) starts in `stopped_by_user`. The bodies need the service demo down as well: `?demo=down&svc=failed_to_start_config`.
 * The demo never installs a login item or starts a service: every command only moves the mock.
 */
export function createLifecycleClient(): LifecycleClient {
  if (typeof window !== "undefined" && "__TAURI_INTERNALS__" in window) return new TauriLifecycleClient();
  const q = typeof window !== "undefined" ? new URLSearchParams(window.location.search) : new URLSearchParams();
  const asked = q.get("svc");
  const name = asked && asked in STATE_FIXTURES ? asked : q.get("demo") === "down" ? "stopped_by_user" : "running";
  const mock = MockLifecycleClient.fromFixture(name);
  mock.after = { start: stateFixture("running"), restart: stateFixture("running"), stop: stateFixture("stopped_by_user") };
  return mock;
}
