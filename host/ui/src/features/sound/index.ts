import type { Feature } from "../feature";
import { soundClient } from "./client";
import { DEMO_SOUND } from "./demo";
import { SoundPanel } from "./SoundPanel";
import { soundMock } from "./mock";

export default {
  id: "sound",
  // No page of its own: the feature contributes a panel to the Appearance page through the UI panel slot
  // (docs/contracts/sound/README.md "The app (sound-ui)").
  panels: [{ slot: "appearance", order: 400, component: SoundPanel }],
  client: soundClient,
  mock: soundMock,
  // Notification topics this feature reads with useNotification (the bridge subscribes them). `home` (the two switches
  // also arrive there) is subscribed by the Home feature.
  topics: ["sound"],
  demo: { soundState: DEMO_SOUND },
} satisfies Feature;
