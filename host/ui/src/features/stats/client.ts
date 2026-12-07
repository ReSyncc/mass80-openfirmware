import type { Transport } from "../../service/transport";
import type { StatsLayout } from "./types";

/** Methods this feature adds to `ServiceClient`. */
export interface StatsClient {
  /** Which stats the keyboard shows, in order, and the cadence; -32601 from a service before gaps1 rows 10 and 11. */
  statsLayoutGet(): Promise<StatsLayout>;
  /**
   * Changes the layout, all or nothing; answers the layout after the change. -32602 `data.key` `shown` / `interval_ms`;
   * -32004 when the configuration could not be written (nothing changed). Works with no keyboard linked.
   */
  statsLayoutSet(change: Partial<StatsLayout>): Promise<StatsLayout>;
}

declare module "../../service/client" {
  interface ServiceClient extends StatsClient {}
}

export const statsClient = (t: Transport): StatsClient => ({
  statsLayoutGet: () => t.rpc<StatsLayout>("stats.layout.get"),
  statsLayoutSet: (change) => t.rpc<StatsLayout>("stats.layout.set", { ...change }),
});
