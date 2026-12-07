import { createContext, useContext } from "react";
import { useService } from "../state/ServiceProvider";
import type { FwCheck, FwClient, FwSource, FwStatus } from "./types";

/** What the flow's dialog shows. A job is followed by `jobId`, or (null) whichever job the service reports. */
export type FlowView =
  | { kind: "review"; check: FwCheck; transfers: boolean }
  | { kind: "job"; jobId: number | null };

export interface FwState {
  client: FwClient;
  /** The last `FwStatus`; null until the first answer (and while the service cannot answer). */
  status: FwStatus | null;
  /** `fw.status` answered (true), or the service has no `fw.*` (false, `-32601`); null: not known yet. */
  available: boolean | null;
  flow: FlowView | null;
  setFlow: (f: FlowView | null) => void;
  /** Sources whose `fw.check` is running: the control that opened it is disabled (`aria-busy`). */
  busy: ReadonlySet<string>;
  /** Opens the review for `source` once `fw.check` answers. */
  openReview: (source: FwSource) => Promise<void>;
  /** The system's open dialog, then the review of that file. Closing the dialog does nothing. */
  chooseFile: () => Promise<void>;
  /** Opens the flow at the current job ("Show progress", "Show"). */
  showJob: () => void;
  closeFlow: () => void;
  /** Takes a status the service answered a command with. */
  adopt: (s: FwStatus) => void;
}

export const Ctx = createContext<FwState | null>(null);

/** The fw state and its controls. */
export function useFw(): FwState {
  const v = useContext(Ctx);
  if (!v) throw new Error("useFw outside an FwProvider");
  return v;
}

/** The fw state, or null outside an FwProvider (screens that only react to it). */
export function useFwOptional(): FwState | null {
  return useContext(Ctx);
}

/**
 * The safe-mode state the screens show: the service's own, except while a recovery is pending. Recovery is not safe
 * mode: although the chip's port is on the bus, the app shows "Not connected" and the no-keyboard body (FU-DC4).
 */
export function useEffectiveSafeMode(): boolean {
  const { safeMode } = useService();
  const fw = useFwOptional();
  return safeMode && !fw?.status?.recovery;
}
