import type { Transport } from "../../service/transport";
import type { RebootMode } from "./types";

/** Methods this feature adds to `ServiceClient`. */
export interface DeviceClient {
  /** `devices.reboot`: the keyboard restarts; the answer comes before it goes dark. */
  devicesReboot(mode: RebootMode): Promise<void>;
}

declare module "../../service/client" {
  interface ServiceClient extends DeviceClient {}
}

export const deviceClient = (t: Transport): DeviceClient => ({
  devicesReboot: async (mode) => {
    await t.rpc("devices.reboot", { mode });
  },
});
