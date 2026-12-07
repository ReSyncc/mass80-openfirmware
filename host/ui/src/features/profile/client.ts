import { open, save } from "@tauri-apps/plugin-dialog";
import type { Transport } from "../../service/transport";
import type { Profile, Scope } from "./types";

/** File extension of an exported profile archive. */
export const PROFILE_EXT = "m80profile";

/** Methods this feature adds to `ServiceClient`. Naming: wire namespace + verb (`profile.get`). */
export interface ProfileClient {
  profileGet(): Promise<Profile>;
  /** -32602 with `data.key: "name"` for an empty, too long or control-character name. */
  profileRename(name: string): Promise<{ name: string }>;
  profileExport(path: string): Promise<{ path: string; bytes: number }>;
  /** Always sends `replace: true`, the only mode in v1. */
  profileImport(path: string): Promise<{ parts: string[] }>;
  profileForgetOnDevice(hostId: string): Promise<Record<string, never>>;
  /** `theme.get` → `active.scope`. */
  profileThemeScope(): Promise<Scope>;
  /** `theme.set {"scope"}`. */
  profileSetThemeScope(scope: Scope): Promise<void>;
  /** Native save dialog for the archive; null when cancelled. */
  profilePickSavePath(defaultName: string): Promise<string | null>;
  /** Native file chooser for an archive; null when cancelled. */
  profilePickImportFile(): Promise<string | null>;
}

declare module "../../service/client" {
  interface ServiceClient extends ProfileClient {}
}

/** Real implementation, through the generic `rpc` passthrough (no src-tauri change needed). */
export const profileClient = (t: Transport): ProfileClient => ({
  profileGet: () => t.rpc<Profile>("profile.get"),
  profileRename: (name) => t.rpc("profile.rename", { name }),
  profileExport: (path) => t.rpc("profile.export", { path }),
  profileImport: (path) => t.rpc("profile.import", { path, replace: true }),
  profileForgetOnDevice: (hostId) => t.rpc("profile.forget_on_device", { host_id: hostId }),
  profileThemeScope: async () => (await t.rpc<{ active: { scope: Scope } }>("theme.get")).active.scope,
  profileSetThemeScope: async (scope) => {
    await t.rpc("theme.set", { scope });
  },
  async profilePickSavePath(defaultName) {
    const r = await save({ defaultPath: defaultName, filters: [{ name: "MASS80 profile", extensions: [PROFILE_EXT] }] });
    return typeof r === "string" ? r : null;
  },
  async profilePickImportFile() {
    const r = await open({ directory: false, multiple: false, filters: [{ name: "MASS80 profile", extensions: [PROFILE_EXT] }] });
    return typeof r === "string" ? r : null;
  },
});
