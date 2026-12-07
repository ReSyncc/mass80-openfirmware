import type { Feature } from "../feature";
import { Stats } from "./Stats";
import { statsClient } from "./client";
import { statsMock } from "./mock";

// The values come from ServiceProvider state (status, `stats` events); the layout from `stats.layout.*`.
export default {
  id: "stats",
  routes: [{ id: "stats", label: "Stats", order: 20, component: Stats }],
  client: statsClient,
  mock: statsMock,
} satisfies Feature;
