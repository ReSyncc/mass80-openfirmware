import type { Feature } from "../feature";
import { pluginsClient } from "./client";
import { DEMO_PLUGINS, pluginsMock } from "./mock";
import { Plugins } from "./Plugins";

export default {
  id: "plugins",
  routes: [{ id: "plugins", label: "Plugins", order: 40, component: Plugins }],
  client: pluginsClient,
  mock: pluginsMock,
  demo: { plugins: DEMO_PLUGINS },
} satisfies Feature;
