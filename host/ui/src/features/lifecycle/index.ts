import type { Feature } from "../feature";
import { lifecycleClient } from "./client";
import { lifecycleMock } from "./mock";

// No page: the lifecycle screens live in src/lifecycle/ and are placed by the shell (sidebar row, page bodies, page
// header, Overview's Service panel). This feature gives them what the registry convention provides: the `problems`
// notification topic (the bridge subscribes it) and the service call a problem's `call` action sends.
export default {
  id: "lifecycle",
  client: lifecycleClient,
  mock: lifecycleMock,
  topics: ["problems"],
} satisfies Feature;
