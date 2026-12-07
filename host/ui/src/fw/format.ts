// Small formatters of the firmware screens (design/screens/desktop/firmware-update.md, foundations/wording.md).
import type { FwProgress } from "./types";

/** Text with parts drawn in Geist Mono (versions, builds, paths, commands). */
export type Rich = (string | { mono: string })[];

/** The keyboard's name as Device shows it: "MASS 80 · E5F6" (the last four hex digits, upper case). */
export const keyboardName = (deviceId: string): string => `MASS 80 · ${deviceId.slice(-4).toUpperCase()}`;

/** A build as the design shows it: the hex part cut to 8 digits ("1a2b3c4d5e6f7a8b-hw" is "1a2b3c4d-hw"). */
export function shortBuild(build: string | null | undefined): string {
  if (!build) return "";
  const m = /^([0-9a-f]{8})[0-9a-f]*(-.+)?$/i.exec(build);
  return m ? `${m[1]}${m[2] ?? ""}` : build;
}

/** "m80fw 0.3.0" (the project and the version), or just the version when the project is unknown. */
export const projectVersion = (project: string | null | undefined, version: string | null | undefined): string =>
  [project, version].filter(Boolean).join(" ");

const mb = (bytes: number) => (bytes / 1_000_000).toFixed(1);

/** "1.1 of 2.6 MB": a file size, so decimal megabytes with one decimal (progress-bar.md). */
export const amountText = (p: FwProgress): string => `${mb(p.done)} of ${mb(p.total)} MB`;

/** floor(done / total x 100), clamped to 0..100; null while the total is unknown (0). */
export function percentOf(p: FwProgress): number | null {
  if (!(p.total > 0)) return null;
  return Math.max(0, Math.min(100, Math.floor((p.done / p.total) * 100)));
}

// Versions ("m80fw 0.3.0", "0.3.0"), builds ("1a2b3c4d-hw"), paths and commands ("firmware/build.sh hw") are drawn in
// Geist Mono inside a body. Conservative: only what is certainly one of those.
const MONO =
  /m80fw \d+\.\d+\.\d+|\b\d+\.\d+\.\d+\b|\b[0-9a-f]{8,16}-hw\b|\b[\w.-]+(?:\/[\w.-]+)+(?: --\w+| hw)?|\bm80fw\.bin(?:\.json)?\b|\{[a-z_]+\}|\besptool\b/g;

/** `text` with its versions, builds, paths and commands marked as mono. Joining the parts gives `text` back. */
export function monoize(text: string): Rich {
  const out: Rich = [];
  let last = 0;
  for (const m of text.matchAll(MONO)) {
    const i = m.index ?? 0;
    if (i > last) out.push(text.slice(last, i));
    out.push({ mono: m[0] });
    last = i + m[0].length;
  }
  if (last < text.length) out.push(text.slice(last));
  return out.length ? out : [text];
}

/** The plain text of a rich text. */
export const plain = (r: Rich): string => r.map((p) => (typeof p === "string" ? p : p.mono)).join("");

/** The ASCII form of a sentence for the "Copy details" report: typographic characters become plain ones. */
export const ascii = (s: string): string =>
  s
    .replace(/[‘’]/g, "'")
    .replace(/[“”]/g, '"')
    .replace(/…/g, "...")
    .replace(/·/g, "-")
    .replace(/[–—]/g, "-");
