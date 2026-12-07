import type { Feature } from "../feature";
import { deviceClient } from "./client";
import { Device } from "./Device";
import { deviceMock } from "./mock";

// The Device page (design/screens/desktop/device.md). The old Settings page's order slot (30).
export default {
  id: "device",
  routes: [{ id: "device", label: "Device", order: 30, component: Device }],
  client: deviceClient,
  mock: deviceMock,
} satisfies Feature;
