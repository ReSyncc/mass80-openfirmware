import { ServiceError } from "../../service/errors";
import type { MockOptions, MockServiceClient } from "../../service/mockClient";
import type { StatsClient } from "./client";
import { DEFAULT_LAYOUT, INTERVALS_MS, MAX_SHOWN, STAT_IDS, type StatsLayout } from "./types";

declare module "../../service/mockClient" {
  interface MockOptions {
    /** The stored layout (default: the default one). */
    statsLayout?: StatsLayout;
    /** A service before gaps1 rows 10 and 11: `stats.layout.*` answer -32601. */
    statsLayoutMissing?: boolean;
  }
  interface MockServiceClient {
    statsLayout: StatsLayout;
    statsLayoutMissing: boolean;
  }
}

const keyError = (key: string, message: string) => ServiceError.rpc(-32602, message, { key });

/** The refusals of `stats.layout.set`, in the contract's words: `data.key` `shown` or `interval_ms`. */
export function checkLayoutChange(change: Partial<StatsLayout>): void {
  if (change.shown === undefined && change.interval_ms === undefined) throw keyError("shown", "give shown or interval_ms");
  const { shown, interval_ms } = change;
  if (shown !== undefined) {
    const ok =
      Array.isArray(shown) &&
      shown.length >= 1 &&
      shown.length <= MAX_SHOWN &&
      new Set(shown).size === shown.length &&
      shown.every((s) => (STAT_IDS as readonly string[]).includes(s));
    if (!ok) throw keyError("shown", "shown holds 1 to 4 different stats");
  }
  if (interval_ms !== undefined && !(INTERVALS_MS as readonly number[]).includes(interval_ms)) {
    throw keyError("interval_ms", "interval_ms must be 1000, 2000 or 5000");
  }
}

export function statsMock(m: MockServiceClient, opts: MockOptions): StatsClient {
  m.statsLayout = structuredClone(opts.statsLayout ?? DEFAULT_LAYOUT);
  m.statsLayoutMissing = opts.statsLayoutMissing ?? false;
  const missing = () => ServiceError.rpc(-32601, "method not found");
  return {
    async statsLayoutGet() {
      await m.enter("statsLayoutGet", []);
      if (m.statsLayoutMissing) throw missing();
      return structuredClone(m.statsLayout);
    },
    async statsLayoutSet(change) {
      await m.enter("statsLayoutSet", [change]);
      if (m.statsLayoutMissing) throw missing();
      checkLayoutChange(change);
      m.statsLayout = { ...m.statsLayout, ...structuredClone(change) } as StatsLayout;
      return structuredClone(m.statsLayout);
    },
  };
}
