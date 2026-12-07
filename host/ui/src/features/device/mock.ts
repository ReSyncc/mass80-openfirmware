import type { MockServiceClient } from "../../service/mockClient";
import type { DeviceClient } from "./client";

export function deviceMock(m: MockServiceClient): DeviceClient {
  return {
    async devicesReboot(mode) {
      await m.enter("devicesReboot", [mode]);
    },
  };
}
