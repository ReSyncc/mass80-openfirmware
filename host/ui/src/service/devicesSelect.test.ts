import { describe, expect, it } from "vitest";
import list from "../../../../docs/contracts/gaps1/fixtures/ipc_devices_list.json";
import endpointError from "../../../../docs/contracts/gaps1/fixtures/ipc_devices_select_endpoint_error.json";
import badId from "../../../../docs/contracts/gaps1/fixtures/ipc_devices_select_bad_id_error.json";
import { MockServiceClient } from "./mockClient";
import type { DevicesList } from "./types";

const devices = list.result as unknown as DevicesList;

describe("devices.select (gaps1 Row 36) on the mock client", () => {
  it("chooses a keyboard by its device id, and null lets any do; devices.list reports `selected`", async () => {
    const c = new MockServiceClient({ devices });
    expect((await c.devicesList()).selected).toBe("a1b2c3d4e5f6");
    await c.devicesSelect("0a0b0c0d0e0f");
    expect((await c.devicesList()).selected).toBe("0a0b0c0d0e0f");
    await c.devicesSelect(null);
    expect((await c.devicesList()).selected).toBeNull();
    expect(c.callsOf("devicesSelect")).toEqual([["0a0b0c0d0e0f"], [null]]);
  });

  it("refuses a bad id and a fixed endpoint with -32602 as the contract's fixtures do", async () => {
    const c = new MockServiceClient({ devices });
    await expect(c.devicesSelect(badId.params.device_id)).rejects.toMatchObject({ code: badId.error.code, data: badId.error.data });
    const fixed = new MockServiceClient({ devices: { ...devices, endpoint: "tcp://127.0.0.1:7880" } });
    await expect(fixed.devicesSelect("0a0b0c0d0e0f")).rejects.toMatchObject({ code: endpointError.error.code, data: endpointError.error.data });
    expect((await fixed.devicesList()).selected).toBe("a1b2c3d4e5f6"); // nothing changed
  });
});
