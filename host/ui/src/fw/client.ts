import type { FwStatus } from "./types";

export type { FwClient } from "./types";

/** The status with nothing known (no job, no keyboard, nothing offered): the stubs' starting point. */
export function emptyFwStatus(): FwStatus {
  return { v: 1, job: null, recovery: null, bundled: null, previous: null, keyboard: null, offer: "none" };
}

/** The firmware panel's caption while the app cannot update firmware (design/screens/desktop/device.md). */
export const FIRMWARE_CAPTION = "Updates from the app are not available yet.";
