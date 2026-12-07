import { ServiceError, describeError, toServiceError } from "../../service/errors";
import type { Media, MediaCmd } from "./types";

/** The capability line's pill and sentence (design/screens/desktop/appearance.md "Media capability line"). */
export interface CapabilityLine {
  /** Null while the level is not known yet: no pill, the sentence is "Loading…". */
  pill: { label: string; tone: "ok" | "warn" | "off" } | null;
  sentence: string;
}

/** `capability.message` with its first letter in lower case and no full stop of its own. */
export function messageTail(message: string | null): string | null {
  const t = message?.trim().replace(/\.+$/, "");
  if (!t) return null;
  return t.charAt(0).toLowerCase() + t.slice(1);
}

export function capabilityLine(media: Media): CapabilityLine {
  if (!media.enabled) {
    return { pill: { label: "Off", tone: "off" }, sentence: "Media is off for this computer. Turn it on in Home screen." };
  }
  const tail = messageTail(media.capability.message);
  switch (media.capability.level) {
    case "full":
      return { pill: { label: "Works here", tone: "ok" }, sentence: "Now playing works on this computer." };
    case "transport":
      return {
        pill: { label: "Buttons only", tone: "warn" },
        sentence: `Only the app's name and the buttons work here${tail ? `: ${tail}` : ""}.`,
      };
    case "unavailable":
      return { pill: { label: "Not available", tone: "off" }, sentence: `Not available on this computer${tail ? `: ${tail}` : ""}.` };
    default:
      return { pill: null, sentence: "Loading…" };
  }
}

/** True when the panel shows the now-playing row: media on and the source can do something. */
export const showsRow = (media: Media) =>
  media.enabled && (media.capability.level === "full" || media.capability.level === "transport");

/** The row's lines: title (or the app's name) and artist; null `title` means "Nothing is playing". */
export function rowText(media: Media): { title: string | null; artist: string | null } {
  const now = media.now;
  if (!now) return { title: null, artist: null };
  const title = now.title || now.app || "Now playing";
  return { title, artist: now.title && now.artist ? now.artist : null };
}

/** Whether the buttons can work at all: something plays and the keyboard form is not `absent`. */
export const transportOn = (media: Media) => media.now !== null && media.form !== "absent";

/** A button is disabled when its command is not in a present `now.can` (a missing `can` enables all three). */
export const commandOn = (media: Media, cmd: MediaCmd) =>
  transportOn(media) && (media.now!.can === undefined || media.now!.can.includes(cmd));

/** The cover is asked for only while the service reports processed artwork. */
export const coverHash = (media: Media): string | null =>
  media.enabled && media.capability.level === "full" ? (media.now?.artwork?.cover ?? null) : null;

export const COMMAND_LABEL: Record<MediaCmd, string> = { previous: "Previous", play_pause: "Play", next: "Next" };

/** The button's name: "Pause" while it plays, else "Play". */
export const labelOf = (cmd: MediaCmd, playing: boolean | null) =>
  cmd === "play_pause" ? (playing === true ? "Pause" : "Play") : COMMAND_LABEL[cmd];

const REASONS: Record<string, string> = {
  nothing_playing: "nothing is playing",
  not_supported: "the player does not allow it",
  refused: "the player refused",
  off: "media is off",
};

/** The toast "<Previous|Play|Pause|Next> failed: <reason>" (appearance.md "Media states"). */
export function commandFailure(label: string, e: unknown): string {
  const err = toServiceError(e);
  let why: string;
  if (err instanceof ServiceError && err.kind === "rpc" && err.code === -32602) {
    const reason = (err.data as { reason?: unknown } | undefined)?.reason;
    why = (typeof reason === "string" && REASONS[reason]) || err.message;
  } else if (err.code === -32002) why = "no reply";
  else if (err.code === -32003) why = "not available on this computer";
  else why = describeError(err);
  return `${label} failed: ${why}`;
}
