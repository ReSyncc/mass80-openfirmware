import { open } from "@tauri-apps/plugin-dialog";
import type { Transport } from "../../service/transport";
import type { AddParams, ImageResult, InspectResult, RemoveParams, Scope, SetParams, Wallpapers } from "./types";

/** Methods this feature adds to `ServiceClient`. Naming: wire namespace + verb (`imaging.get`). */
export interface ImagingClient {
  /** The active slot, or `slot`'s without switching the scope (send `slot` only to a service that reported it). */
  imagingGet(slot?: Scope): Promise<Wallpapers>;
  /** Reads a picture for the crop dialog without storing anything (-32602 `data.reason`: path, too_large, unsupported, corrupt). */
  imagingInspect(path: string): Promise<InspectResult>;
  /** Processes and appends a picture (with its crop) or a starter; resolves with the added id and the slot's state. */
  imagingAdd(params: AddParams): Promise<{ id: string; state: Wallpapers }>;
  imagingRemove(params: RemoveParams): Promise<Wallpapers>;
  imagingSet(params: SetParams): Promise<Wallpapers>;
  /** A wallpaper's device image as a PNG, `size` x `size` (16 to 480, default 128). */
  imagingImage(id: string, size?: number): Promise<ImageResult>;
  /** Native "choose a picture" dialog (PNG, JPEG). Null when cancelled. */
  imagingPickPicture(): Promise<string | null>;
}

declare module "../../service/client" {
  interface ServiceClient extends ImagingClient {}
}

/** Real implementation, through the generic `rpc` passthrough (no src-tauri change needed). */
export const imagingClient = (t: Transport): ImagingClient => ({
  imagingGet: (slot) => (slot === undefined ? t.rpc<Wallpapers>("imaging.get") : t.rpc<Wallpapers>("imaging.get", { slot })),
  imagingInspect: (path) => t.rpc<InspectResult>("imaging.inspect", { path }),
  imagingAdd: (params) => t.rpc("imaging.add", { ...params }),
  imagingRemove: (params) => t.rpc<Wallpapers>("imaging.remove", { ...params }),
  imagingSet: (params) => t.rpc<Wallpapers>("imaging.set", { ...params }),
  imagingImage: (id, size) => t.rpc<ImageResult>("imaging.image", size === undefined ? { id } : { id, size }),
  async imagingPickPicture() {
    const r = await open({ directory: false, multiple: false, filters: [{ name: "PNG or JPEG", extensions: ["png", "jpg", "jpeg"] }] });
    return typeof r === "string" ? r : null;
  },
});
