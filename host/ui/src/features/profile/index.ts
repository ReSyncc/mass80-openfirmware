import type { Feature } from "../feature";
import { ProfileScreen } from "./ProfileScreen";
import { profileClient } from "./client";
import { profileMock } from "./mock";

export default {
  id: "profile",
  // Route id `profiles` replaces the planned "Soon" entry, at its order 70: the Computers page
  // (docs/contracts/profiles/README.md "Lanes and ownership").
  routes: [{ id: "profiles", label: "Computers", order: 70, component: ProfileScreen }],
  client: profileClient,
  mock: profileMock,
  // Notification topics this feature reads with useNotification (the bridge subscribes them):
  topics: ["profile"],
} satisfies Feature;
