import getFx from "../../../../../docs/contracts/sound/fixtures/ipc_sound_get.json";
import type { SoundState } from "./types";

/** The browser demo's sound state: the contract's story (built-in speakers at 50 %, microphone idle). */
export const DEMO_SOUND = getFx.result as unknown as SoundState;
