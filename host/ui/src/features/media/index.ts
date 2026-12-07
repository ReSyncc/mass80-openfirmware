import type { Feature } from "../feature";
import { mediaClient } from "./client";
import { DEMO_MEDIA } from "./demo";
import { MediaPanel } from "./MediaPanel";
import { mediaMock } from "./mock";

export default {
  id: "media",
  // No page of its own: the feature contributes a panel to the Appearance page through the UI panel slot
  // (docs/contracts/imaging/README.md "Seams this contract uses", "The UI panel slot").
  panels: [{ slot: "appearance", order: 300, component: MediaPanel }],
  client: mediaClient,
  mock: mediaMock,
  // Notification topics this feature reads with useNotification (the bridge subscribes them).
  topics: ["media"],
  demo: { mediaState: DEMO_MEDIA },
} satisfies Feature;
