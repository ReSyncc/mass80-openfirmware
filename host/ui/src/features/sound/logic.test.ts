import { describe, expect, it } from "vitest";
import get from "../../../../../docs/contracts/sound/fixtures/ipc_sound_get.json";
import { capabilityValue, homeSwitches, isSound } from "./logic";
import type { Capability, SoundState } from "./types";

const cap = (c: Partial<Capability>): Capability => ({ ...(get.result.capability as Capability), ...c });

describe("capabilityValue", () => {
  it("is the design's table", () => {
    expect(capabilityValue(cap({}))?.text).toBe("Volume, mute, microphone");
    expect(capabilityValue(cap({ volume: false }))?.text).toBe("Mute only: this output has no volume control");
    expect(capabilityValue(cap({ microphone: false }))?.text).toBe("No microphone found");
    expect(capabilityValue(cap({ volume: false, microphone: false }))?.text).toBe(
      "Mute only: this output has no volume control. No microphone found.",
    );
  });
  it("unavailable: the message is the caption and the switches are off; unknown: nothing", () => {
    expect(capabilityValue(cap({ level: "unavailable", message: " Not on this system ", volume: null }))).toEqual({
      glyphs: ["volx"],
      text: "Not available on this computer",
      caption: "Not on this system",
      off: true,
    });
    expect(capabilityValue(cap({ level: "unknown" }))).toBeNull();
  });
});

describe("guards", () => {
  it("isSound needs the two switches and a capability", () => {
    expect(isSound(get.result as SoundState)).toBe(true);
    expect(isSound({ enabled: true })).toBe(false);
    expect(isSound(null)).toBe(false);
  });
  it("homeSwitches reads only the two booleans", () => {
    expect(homeSwitches({ media: true, sound: false })).toEqual({ sound: false });
    expect(homeSwitches({ sound_level: true, sound: "x" })).toEqual({ sound_level: true });
    expect(homeSwitches({ media: true })).toBeNull();
    expect(homeSwitches(3)).toBeNull();
  });
});
