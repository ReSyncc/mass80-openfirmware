import type { LogTail, LoginItem, ServiceLifecycle } from "./types";

/** The app commands of the lifecycle contract (ipc.md §3), as the screens use them. */
export interface LifecycleClient {
  state(): Promise<ServiceLifecycle>;
  start(): Promise<ServiceLifecycle>;
  stop(): Promise<ServiceLifecycle>;
  restart(): Promise<ServiceLifecycle>;
  loginItem(): Promise<LoginItem>;
  setLoginItem(enabled: boolean): Promise<LoginItem>;
  useThisCopy(): Promise<LoginItem>;
  log(lines?: number): Promise<LogTail>;
  reveal(what: "log" | "config"): Promise<void>;
  details(): Promise<string>;
  ackNotice(): Promise<ServiceLifecycle>;
  dismissIncident(): Promise<ServiceLifecycle>;
  /** Every `m80:service` event; returns the unsubscribe function. */
  subscribe(handler: (s: ServiceLifecycle) => void): () => void;
}
