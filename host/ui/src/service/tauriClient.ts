import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import { FEATURE_TOPICS, FEATURES } from "../features/registry";
import type { ServiceClient, Unsubscribe } from "./client";
import { toServiceError } from "./errors";
import type { Transport } from "./transport";
import type { ConnectionState, DevicesList, LinkStatus, ServiceEvent, StatsSnapshot, Status } from "./types";

async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(cmd, args);
  } catch (e) {
    throw toServiceError(e);
  }
}

async function pick(directory: boolean, defaultPath?: string): Promise<string | null> {
  const r = await open({ directory, multiple: false, ...(defaultPath ? { defaultPath } : {}) });
  return typeof r === "string" ? r : null;
}

/** The transport handed to every feature's client slice. */
export const tauriTransport: Transport = {
  rpc: <T>(method: string, params: Record<string, unknown> = {}) => call<T>("rpc", { method, params }),
  command: <T>(name: string, args?: Record<string, unknown>) => call<T>(name, args),
};

/** Payload of the generic `m80:notification` event. */
interface NotificationPayload {
  method: string;
  params: unknown;
}

// The feature methods are installed by the constructor from each feature's `client` slice.
// eslint-disable-next-line @typescript-eslint/no-unsafe-declaration-merging
export interface TauriServiceClient extends ServiceClient {}

/** Real client: Tauri commands and events provided by src-tauri (a thin bridge to m80d). */
// eslint-disable-next-line @typescript-eslint/no-unsafe-declaration-merging
export class TauriServiceClient {
  /** Pending `listen` registrations; awaited so the first state query cannot race them. */
  private pending: Array<Promise<unknown>> = [];
  private topics: readonly string[];
  private topicsRequested = false;

  /** `topics`: extra notification topics to ask the bridge for (default: all features'). */
  constructor(topics: readonly string[] = FEATURE_TOPICS) {
    this.topics = topics;
    for (const f of FEATURES) if (f.client) Object.assign(this, f.client(tauriTransport));
  }

  connectionState = async () => {
    await Promise.allSettled(this.pending);
    return call<ConnectionState>("connection_state");
  };
  status = () => call<Status>("status");
  devicesList = () => call<DevicesList>("devices_list");
  // Through the bridge's generic `rpc` passthrough (no src-tauri change).
  devicesSelect = async (deviceId: string | null) => {
    await call("rpc", { method: "devices.select", params: { device_id: deviceId } });
  };
  pickFolder = (defaultPath?: string) => pick(true, defaultPath);
  pickFile = () => pick(false);

  subscribe(handler: (e: ServiceEvent) => void): Unsubscribe {
    let disposed = false;
    const unlisteners: Array<() => void> = [];
    const mine: Array<Promise<unknown>> = [];
    const add = (p: Promise<() => void>) => {
      const r = p.then((u) => (disposed ? u() : unlisteners.push(u)));
      this.pending.push(r);
      mine.push(r);
    };
    add(listen<ConnectionState>("m80:connection", (e) => handler({ type: "connection", state: e.payload })));
    add(listen<LinkStatus>("m80:link", (e) => handler({ type: "link", link: e.payload })));
    add(listen<StatsSnapshot>("m80:stats", (e) => handler({ type: "stats", stats: e.payload })));
    add(
      listen<NotificationPayload>("m80:notification", (e) =>
        handler({ type: "notification", method: e.payload.method, params: e.payload.params }),
      ),
    );
    this.requestTopics(mine);
    return () => {
      disposed = true;
      unlisteners.forEach((u) => u());
    };
  }

  /**
   * Asks the bridge, once, for the features' extra topics, after the listeners exist so the
   * current values a service sends on subscribe are not missed. The bridge remembers them and
   * re-subscribes on every reconnect. A service that does not know a topic answers -32602; that
   * leaves the other topics and the connection unaffected.
   */
  private requestTopics(listeners: Array<Promise<unknown>>): void {
    if (this.topicsRequested || this.topics.length === 0) return;
    this.topicsRequested = true;
    void Promise.allSettled(listeners)
      .then(() => call("subscribe_topics", { topics: this.topics }))
      .catch((e) => console.warn("m80d did not accept some notification topics:", e));
  }
}
