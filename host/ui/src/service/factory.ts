import { FEATURES } from "../features/registry";
import { DEMO_PORTS } from "./demo";
import type { ServiceClient } from "./client";
import { DEMO_STATS, MockServiceClient, type MockOptions } from "./mockClient";
import { TauriServiceClient } from "./tauriClient";

/**
 * Inside the Tauri webview: the real bridge. In a plain browser (`npm run dev`): a demo mock with
 * fake data so the UI can be worked on without the desktop shell. Add `?demo=down` or
 * `?demo=nodevice` to see the empty states; with `?demo=nodevice`, `?ports=two` lists two keyboards and `?ports=safe`
 * only the chip's own port (safe mode). Features add their demo data via `Feature.demo`.
 */
export function createClient(): ServiceClient {
  if (typeof window !== "undefined" && "__TAURI_INTERNALS__" in window) {
    return new TauriServiceClient();
  }
  const demo = new URLSearchParams(window.location.search).get("demo");
  const ports = new URLSearchParams(window.location.search).get("ports");
  const mock = new MockServiceClient({
    ...FEATURES.reduce<MockOptions>((o, f) => ({ ...o, ...f.demo }), {}),
    ...(ports === "two" || ports === "safe" ? { devices: DEMO_PORTS[ports] } : {}),
    connected: demo !== "down",
    stats: DEMO_STATS,
    ...(demo === "nodevice" ? { link: { state: "waiting", endpoint: "auto (usb 303a:4001)", generation: 0, attempt: 3, retry_in_ms: 1000, last_error: "no USB serial device with VID:PID 303a:4001" } } : {}),
  });
  mock.latency = 150;
  if (demo !== "down" && demo !== "nodevice") {
    let t = 0;
    setInterval(() => {
      t += 1;
      mock.emit({ type: "stats", stats: { ...DEMO_STATS, cpu: 300 + Math.round(200 * Math.sin(t / 3) + 100), net_down: 1000 + t * 137 } });
    }, 1000);
  }
  return mock;
}
