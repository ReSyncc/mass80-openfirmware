import type { Transport } from "../../service/transport";

/**
 * What the lifecycle screens need from the service client (docs/contracts/lifecycle/ipc.md §1 "Problem", `Action`): the
 * `call` action of a problem sends a service method of the problem's own area. The app commands (start, stop, …)
 * are not here: they are `LifecycleClient`'s (src/lifecycle/).
 */
export interface LifecycleServiceClient {
  /** Sends `method` with `params` (default `{}`) and returns its result unchanged. */
  problemCall(method: string, params?: Record<string, unknown>): Promise<unknown>;
}

declare module "../../service/client" {
  interface ServiceClient extends LifecycleServiceClient {}
}

export const lifecycleClient = (t: Transport): LifecycleServiceClient => ({
  problemCall: (method, params) => t.rpc(method, params ?? {}),
});
