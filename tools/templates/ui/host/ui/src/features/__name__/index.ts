import type { Feature } from "../feature";
import { @Name@Screen } from "./@Name@Screen";
import { @name@Client } from "./client";
import { @name@Mock } from "./mock";

export default {
  id: "@name@",
  // order: after the existing entries (overview 10 ... sleep 80). Reusing the id of a planned
  // "Soon" entry (deck, profiles, sleep) replaces it; then use its order (60, 70, 80).
  routes: [{ id: "@name@", label: "@Name@", order: 100, component: @Name@Screen }],
  client: @name@Client,
  mock: @name@Mock,
  // Notification topics this feature reads with useNotification (the bridge subscribes them):
  // topics: ["@name@"],
} satisfies Feature;
