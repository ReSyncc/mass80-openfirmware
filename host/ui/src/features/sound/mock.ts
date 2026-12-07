import type { MockOptions, MockServiceClient } from "../../service/mockClient";
import type { SoundClient } from "./client";
import { homeSwitches } from "./logic";
import type { SoundState } from "./types";
import getFx from "../../../../../docs/contracts/sound/fixtures/ipc_sound_get.json";

// This feature's mock state and constructor option, added to the shared mock.
declare module "../../service/mockClient" {
  interface MockOptions {
    /** What `sound.get` answers (default: the contract's `ipc_sound_get.json`: built-in speakers at 50 %, microphone idle). */
    soundState?: SoundState;
  }
  interface MockServiceClient {
    /** What `soundGet` resolves to; a `home` notification carrying the switches changes it as the service would. */
    soundState: SoundState;
  }
}

/**
 * Mock implementation (tests, browser demo). Every method starts with `m.enter(...)`. The two switches are Home settings
 * (`home.set`, the Home feature's mock): when a `home` notification changes them, this mock follows and sends the `sound`
 * notification the service sends with it, with `output` and `input` null while `sound` is off.
 */
export function soundMock(m: MockServiceClient, opts: MockOptions): SoundClient {
  m.soundState = structuredClone(opts.soundState ?? (getFx.result as unknown as SoundState));
  m.subscribe((e) => {
    if (e.type !== "notification" || e.method !== "home") return;
    const sw = homeSwitches(e.params);
    if (!sw) return;
    const s = m.soundState;
    const next: SoundState = { ...s, enabled: sw.sound ?? s.enabled, level_bar: sw.sound_level ?? s.level_bar };
    if (!next.enabled) {
      next.output = null;
      next.input = null;
    }
    if (next.enabled === s.enabled && next.level_bar === s.level_bar) return;
    m.soundState = next;
    m.notify("sound", structuredClone(next));
  });
  return {
    async soundSetSwitch(params) {
      await m.enter("soundSetSwitch", [params]);
      // The Home feature's mock validates, stores and notifies, as the service does.
      return m.homeSet(params);
    },
    async soundComputerName() {
      await m.enter("soundComputerName", []);
      try {
        return (await m.profileGet()).name || null;
      } catch {
        return null;
      }
    },
    async soundGet() {
      await m.enter("soundGet", []);
      return structuredClone(m.soundState);
    },
  };
}
