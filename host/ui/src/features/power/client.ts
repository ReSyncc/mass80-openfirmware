import type { Transport } from "../../service/transport";
import type { OverrideMode, PartialPolicy, Policy, PowerHistory, PowerState, Scope } from "./types";

/** Methods this feature adds to `ServiceClient`. Naming: wire namespace + verb (`power.get`). */
export interface PowerClient {
  /** `slot` reads that slot's policy without changing the scope in effect (gaps1 row 7); send it only to a service that reported `slot`. */
  powerGet(slot?: Scope): Promise<PowerState>;
  /**
   * Validated, applied and persisted by the service; -32602 with `data.key` for a bad value. `scope` switches the
   * scope in effect, `slot` writes that slot without switching (never both: -32602 `data.key` `slot`).
   */
  powerSetPolicy(policy: PartialPolicy, scope?: Scope, slot?: Scope): Promise<{ policy: Policy; slot?: Scope }>;
  /** Starts a ghosting-clearing pass on the keyboard (gaps1 row 9); answers once the device did. */
  powerRefresh(): Promise<Record<string, never>>;
  powerOverride(mode: OverrideMode, forS?: number): Promise<Record<string, never>>;
  powerHistory(): Promise<PowerHistory>;
}

declare module "../../service/client" {
  interface ServiceClient extends PowerClient {}
}

/** Real implementation, through the generic `rpc` passthrough (no src-tauri change needed). */
export const powerClient = (t: Transport): PowerClient => ({
  powerGet: (slot) => (slot ? t.rpc<PowerState>("power.get", { slot }) : t.rpc<PowerState>("power.get")),
  powerSetPolicy: (policy, scope, slot) =>
    t.rpc("power.set_policy", { policy, ...(scope ? { scope } : {}), ...(slot ? { slot } : {}) }),
  powerRefresh: () => t.rpc("power.refresh"),
  powerOverride: (mode, forS) => t.rpc("power.override", forS === undefined ? { mode } : { mode, for_s: forS }),
  powerHistory: () => t.rpc<PowerHistory>("power.history"),
});
