// Wire types of the `sound.*` IPC methods (docs/contracts/sound/ipc.md "Types").

export type CapabilityLevel = "full" | "unavailable" | "unknown";

/** What this computer offers; `volume`, `mute` and `microphone` are null while `level` is not `full`. */
export interface Capability {
  level: CapabilityLevel;
  /** `not_supported`, `no_source`, `source_none`, `coreaudio_failed`, `wasapi_failed`: for tests and logs, not for people. */
  reason: string | null;
  /** English, one line, for people; never parsed. */
  message: string | null;
  source: "macos" | "windows" | "fake" | "none";
  volume: boolean | null;
  mute: boolean | null;
  microphone: boolean | null;
}

export type Transport =
  | "built_in"
  | "usb"
  | "bluetooth"
  | "hdmi"
  | "display_port"
  | "airplay"
  | "virtual"
  | "aggregate"
  | "other";

export interface Output {
  name: string;
  transport: Transport;
  volume: number | null;
  volume_settable: boolean;
  muted: boolean | null;
  mute_settable: boolean;
}

export interface Input {
  name: string;
  muted: boolean | null;
  mute_settable: boolean;
  in_use: boolean | null;
}

export interface Device {
  on: boolean;
  requests: number;
}

/** Result of `sound.get`, `sound.set_*`, and the params of a `sound` notification. */
export interface SoundState {
  /** `[home] sound`: the Home switch "Show sound controls on Home". */
  enabled: boolean;
  /** `[home] sound_level`: the switch "Show the level when volume changes". */
  level_bar: boolean;
  capability: Capability;
  output: Output | null;
  input: Input | null;
  device: Device | null;
}
