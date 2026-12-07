import type { Feature } from "../feature";
import { Overview } from "./Overview";

// Uses only core methods (status, devicesList) and ServiceProvider state.
export default {
  id: "overview",
  routes: [{ id: "overview", label: "Overview", order: 10, component: Overview }],
} satisfies Feature;
