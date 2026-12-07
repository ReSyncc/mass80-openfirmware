import { ServiceError } from "../../service/errors";
import type { Crop, InspectResult, Scope, Target, Wallpapers } from "./types";

// ---- rotation ----

export const ROTATE_OPTIONS: { value: number; label: string }[] = [
  { value: 0, label: "Off" },
  { value: 600, label: "Every 10 minutes" },
  { value: 3600, label: "Every hour" },
  { value: 86400, label: "Every day" },
];

/** The select's words; a value set elsewhere (m80ctl allows 60 to 604800 s) reads in its own unit. */
export function rotateLabel(seconds: number): string {
  const known = ROTATE_OPTIONS.find((o) => o.value === seconds);
  if (known) return known.label;
  const unit = (n: number, one: string) => `Every ${n === 1 ? one : `${n} ${one}s`}`;
  if (seconds % 86400 === 0) return unit(seconds / 86400, "day");
  if (seconds % 3600 === 0) return unit(seconds / 3600, "hour");
  if (seconds % 60 === 0) return unit(seconds / 60, "minute");
  return `Every ${seconds} s`;
}

// ---- errors ----

const baseName = (path: string) => path.split(/[\\/]/).pop() || path;
export { baseName };

const REASONS: Record<string, string> = {
  unsupported: "it is not a PNG or JPEG picture",
  too_large: "it is too large",
  corrupt: "the file is damaged",
  full: "a wallpaper list holds at most 64 pictures",
};

/** The toast for a refused add or inspect (design/screens/desktop/appearance.md "Add picture outcomes"). */
export function addFailure(e: unknown, file: string): string {
  if (e instanceof ServiceError && e.kind === "rpc") {
    if (e.code === -32004) return `Could not read “${file}”`;
    const reason = (e.data as { reason?: unknown } | undefined)?.reason;
    if (e.code === -32602 && typeof reason === "string" && REASONS[reason]) return `Could not add “${file}”: ${REASONS[reason]}`;
    if (e.code === -32602) return `Could not add “${file}”: ${e.message}`;
  }
  return `Could not add “${file}”: ${e instanceof Error ? e.message : String(e)}`;
}

// ---- the page's scope view (design/patterns/scope.md) ----

export interface ScopeView {
  /** The view differs from the scope in effect: "All computers" while this computer uses its own. */
  differs: boolean;
  /** "<Computer> only" while this computer uses the shared value. */
  sameAsShared: boolean;
  /** "<Computer> only" while this computer uses its own value. */
  overrides: boolean;
}

export const scopeView = (view: Scope, activeScope: Scope): ScopeView => ({
  differs: view === "global" && activeScope === "this_computer",
  sameAsShared: view === "this_computer" && activeScope === "global",
  overrides: view === "this_computer" && activeScope === "this_computer",
});

/**
 * Which slot an edit goes to: the first edit in the "<Computer> only" view while the computer uses the shared
 * value sends `scope`; the "All computers" view while it uses its own sends `slot: "global"` (only to a service that
 * reported `slot`); otherwise neither.
 */
export function editTarget(view: Scope, activeScope: Scope, reportsSlot: boolean): Target {
  if (view === "this_computer" && activeScope === "global") return { scope: "this_computer" };
  if (view === "global" && activeScope === "this_computer" && reportsSlot) return { slot: "global" };
  return {};
}

/** A `Wallpapers` as the service reports it, whether or not it carries `slot` (an older service does not). */
export const reportsSlot = (w: Wallpapers) => w.slot !== undefined;

// ---- the crop (the dialog's 270 x 270 frame over the inspect preview) ----

export const FRAME = 270;
export const HOME_PREVIEW = 106;
export const MAX_ZOOM = 8;

/** The square in preview pixels: its top left and side. */
export interface CropView {
  cx: number;
  cy: number;
  s: number;
}

type Size = { w: number; h: number };

export const initialCrop = ({ w, h }: Size): CropView => {
  const s = Math.min(w, h);
  return { cx: (w - s) / 2, cy: (h - s) / 2, s };
};

/** Never outside the picture, never smaller than 1/8 of its short side. */
export function clampCrop(c: CropView, { w, h }: Size): CropView {
  const max = Math.min(w, h);
  const s = Math.min(max, Math.max(max / MAX_ZOOM, c.s));
  return { s, cx: Math.min(w - s, Math.max(0, c.cx)), cy: Math.min(h - s, Math.max(0, c.cy)) };
}

/** Moves the picture under the fixed frame by (dx, dy) screen pixels. */
export function panCrop(c: CropView, dx: number, dy: number, size: Size): CropView {
  const k = FRAME / c.s;
  return clampCrop({ ...c, cx: c.cx - dx / k, cy: c.cy - dy / k }, size);
}

/** Zooms by `factor` (> 1 = closer) keeping the point at (fx, fy), fractions of the frame, where it is. */
export function zoomCrop(c: CropView, factor: number, fx: number, fy: number, size: Size): CropView {
  const s = Math.min(Math.min(size.w, size.h), Math.max(Math.min(size.w, size.h) / MAX_ZOOM, c.s / factor));
  return clampCrop({ s, cx: c.cx + fx * c.s - fx * s, cy: c.cy + fy * c.s - fy * s }, size);
}

/** The crop in source pixels: preview coordinates scaled by `w / preview.w`, inside the picture. */
export function toSourceCrop(c: CropView, info: Pick<InspectResult, "w" | "h" | "preview">): Crop {
  const k = info.w / info.preview.w;
  const size = Math.max(1, Math.min(Math.round(c.s * k), info.w, info.h));
  const x = Math.min(info.w - size, Math.max(0, Math.round(c.cx * k)));
  const y = Math.min(info.h - size, Math.max(0, Math.round(c.cy * k)));
  return { x, y, size };
}
