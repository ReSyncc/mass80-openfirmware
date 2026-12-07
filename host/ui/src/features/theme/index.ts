import type { Feature } from "../feature";
import { ThemeApplier } from "./ThemeApplier";
import { ThemeScreen } from "./ThemeScreen";
import { themeClient } from "./client";
import { themeMock } from "./mock";

export default {
  id: "theme",
  // Route id `appearance`, order 100 until the sidebar change (docs/contracts/theme/README.md
  // "Lanes and ownership").
  routes: [{ id: "appearance", label: "Appearance", order: 100, component: ThemeScreen }],
  client: themeClient,
  mock: themeMock,
  // Notification topics this feature reads with useNotification (the bridge subscribes them):
  topics: ["theme"],
  // The runtime applier: rendered once for the app's lifetime by the shell's root hook.
  root: ThemeApplier,
} satisfies Feature;
