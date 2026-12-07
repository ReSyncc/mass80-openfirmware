import type { Feature } from "../feature";
import { homeClient } from "./client";
import { DEMO_HOME } from "./demo";
import { HomePanel } from "./HomePanel";
import { homeMock } from "./mock";

export default {
  id: "home",
  // No page of its own: the feature contributes a panel to the Appearance page through the UI panel slot
  // (docs/contracts/imaging/README.md "Seams this contract uses", "The UI panel slot").
  panels: [{ slot: "appearance", order: 200, component: HomePanel }],
  client: homeClient,
  mock: homeMock,
  // Notification topics this feature reads with useNotification (the bridge subscribes them). `settings_device` (the
  // Clock row's `clock.h12`) is subscribed by the power feature.
  topics: ["home"],
  demo: { homeState: DEMO_HOME },
} satisfies Feature;
