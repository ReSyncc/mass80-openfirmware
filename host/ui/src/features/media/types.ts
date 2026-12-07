// Wire types of the `media.*` IPC methods (docs/contracts/media/ipc.md; Rust: m80_ipc::api::media).

export type CapabilityLevel = "full" | "transport" | "unavailable" | "unknown";
export type MediaSource = "macos" | "windows" | "fake" | "none";
/** The form the service chooses now. */
export type Form = "full" | "no_artwork" | "transport" | "absent";
export type MediaCmd = "previous" | "play_pause" | "next";

export interface Capability {
  level: CapabilityLevel;
  /** A code (`helper_denied`, `no_media_remote`, `off` ...), null with `full`. */
  reason: string | null;
  /** One English line for people; never parsed. */
  message: string | null;
  source: MediaSource;
}

export interface NowPlaying {
  app_id: string | null;
  app: string | null;
  source: string | null;
  title: string | null;
  artist: string | null;
  album: string | null;
  playing: boolean | null;
  duration_ms: number | null;
  /** True at the service time `at_ms`, advancing at `rate`. */
  position_ms: number | null;
  at_ms: number | null;
  rate: number | null;
  /** SHA-256 hex of the two processed files, when they exist. */
  artwork: { cover: string; background: string } | null;
  /** The commands the player honours now; absent when the source cannot tell (all three enabled). */
  can?: MediaCmd[];
}

/** `media.get` and the `media` notification. */
export interface Media {
  enabled: boolean;
  capability: Capability;
  form: Form;
  /** Why `form` is not `full`; null with `full`. */
  why: string | null;
  /** What plays, before the form is applied; null when nothing plays or media is off. */
  now: NowPlaying | null;
  /** The last state the keyboard accepted; null while not linked or without `media`. */
  device: { form: Form; track: number } | null;
}

export interface ArtworkResult {
  w: number;
  h: number;
  png_base64: string;
}
