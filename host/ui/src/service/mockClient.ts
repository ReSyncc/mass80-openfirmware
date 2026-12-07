import { FEATURES } from "../features/registry";
import type { ServiceClient, Unsubscribe } from "./client";
import { DEMO_DEVICE_LINK } from "./demo";
import { ServiceError } from "./errors";
import type { ConnectionState, DevicesList, LinkStatus, ServiceEvent, StatsSnapshot, Status } from "./types";

export { DEMO_DEVICE_LINK, DEMO_STATS, DEMO_WAITING_LINK } from "./demo";

export type MethodName = Exclude<keyof ServiceClient, "subscribe">;

export interface MockCall {
  method: MethodName;
  args: unknown[];
}

/**
 * Constructor options. Features add their own (e.g. `plugins?: PluginEntry[]`) by augmenting this
 * interface from their `mock.ts`.
 */
export interface MockOptions {
  connected?: boolean;
  link?: LinkStatus;
  stats?: StatsSnapshot | null;
  /** What `devices.list` answers (default: no ports). */
  devices?: DevicesList;
}

// The feature methods are installed by the constructor from each feature's `mock` slice; features
// declare their mock state (e.g. `plugins`) by augmenting this interface from their `mock.ts`.
// eslint-disable-next-line @typescript-eslint/no-unsafe-declaration-merging
export interface MockServiceClient extends ServiceClient {}

/**
 * In-memory ServiceClient. Used by the unit tests and as a demo backend when the UI runs in a
 * plain browser (`npm run dev` without Tauri). Tests drive it with `emit()`, `notify()`, `fail()`,
 * `hold()`, `setConnected()` and read `calls` / `callsOf()`.
 *
 * Core methods and state live here; each feature's methods and state come from its `mock` slice
 * (`src/features/<name>/mock.ts`), which uses `enter()` for the shared call instrumentation.
 */
// eslint-disable-next-line @typescript-eslint/no-unsafe-declaration-merging
export class MockServiceClient {
  calls: MockCall[] = [];
  connected: boolean;
  link: LinkStatus;
  stats: StatsSnapshot | null;
  devices: DevicesList = { endpoint: "auto", usb_filter: "303a:4001", ports: [] };
  picked: { folder: string | null; file: string | null } = { folder: null, file: null };
  /** Artificial latency in ms (demo mode only). */
  latency = 0;

  private handlers = new Set<(e: ServiceEvent) => void>();
  private failures = new Map<MethodName, ServiceError[]>();
  private gates = new Map<MethodName, Promise<void>>();

  constructor(opts: MockOptions = {}) {
    this.connected = opts.connected ?? true;
    this.link = opts.link ?? DEMO_DEVICE_LINK;
    this.stats = opts.stats === undefined ? null : opts.stats;
    if (opts.devices) this.devices = structuredClone(opts.devices);
    for (const f of FEATURES) if (f.mock) Object.assign(this, f.mock(this, opts));
  }

  // ---- test controls ----

  /** Delivers an event to subscribers. */
  emit(e: ServiceEvent): void {
    for (const h of [...this.handlers]) h(e);
  }

  /** Delivers a notification of a feature topic (`{type: "notification", method, params}`). */
  notify(method: string, params: unknown): void {
    this.emit({ type: "notification", method, params });
  }

  /** Makes the next call(s) of `method` reject with `err`. */
  fail(method: MethodName, err: ServiceError, times = 1): void {
    this.failures.set(method, Array(times).fill(err));
  }

  /** Holds calls of `method` until the returned function is invoked. */
  hold(method: MethodName): () => void {
    let release!: () => void;
    this.gates.set(method, new Promise<void>((r) => (release = r)));
    return () => {
      this.gates.delete(method);
      release();
    };
  }

  callsOf(method: MethodName): unknown[][] {
    return this.calls.filter((c) => c.method === method).map((c) => c.args);
  }

  /** Takes the service down: calls reject, a connection event is emitted. */
  setConnected(connected: boolean): void {
    this.connected = connected;
    this.emit({ type: "connection", state: { connected, endpoint: "/mock/m80d.sock" } });
  }

  // ---- shared instrumentation (used by every service method, including feature slices) ----

  /**
   * Records the call, then applies latency, a `hold()` gate, service-down (`connected` false) and
   * queued `fail()` errors, in that order. Every mock method awaits this first.
   */
  async enter(method: MethodName, args: unknown[]): Promise<void> {
    this.calls.push({ method, args });
    if (this.latency) await new Promise((r) => setTimeout(r, this.latency));
    const gate = this.gates.get(method);
    if (gate) await gate;
    if (method !== "connectionState" && !this.connected) throw ServiceError.serviceDown();
    const queue = this.failures.get(method);
    const err = queue?.shift();
    if (err) throw err;
  }

  // ---- core ServiceClient ----

  async connectionState(): Promise<ConnectionState> {
    await this.enter("connectionState", []);
    return { connected: this.connected, endpoint: "/mock/m80d.sock" };
  }

  async status(): Promise<Status> {
    await this.enter("status", []);
    return {
      service: { version: "0.1.0", pid: 4242, uptime_ms: 3_600_000, ipc_path: "/mock/m80d.sock", config_path: "/mock/config.toml" },
      link: this.link,
      stats_stream: { active: this.link.state === "linked", interval_ms: 1000, keys: null },
      last_stats: this.stats,
    };
  }

  async devicesList(): Promise<DevicesList> {
    await this.enter("devicesList", []);
    return this.devices;
  }

  /** `devices.select`: refused with -32602 `reason: "endpoint"` when the endpoint is not `auto` (gaps1 "Row 36"). */
  async devicesSelect(deviceId: string | null): Promise<void> {
    await this.enter("devicesSelect", [deviceId]);
    if (this.devices.endpoint !== "auto") {
      throw ServiceError.rpc(-32602, `the link endpoint is "${this.devices.endpoint}", not "auto": there is no keyboard to choose`, {
        key: "device_id",
        reason: "endpoint",
      });
    }
    if (deviceId !== null && !/^[0-9a-f]{12,32}$/.test(deviceId)) {
      throw ServiceError.rpc(-32602, "device_id must be 12 to 32 lowercase hex digits", { key: "device_id" });
    }
    this.devices = { ...this.devices, selected: deviceId };
  }

  async pickFolder(defaultPath?: string): Promise<string | null> {
    this.calls.push({ method: "pickFolder", args: defaultPath === undefined ? [] : [defaultPath] });
    return this.picked.folder;
  }

  async pickFile(): Promise<string | null> {
    this.calls.push({ method: "pickFile", args: [] });
    return this.picked.file;
  }

  subscribe(handler: (e: ServiceEvent) => void): Unsubscribe {
    this.handlers.add(handler);
    return () => this.handlers.delete(handler);
  }
}
