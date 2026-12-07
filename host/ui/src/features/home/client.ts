import type { Transport } from "../../service/transport";
import type { Home, HomeSet } from "./types";

/** Methods this feature adds to `ServiceClient`. Naming: wire namespace + verb (`home.get`). */
export interface HomeClient {
  /** This computer's Home layout (never fails; works without a keyboard). */
  homeGet(): Promise<Home>;
  /** Sets the given members. -32602 with `data.key` names the offending param; -32004: the config could not be written. */
  homeSet(params: HomeSet): Promise<Home>;
  /** This computer's name (`profile.get` `name`); null on any error. */
  homeComputerName(): Promise<string | null>;
}

declare module "../../service/client" {
  interface ServiceClient extends HomeClient {}
}

/** Real implementation, through the generic `rpc` passthrough (no src-tauri change needed). */
export const homeClient = (t: Transport): HomeClient => ({
  homeGet: () => t.rpc<Home>("home.get"),
  homeSet: (params) => t.rpc<Home>("home.set", { ...params }),
  homeComputerName: async () => {
    try {
      const p = await t.rpc<{ name?: unknown }>("profile.get");
      return typeof p.name === "string" && p.name ? p.name : null;
    } catch {
      return null;
    }
  },
});
