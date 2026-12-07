// Wire types of the `profile.*` IPC methods (docs/contracts/profiles/ipc.md).

import type { Scope } from "../power/types";

export type { Scope };

export type SyncErrorCode = "no_sd_card" | "unsupported" | "no_host_id" | "busy" | "device" | "link";

export interface SyncError {
  code: SyncErrorCode;
  message: string;
}

export interface Section {
  name: string;
  bytes: number | null;
  sha256: string | null;
  error: string | null;
}

/** The device's last ACTIVE in the current session; null while not linked. */
export interface Active {
  host_id: string | null;
  rev: string | null;
  source: "cache" | "sync" | "neutral";
}

export interface DeviceProfile {
  host_id: string;
  name: string;
  rev: string;
  bytes: number;
  /** Unix seconds, 0 unknown. */
  last_used: number;
}

/** Result of `profile.get`, and the params of a `profile` notification. */
export interface Profile {
  host_id: string;
  name: string;
  rev: string;
  synced: boolean;
  syncing: boolean;
  /** Service wall-clock ms of the last confirmation; null before the first. */
  last_sync_ms: number | null;
  error: SyncError | null;
  sections: Section[];
  active_on_device: Active | null;
  device_profiles: DeviceProfile[];
}
