import type { Feature } from "../feature";
import { settingsClient } from "./client";
import { settingsMock } from "./mock";

// `settings.get` / `settings.set` / `time.sync` for the pages that use them (Display & Sleep, Device). The old Settings
// page is gone: brightness is on Display & Sleep, the clock rows on Device (design/screens/desktop/device.md).
export default {
  id: "settings",
  client: settingsClient,
  mock: settingsMock,
} satisfies Feature;
