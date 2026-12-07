import type { Transport } from "../../service/transport";
import type {
  Scope,
  ThemeGetResult,
  ThemeList,
  ThemeSetParams,
  ThemeSource,
  ThemeValidateResult,
  Active,
} from "./types";

/** Methods this feature adds to `ServiceClient`. Naming: wire namespace + verb (`theme.get`). */
export interface ThemeClient {
  themeList(): Promise<ThemeList>;
  /** The requested theme (default: the active one) and always the theme in effect. */
  themeGet(id?: string): Promise<ThemeGetResult>;
  /** The theme `slot` puts in effect, without changing the scope (gaps1 row 7); send only to a service that reported `slots`. */
  themeGetSlot(slot: Scope): Promise<ThemeGetResult>;
  /** Validated and persisted by the service; -32602 with `data.key` for a bad id or scope. */
  themeSet(params: ThemeSetParams): Promise<{ active: Active }>;
  /** Stores a theme from a JSON file; -32602 with `data.errors` lists what is wrong with it. */
  themeImport(path: string, replace?: boolean): Promise<{ id: string }>;
  /**
   * Stores an edited theme from its source, inline: exactly `theme.import` of the same JSON (gaps1 row 40). Not
   * activated. -32602 `data.key` `source` (absent, over 64 KiB, or `data.errors`), `id` (built in, or a user theme
   * that exists and `replace` is not set); -32004 when the theme store cannot be written.
   */
  themeSave(source: ThemeSource, replace?: boolean): Promise<{ id: string }>;
  themeExport(id: string, path: string): Promise<Record<string, never>>;
  themeDelete(id: string): Promise<Record<string, never>>;
  themeValidate(source: ThemeSource): Promise<ThemeValidateResult>;
  /** This computer's name from `profile.get` (`name`); null when there is none yet (the answer is `{}`). */
  themeProfileName(): Promise<string | null>;
}

declare module "../../service/client" {
  interface ServiceClient extends ThemeClient {}
}

export type { Scope };

/** The computer name out of a `profile.get` answer; anything but a non-blank string is no name. */
export function profileNameOf(profile: unknown): string | null {
  const name = (profile as { name?: unknown } | null | undefined)?.name;
  return typeof name === "string" && name.trim() !== "" ? name.trim() : null;
}

/** Real implementation, through the generic `rpc` passthrough (no src-tauri change needed). */
export const themeClient = (t: Transport): ThemeClient => ({
  themeList: () => t.rpc<ThemeList>("theme.list"),
  themeGet: (id) => (id === undefined ? t.rpc<ThemeGetResult>("theme.get") : t.rpc<ThemeGetResult>("theme.get", { id })),
  themeGetSlot: (slot) => t.rpc<ThemeGetResult>("theme.get", { slot }),
  themeSet: (params) => t.rpc("theme.set", { ...params }),
  themeImport: (path, replace) => t.rpc("theme.import", replace ? { path, replace: true } : { path }),
  themeSave: (source, replace) => t.rpc("theme.save", replace ? { source, replace: true } : { source }),
  themeExport: (id, path) => t.rpc("theme.export", { id, path }),
  themeDelete: (id) => t.rpc("theme.delete", { id }),
  themeValidate: (source) => t.rpc<ThemeValidateResult>("theme.validate", { source }),
  themeProfileName: async () => {
    try {
      return profileNameOf(await t.rpc<unknown>("profile.get"));
    } catch {
      return null;
    }
  },
});
