import { useService } from "../state/ServiceProvider";
import { useLifecycle } from "./LifecycleProvider";
import type { LifecycleState, ServiceLifecycle } from "./types";

export interface ServiceView {
  /** What the Supervisor last said (null until it answered). */
  lifecycle: ServiceLifecycle | null;
  /**
   * The state the screens show. It is the Supervisor's, except that `running` counts only while the bridge's
   * connection is confirmed (`m80:connection`): a `running` state with no confirmed connection, or no answer
   * yet with the connection down, shows as `checking` (its line comes after 300 ms); no answer yet with the connection up, as `running`.
   */
  state: LifecycleState;
  /** Pages show their own content (the connection is confirmed). */
  up: boolean;
}

/** The state of the service as the sidebar, the page bodies, the panel and the banners show it. */
export function useServiceView(): ServiceView {
  const { lifecycle } = useLifecycle();
  const { availability } = useService();
  const up = availability === "linked" || availability === "no-device";
  if (!lifecycle) return { lifecycle, state: up ? "running" : "checking", up };
  if (lifecycle.state === "running" && !up) return { lifecycle, state: "checking", up };
  return { lifecycle, state: lifecycle.state, up };
}
