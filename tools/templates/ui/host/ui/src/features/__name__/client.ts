import type { Transport } from "../../service/transport";
import type { @Name@State } from "./types";

/** Methods this feature adds to `ServiceClient`. Naming: wire namespace + verb (`@name@.get`). */
export interface @Name@Client {
  @name@Get(): Promise<@Name@State>;
}

declare module "../../service/client" {
  interface ServiceClient extends @Name@Client {}
}

/** Real implementation, through the generic `rpc` passthrough (no src-tauri change needed). */
export const @name@Client = (t: Transport): @Name@Client => ({
  @name@Get: () => t.rpc<@Name@State>("@name@.get"),
});
