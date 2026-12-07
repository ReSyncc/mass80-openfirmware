// How Recent words each activity kind (design/screens/desktop/overview.md "Recent rows by activity kind"): from the
// entry's `data` where the app has its own wording, else its `title` and `detail`.
import { formatStorage } from "../../service/units";
import { noFullStop, whyPhrase } from "../power/policy";
import type { ActivityEntry } from "./types";

/** A hue of the icon tile, by name (`--m80-hue-<name>`). */
export type TileHue = "orange" | "blue" | "teal" | "yellow" | "green" | "neutral";

export interface RowWords {
  title: string;
  /** The second line. */
  sub: string;
  tile: { hue: TileHue; glyph: string; /** a state colour for a neutral tile's glyph (`problem`) */ tone?: "error" | "warn" | "ok" };
}

const obj = (d: ActivityEntry["data"]): Record<string, unknown> => d ?? {};
const text = (v: unknown): string | null => (typeof v === "string" && v ? v : null);
const num = (v: unknown): number | null => (typeof v === "number" && Number.isFinite(v) ? v : null);

const SECTION_WORDS: Record<string, string> = {
  theme: "theme",
  deck: "Quick Actions",
  stats: "stats",
  home: "Home screen",
  plugins: "plugins",
  power: "sleep",
  sleep: "sleep",
};

/** "Theme, Quick Actions and sleep": the synced sections in words, sentence case. */
export function sectionsText(sections: unknown): string | null {
  if (!Array.isArray(sections) || sections.length === 0) return null;
  const words = sections.filter((s): s is string => typeof s === "string").map((s) => SECTION_WORDS[s] ?? s);
  if (words.length === 0) return null;
  const joined = words.length === 1 ? words[0]! : `${words.slice(0, -1).join(", ")} and ${words[words.length - 1]}`;
  return joined[0]!.toUpperCase() + joined.slice(1);
}

const lastPart = (path: string) => path.split("/").filter(Boolean).pop() ?? path;
const folderOf = (path: string) => {
  const i = path.lastIndexOf("/");
  return i <= 0 ? "/" : path.slice(0, i);
};

/** Words and tile of one entry. `computer` is this computer's name (`profile.get`), null when unknown. No detail line
 *  ends with a full stop (overview.md): one the service sent is dropped. */
export function describeEntry(e: ActivityEntry, computer: string | null): RowWords {
  const w = wordsOf(e, computer);
  return { ...w, sub: noFullStop(w.sub) };
}

function wordsOf(e: ActivityEntry, computer: string | null): RowWords {
  const d = obj(e.data);
  const plain = (hue: TileHue, glyph: string): RowWords => ({ title: e.title, sub: e.detail, tile: { hue, glyph } });
  switch (e.kind) {
    case "deck_run": {
      const ms = num(d.ms);
      const result = e.detail;
      const sub =
        result === "ok" ? (ms !== null ? `Quick Actions · finished in ${Math.round(ms)} ms` : "Quick Actions · finished") :
        result === "failed" ? "Quick Actions · failed" :
        result === "refused" ? "Quick Actions · refused" : `Quick Actions · ${result}`;
      return { title: `${e.title} ran`, sub, tile: { hue: "orange", glyph: "grid" } };
    }
    case "profile_sync": {
      if (d.code !== undefined) return plain("blue", "refresh"); // a failed sync keeps the service's words
      const sections = sectionsText(d.sections);
      return {
        title: computer ? `Synced with ${computer}` : e.title,
        sub: sections ?? e.detail,
        tile: { hue: "blue", glyph: "refresh" },
      };
    }
    case "transfer": {
      const remote = text(d.remote);
      const bytes = num(d.bytes);
      if (d.state !== "done" || !remote || bytes === null) return plain("teal", "dir");
      const name = lastPart(remote);
      const folder = folderOf(remote);
      return d.dir === "pull"
        ? { title: `${name} downloaded`, sub: `${formatStorage(bytes)} from ${folder}`, tile: { hue: "teal", glyph: "dir" } }
        : { title: `${name} received`, sub: `${formatStorage(bytes)} into ${folder}`, tile: { hue: "teal", glyph: "dir" } };
    }
    case "display": {
      const why = text(d.why);
      return { title: e.title, sub: why ? whyPhrase(why) : e.detail, tile: { hue: "yellow", glyph: "sun" } };
    }
    case "link":
      return plain("green", "kbd");
    case "keyboard_setting":
      return plain("neutral", "kbd");
    case "problem": {
      const cleared = d.event === "cleared";
      const tone = cleared ? "ok" : d.severity === "error" ? "error" : "warn";
      return {
        title: e.title,
        sub: cleared ? "Resolved" : e.detail,
        tile: { hue: "neutral", glyph: cleared ? "check" : d.severity === "error" ? "alert" : "warn", tone },
      };
    }
    default:
      return plain("neutral", "about");
  }
}
