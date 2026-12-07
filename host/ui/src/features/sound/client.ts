import type { Transport } from "../../service/transport";
import type { SoundState } from "./types";

/** Params of `home.set` the Sound panel sends: one switch at a time (home contract, R2 members). */
export type SoundSwitch = { sound: boolean } | { sound_level: boolean };

/** What `home.set` answers, as far as this panel reads it. */
export interface SoundSwitches {
  sound?: boolean;
  sound_level?: boolean;
}

/**
 * Methods this feature adds to `ServiceClient`. Naming: wire namespace + verb (`sound.get`). The two switches are not
 * `sound.*` methods: they are `home.set {"sound"}` and `home.set {"sound_level"}` (the Home feature's method, called here
 * under this feature's own name so the panel does not depend on the Home feature being registered).
 */
export interface SoundClient {
  /** This computer's sound state (never fails; works without a keyboard). */
  soundGet(): Promise<SoundState>;
  /** One switch: `home.set {"sound"}` or `{"sound_level"}`. -32602 with `data.key`: an older service; -32004: the config could not be written. */
  soundSetSwitch(params: SoundSwitch): Promise<SoundSwitches>;
  /** This computer's name (`profile.get` `name`); null on any error. */
  soundComputerName(): Promise<string | null>;
}

declare module "../../service/client" {
  interface ServiceClient extends SoundClient {}
}

/** Real implementation, through the generic `rpc` passthrough (no src-tauri change needed). */
export const soundClient = (t: Transport): SoundClient => ({
  soundGet: () => t.rpc<SoundState>("sound.get"),
  soundSetSwitch: (params) => t.rpc<SoundSwitches>("home.set", { ...params }),
  soundComputerName: async () => {
    try {
      const p = await t.rpc<{ name?: unknown }>("profile.get");
      return typeof p.name === "string" && p.name ? p.name : null;
    } catch {
      return null;
    }
  },
});
