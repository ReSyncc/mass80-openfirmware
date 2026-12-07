import { ServiceError } from "../../service/errors";
import type { MockOptions, MockServiceClient } from "../../service/mockClient";
import type { ActivityClient } from "./client";
import type { ActivityEntry } from "./types";

// This feature's mock state and constructor options, added to the shared mock.
declare module "../../service/mockClient" {
  interface MockOptions {
    /** The history `activity.recent` answers from (any order; newest first by `id` on the way out). */
    activity?: ActivityEntry[];
  }
  interface MockServiceClient {
    /** The history; `addActivity` appends one and notifies. */
    activity: ActivityEntry[];
    /** Records an entry as the service would: keeps it and sends the `activity` notification. */
    addActivity(entry: ActivityEntry): void;
  }
}

/** Mock implementation (tests, browser demo). Every method starts with `m.enter(...)`. */
export function activityMock(m: MockServiceClient, opts: MockOptions): ActivityClient {
  m.activity = structuredClone(opts.activity ?? []);
  m.addActivity = (entry) => {
    m.activity.push(structuredClone(entry));
    m.notify("activity", structuredClone(entry));
  };
  return {
    async activityRecent(params) {
      await m.enter("activityRecent", params === undefined ? [] : [params]);
      const limit = params?.limit ?? 50;
      if (!Number.isInteger(limit) || limit < 1 || limit > 200) {
        throw ServiceError.rpc(-32602, "limit must be 1 to 200", { key: "limit" });
      }
      const kinds = params?.kinds;
      const entries = [...m.activity]
        .filter((e) => !kinds || kinds.includes(e.kind))
        .sort((a, b) => b.id - a.id)
        .slice(0, limit);
      return { entries: structuredClone(entries) };
    },
  };
}
