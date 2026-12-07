import { ServiceError } from "../../service/errors";
import type { MockOptions, MockServiceClient } from "../../service/mockClient";
import type { PowerClient } from "./client";
import { DEFAULT_POLICY, validatePolicy } from "./policy";
import type { HistoryEvent, PartialPolicy, Policy, PowerState, Scope } from "./types";

// This feature's mock state and constructor options, added to the shared mock.
declare module "../../service/mockClient" {
  interface MockOptions {
    powerState?: PowerState;
    powerEvents?: HistoryEvent[];
    /**
     * The policy of the slot that is not in effect (default: a copy of the slot in effect, which is what a
     * "this computer" slot that was never written is). Only a service that reports `slot` answers `slot` requests.
     */
    powerOtherSlot?: Policy;
  }
  interface MockServiceClient {
    /** What `powerGet` resolves to (the slot in effect); `powerSetPolicy` and `powerOverride` update it. */
    powerState: PowerState;
    /** What `powerHistory` resolves to (newest first). */
    powerEvents: HistoryEvent[];
    /** The policy of the slot not in effect; null = "this computer" never written (a copy of the shared one). */
    powerOtherSlot: Policy | null;
    /** What `powerRefresh` does (default: answers `{}`); tests make it fail with `fail("powerRefresh", ...)`. */
    powerRefreshCount: number;
  }
}

function defaultState(): PowerState {
  const now = Date.now();
  return {
    policy: { ...DEFAULT_POLICY, brightness: 55 },
    display: { state: "on", why: "host_active", since_ms: now - 90_000 },
    user: { state: "active", idle_s: 0 },
    override: null,
    scope: "global",
    slot: "global",
  };
}

const keyError = (key: string, msg: string) => ServiceError.rpc(-32602, msg, { key });

/** Mock implementation (tests, browser demo). Every method starts with `m.enter(...)`. */
export function powerMock(m: MockServiceClient, opts: MockOptions): PowerClient {
  m.powerState = opts.powerState ?? defaultState();
  m.powerEvents = opts.powerEvents ?? [];
  m.powerOtherSlot = opts.powerOtherSlot ? { ...opts.powerOtherSlot } : null;
  m.powerRefreshCount = 0;
  /** A service of gaps1 row 7 reports `slot`; one before it neither answers nor accepts the parameter. */
  const slots = () => m.powerState.slot !== undefined;
  const policyOf = (slot: Scope): Policy => {
    const s = m.powerState;
    if (slot === s.scope) return s.policy;
    return m.powerOtherSlot ?? { ...s.policy };
  };
  const checkBrightness = (p: PartialPolicy) => {
    if ("brightness" in p) {
      const b = p.brightness;
      if (b !== null && (typeof b !== "number" || !Number.isInteger(b) || b < 0 || b > 100)) {
        throw keyError("brightness", 'invalid value for "brightness"');
      }
    }
  };
  return {
    async powerGet(slot) {
      await m.enter("powerGet", slot === undefined ? [] : [slot]);
      if (slot !== undefined && !slots()) throw keyError("slot", "unknown parameter slot");
      const out = structuredClone(m.powerState);
      if (slot !== undefined) {
        out.policy = structuredClone(policyOf(slot));
        out.slot = slot;
      }
      return out;
    },
    async powerSetPolicy(policy, scope, slot) {
      await m.enter("powerSetPolicy", slot !== undefined ? [policy, scope, slot] : scope === undefined ? [policy] : [policy, scope]);
      const s = m.powerState;
      if (slot !== undefined && !slots()) throw keyError("slot", "unknown parameter slot");
      if (scope !== undefined && slot !== undefined) throw keyError("slot", "give either scope or slot, not both");
      const bad = validatePolicy(policy, policyOf(slot ?? scope ?? s.scope));
      if (bad) throw keyError(bad.key, `${bad.key} ${bad.msg}`);
      checkBrightness(policy);
      if (slot !== undefined && slot !== s.scope) {
        // The slot not in effect: only the configuration changes (no notification).
        m.powerOtherSlot = { ...policyOf(slot), ...policy };
        return { policy: { ...m.powerOtherSlot }, slot };
      }
      if (scope && scope !== s.scope) {
        const target = policyOf(scope);
        m.powerOtherSlot = s.policy;
        s.policy = { ...target };
        s.scope = scope;
        if (slots()) s.slot = scope;
      }
      s.policy = { ...s.policy, ...policy };
      if (slots() || "brightness" in s.policy) m.notify("power", { policy: { ...s.policy }, scope: s.scope });
      return slots() ? { policy: { ...s.policy }, slot: s.scope } : { policy: { ...s.policy } };
    },
    async powerRefresh() {
      await m.enter("powerRefresh", []);
      const d = m.powerState.display;
      if (m.link.state !== "linked") throw ServiceError.rpc(-32000, "not linked");
      if (!d || d.state !== "on") {
        throw ServiceError.rpc(-32001, "device error: display not on", { device_code: 3, device_msg: "display not on" });
      }
      m.powerRefreshCount++;
      return {};
    },
    async powerOverride(mode, forS) {
      await m.enter("powerOverride", forS === undefined ? [mode] : [mode, forS]);
      m.powerState.override =
        mode === "none" ? null : { mode, until_ms: forS === undefined ? null : Date.now() + forS * 1000 };
      return {};
    },
    async powerHistory() {
      await m.enter("powerHistory", []);
      return { events: structuredClone(m.powerEvents) };
    },
  };
}
