import type { Transport } from "../../service/transport";
import type { ArtworkResult, Media, MediaCmd } from "./types";

/** Methods this feature adds to `ServiceClient`. Naming: wire namespace + verb (`media.get`). */
export interface MediaClient {
  /** What plays now, the capability and the form (never fails; works without a keyboard). */
  mediaGet(): Promise<Media>;
  /** The same path as a keyboard press. -32602 `data.reason`: nothing_playing, off, not_supported, refused; -32003; -32002. */
  mediaCommand(cmd: MediaCmd): Promise<Record<string, never>>;
  /** The current track's processed cover (84) or background (480) as a PNG; -32602 `no_artwork` when there is none. */
  mediaArtwork(kind: "cover" | "background", size?: number): Promise<ArtworkResult>;
}

declare module "../../service/client" {
  interface ServiceClient extends MediaClient {}
}

/** Real implementation, through the generic `rpc` passthrough (no src-tauri change needed). */
export const mediaClient = (t: Transport): MediaClient => ({
  mediaGet: () => t.rpc<Media>("media.get"),
  mediaCommand: (cmd) => t.rpc<Record<string, never>>("media.command", { cmd }),
  mediaArtwork: (kind, size) =>
    t.rpc<ArtworkResult>("media.artwork", size === undefined ? { kind } : { kind, size }),
});
