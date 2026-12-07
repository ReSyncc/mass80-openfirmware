import { ServiceError } from "../../service/errors";
import type { MockOptions, MockServiceClient } from "../../service/mockClient";
import type { MediaClient } from "./client";
import type { Media, MediaCmd } from "./types";
import artworkFx from "../../../../../docs/contracts/media/fixtures/ipc_media_artwork.json";
import getFx from "../../../../../docs/contracts/media/fixtures/ipc_media_get.json";

// This feature's mock state and constructor options, added to the shared mock.
declare module "../../service/mockClient" {
  interface MockOptions {
    /** What `media.get` answers (default: the contract's `ipc_media_get.json`, Music playing with artwork). */
    mediaState?: Media;
  }
  interface MockServiceClient {
    /** What `mediaGet` resolves to; `mediaCommand` changes it as the service would (play/pause flips `now.playing`). */
    mediaState: Media;
  }
}

const bad = (key: string, reason: string, message: string) => ServiceError.rpc(-32602, message, { key, reason });
const CMDS: MediaCmd[] = ["previous", "play_pause", "next"];

/**
 * Mock implementation (tests, browser demo). Every method starts with `m.enter(...)`. `mediaCommand` and `mediaArtwork`
 * apply the refusals of `ipc.md` "Errors" to the state, so a panel that skips a check meets the same error as against
 * the service.
 */
export function mediaMock(m: MockServiceClient, opts: MockOptions): MediaClient {
  m.mediaState = structuredClone(opts.mediaState ?? (getFx.result as unknown as Media));
  return {
    async mediaGet() {
      await m.enter("mediaGet", []);
      return structuredClone(m.mediaState);
    },
    async mediaCommand(cmd) {
      await m.enter("mediaCommand", [cmd]);
      if (!CMDS.includes(cmd)) throw bad("cmd", "bad_value", "cmd must be previous, play_pause or next");
      const s = m.mediaState;
      if (!s.enabled) throw bad("cmd", "off", "media is off");
      if (s.capability.level === "unavailable") throw ServiceError.rpc(-32003, "not available", { reason: s.capability.reason });
      if (!s.now) throw bad("cmd", "nothing_playing", "nothing is playing");
      if (s.now.can && !s.now.can.includes(cmd)) throw bad("cmd", "not_supported", "the player does not allow it");
      if (cmd === "play_pause" && s.now.playing !== null) s.now = { ...s.now, playing: !s.now.playing };
      return {};
    },
    async mediaArtwork(kind, size) {
      await m.enter("mediaArtwork", [kind, size]);
      if (kind !== "cover" && kind !== "background") throw bad("kind", "bad_value", "kind must be cover or background");
      if (!m.mediaState.now?.artwork) throw bad("kind", "no_artwork", "no artwork for this track");
      const side = size ?? (kind === "cover" ? 84 : 480);
      // The contract's flat-colour PNG (84 x 84); the size it reports is the one asked for.
      return { w: side, h: side, png_base64: artworkFx.result.png_base64 };
    },
  };
}
