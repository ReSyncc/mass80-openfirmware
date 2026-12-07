import type { Feature } from "../feature";
import { activityClient } from "./client";
import { demoActivity } from "./demo";
import { activityMock } from "./mock";

// The activity history (gaps1 "Row 4"): no route of its own. Overview's Recent panel reads it through
// `useActivity`; the Quick Actions page's Activity panel is the deck feature's.
export default {
  id: "activity",
  client: activityClient,
  mock: activityMock,
  topics: ["activity"],
  demo: { activity: demoActivity() },
} satisfies Feature;
