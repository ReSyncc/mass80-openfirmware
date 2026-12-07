import type { ConnectionState, DevicesList, ServiceEvent, Status } from "./types";

export type Unsubscribe = () => void;

/**
 * The only way the UI talks to the m80d service. Methods reject with `ServiceError`.
 * Implementations: `TauriServiceClient` (real) and `MockServiceClient` (tests, browser demo).
 *
 * Declared here: the core methods the shared shell uses. Each feature adds its own methods from its
 * `src/features/<name>/client.ts` by module augmentation, e.g.
 *
 * ```ts
 * declare module "../../service/client" {
 *   interface ServiceClient extends PluginsClient {}
 * }
 * ```
 *
 * and implements them in the `client` (real) and `mock` slices of its `index.ts`.
 */
export interface ServiceClient {
  /** Whether the UI process currently has a connection to the service. */
  connectionState(): Promise<ConnectionState>;
  status(): Promise<Status>;
  devicesList(): Promise<DevicesList>;
  /**
   * `devices.select`: choose between two keyboards by `SerialPortEntry.device_id`; null lets any matching keyboard
   * do (gaps1 "Row 36"). -32602 with `data.reason` `endpoint` when the link endpoint is fixed.
   */
  devicesSelect(deviceId: string | null): Promise<void>;
  /** Native folder / file pickers. Resolve to an absolute path or null if cancelled. */
  /** `defaultPath`: the folder the picker starts in (a path that does not exist is ignored by the system). */
  pickFolder(defaultPath?: string): Promise<string | null>;
  pickFile(): Promise<string | null>;
  /**
   * Connection, link and stats events, plus `notification` events for the extra topics
   * features declare (see `useNotification`).
   */
  subscribe(handler: (e: ServiceEvent) => void): Unsubscribe;
}
