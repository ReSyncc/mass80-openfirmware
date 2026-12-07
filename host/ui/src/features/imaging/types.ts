// Wire types of the `imaging.*` IPC methods (docs/contracts/imaging/ipc.md; Rust: m80_ipc::api::imaging).

/** The theme's active scope (`m80_ipc::api::theme::Scope`). */
export type Scope = "global" | "this_computer";

export interface Wallpaper {
  /** A starter's id (`contour` …) or 16 hex digits. */
  id: string;
  /** At most 48 bytes of UTF-8. */
  name: string;
  starter: boolean;
  /** 64 hex digits of the device file. */
  sha256: string;
  /** True when the stored file has gone; absent = false. */
  missing?: boolean;
}

/** `imaging.get` and the `imaging` notification. */
export interface Wallpapers {
  /** The active scope. */
  scope: Scope;
  /** The slot `wallpapers`, `rotate_s` and `default` belong to (the active one unless `slot` was asked for). */
  slot: Scope;
  /** That slot's list in rotation order; the first shows when `rotate_s` is 0. */
  wallpapers: Wallpaper[];
  /** 0 (off) or 60 to 604800. */
  rotate_s: number;
  /** The slot was never written and the list is the theme's `default-wallpaper`. */
  default: boolean;
  /** The six built-in pictures, always. */
  starters: Wallpaper[];
}

/** A square in the picture's displayed pixels (EXIF orientation applied). */
export interface Crop {
  x: number;
  y: number;
  size: number;
}

export interface InspectResult {
  w: number;
  h: number;
  format: "png" | "jpeg";
  preview: { w: number; h: number; png_base64: string };
}

export interface ImageResult {
  w: number;
  h: number;
  png_base64: string;
}

/** `scope` makes that scope active first; `slot` edits that slot without switching. Never both. */
export interface Target {
  scope?: Scope;
  slot?: Scope;
}

export type AddParams = ({ path: string; crop?: Crop } | { starter: string }) & Target;
export type RemoveParams = { id: string } & Target;
export type SetParams = { wallpapers?: string[]; rotate_s?: number } & Target;
