import type { Feature } from "../feature";
import { imagingClient } from "./client";
import { DEMO_IMAGING } from "./demo";
import { ImagingPanel } from "./ImagingPanel";
import { imagingMock } from "./mock";

export default {
  id: "imaging",
  // No page of its own: the feature contributes a panel to the Appearance page through the UI panel slot
  // (docs/contracts/imaging/README.md "Seams this contract uses", "The UI panel slot").
  panels: [{ slot: "appearance", order: 100, component: ImagingPanel }],
  client: imagingClient,
  mock: imagingMock,
  // Notification topics this feature reads with useNotification (the bridge subscribes them).
  topics: ["imaging"],
  demo: { imagingState: DEMO_IMAGING },
} satisfies Feature;
