import type { Feature } from "../feature";
import { Sleep } from "./Sleep";
import { powerClient } from "./client";
import { powerMock } from "./mock";

export default {
  id: "power",
  // The route keeps the id and order of the planned "Soon" entry, which it replaces.
  routes: [{ id: "sleep", label: "Display & Sleep", order: 80, component: Sleep }],
  client: powerClient,
  mock: powerMock,
  topics: ["power", "settings_device"],
} satisfies Feature;
