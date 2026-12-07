import type { Transport } from "../../service/transport";
import type { SettingValue, TimeSyncResult } from "./types";

/** Methods this feature adds to `ServiceClient`. */
export interface SettingsClient {
  timeSync(): Promise<TimeSyncResult>;
  settingsGet(key: string): Promise<SettingValue>;
  settingsSet(key: string, value: unknown): Promise<void>;
}

declare module "../../service/client" {
  interface ServiceClient extends SettingsClient {}
}

export const settingsClient = (t: Transport): SettingsClient => ({
  timeSync: () => t.command<TimeSyncResult>("time_sync"),
  settingsGet: (key) => t.command<SettingValue>("settings_get", { key }),
  settingsSet: async (key, value) => {
    await t.command("settings_set", { key, value });
  },
});
