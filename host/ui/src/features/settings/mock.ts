import { ServiceError } from "../../service/errors";
import type { MockOptions, MockServiceClient } from "../../service/mockClient";
import { UNLINKED_KEY } from "../power/policy";
import type { SettingsClient } from "./client";

declare module "../../service/mockClient" {
  interface MockOptions {
    brightness?: number;
    /**
     * The keyboard's `power.unlinked_off_s` (clock contract); default 1800. `null` is a firmware before the clock
     * contract: `settings.get` and `settings.set` answer -32001 with `device_code` 4.
     */
    unlinkedOffS?: number | null;
  }
  interface MockServiceClient {
    /** The device's brightness setting (`settings.get/set "brightness"`). */
    brightness: number;
    /** The keyboard's `power.unlinked_off_s` in seconds (0 = never); null = a firmware without the key. */
    unlinkedOffS: number | null;
  }
}

export function settingsMock(m: MockServiceClient, opts: MockOptions): SettingsClient {
  m.brightness = opts.brightness ?? 80;
  m.unlinkedOffS = opts.unlinkedOffS === undefined ? 1800 : opts.unlinkedOffS;
  /** What the service answers for a keyboard-wide key (docs/contracts/clock/ipc.md). */
  const unlinked = (key: string) => {
    if (key !== UNLINKED_KEY) return false;
    if (m.link.state !== "linked") throw ServiceError.rpc(-32000, "not linked");
    if (m.unlinkedOffS === null) {
      throw ServiceError.rpc(-32001, `device error: ${key} (unknown key (4))`, { device_code: 4, device_error: "unknown key", device_msg: key });
    }
    return true;
  };
  return {
    async timeSync() {
      await m.enter("timeSync", []);
      return { unix_ms: Date.now(), tz_min: -420, tz: "MST7MDT,M3.2.0,M11.1.0" };
    },
    async settingsGet(key) {
      await m.enter("settingsGet", [key]);
      if (unlinked(key)) return { key, value: m.unlinkedOffS };
      return { key, value: key === "brightness" ? m.brightness : null };
    },
    async settingsSet(key, value) {
      await m.enter("settingsSet", [key, value]);
      if (unlinked(key)) {
        // The keyboard takes 0 (never) or whole minutes from 1 min to 24 h (clock contract, fixtures/ipc_settings_set_unlinked_off_error.json).
        if (typeof value !== "number" || !Number.isInteger(value) || (value !== 0 && (value < 60 || value > 86400 || value % 60 !== 0))) {
          throw ServiceError.rpc(-32001, `device error: ${key} (bad payload (2))`, { device_code: 2, device_error: "bad payload", device_msg: key });
        }
        m.unlinkedOffS = value;
        return;
      }
      if (key === "brightness") m.brightness = value as number;
    },
  };
}
