import type { Capability, SoundState } from "./types";

/** "Loading…" shows only after this long (appearance.md "States"). */
export const LOADING_MS = 300;

export const ONLY_TIP = "Home screen settings are per computer, except 12 or 24 hour time.";
export const DESCRIPTION = "Volume and microphone controls on the keyboard’s Home screen.";
export const SHOW_CAPTION = "A speaker button at the top right of Home opens volume and microphone controls.";
export const LEVEL_CAPTION = "A bar appears briefly on the keyboard when you change volume from keys or the computer.";
export const UNAVAILABLE = "Not available on this computer";

/** The "This computer" row's value: the glyphs (icon names) and the words (appearance.md "Sound capability value"). */
export interface CapabilityValue {
  glyphs: string[];
  text: string;
  /** The reason under the label: only when nothing is available. */
  caption: string | null;
  /** Both switch rows are disabled. */
  off: boolean;
}

/**
 * The design's table of capability combinations. Combinations the table does not list (marked invented) keep its
 * words' style: a microphone with an output that has neither volume nor mute, and volume without mute.
 */
export function capabilityValue(c: Capability): CapabilityValue | null {
  if (c.level === "unknown") return null;
  if (c.level === "unavailable") {
    return { glyphs: ["volx"], text: UNAVAILABLE, caption: c.message?.trim() || null, off: true };
  }
  const volume = c.volume === true;
  const mute = c.mute === true;
  const mic = c.microphone === true;
  const out = volume ? "volu" : "volx";
  if (!volume && !mute) {
    // Invented: the output has no control at all.
    if (mic) return { glyphs: [out, "mic"], text: "No volume or mute control on this output", caption: null, off: false };
    return { glyphs: [out], text: UNAVAILABLE, caption: "No output the app can control was found.", off: true };
  }
  if (volume) {
    if (!mic) return { glyphs: [out], text: "No microphone found", caption: null, off: false };
    return { glyphs: [out, "mic"], text: mute ? "Volume, mute, microphone" : "Volume, microphone", caption: null, off: false };
  }
  const only = "Mute only: this output has no volume control";
  return mic
    ? { glyphs: [out, "mic"], text: only, caption: null, off: false }
    : { glyphs: [out], text: `${only}. No microphone found.`, caption: null, off: false };
}

export const isSound = (v: unknown): v is SoundState => {
  const s = v as Partial<SoundState> | null;
  return (
    !!s &&
    typeof s === "object" &&
    typeof s.enabled === "boolean" &&
    typeof s.level_bar === "boolean" &&
    !!s.capability &&
    typeof s.capability === "object"
  );
};

/** The switches a `home` notification carries (the members are optional in a stale or older service). */
export const homeSwitches = (v: unknown): { sound?: boolean; sound_level?: boolean } | null => {
  const h = v as { sound?: unknown; sound_level?: unknown } | null;
  if (!h || typeof h !== "object") return null;
  const out: { sound?: boolean; sound_level?: boolean } = {};
  if (typeof h.sound === "boolean") out.sound = h.sound;
  if (typeof h.sound_level === "boolean") out.sound_level = h.sound_level;
  return out.sound === undefined && out.sound_level === undefined ? null : out;
};
