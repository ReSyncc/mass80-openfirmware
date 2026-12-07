// Wire types of `settings.get` and `time.sync` (host/docs/IPC.md).

export interface TimeSyncResult {
  unix_ms: number;
  tz_min: number;
  tz: string | null;
}

export interface SettingValue {
  key: string;
  value: unknown;
}
