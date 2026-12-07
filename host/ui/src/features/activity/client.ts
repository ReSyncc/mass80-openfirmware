import type { Transport } from "../../service/transport";
import type { ActivityEntry, ActivityRecentParams } from "./types";

/** Methods this feature adds to `ServiceClient`. Naming: wire namespace + verb (`activity.recent`). */
export interface ActivityClient {
  /** The newest entries first. -32602 with `data.key` `limit` or `kinds` for a bad parameter. */
  activityRecent(params?: ActivityRecentParams): Promise<{ entries: ActivityEntry[] }>;
}

declare module "../../service/client" {
  interface ServiceClient extends ActivityClient {}
}

/** Real implementation, through the generic `rpc` passthrough (no src-tauri change needed). */
export const activityClient = (t: Transport): ActivityClient => ({
  activityRecent: (params) => t.rpc<{ entries: ActivityEntry[] }>("activity.recent", { ...params }),
});
