import { ServiceError } from "../../service/errors";
import type { MockOptions, MockServiceClient } from "../../service/mockClient";
import type { ThemeClient } from "./client";
import { profileNameOf } from "./client";
import ember from "../../../../../docs/contracts/theme/fixtures/resolved_ember.json";
import graphite from "../../../../../docs/contracts/theme/fixtures/resolved_graphite.json";
import midnight from "../../../../../docs/contracts/theme/fixtures/resolved_midnight.json";
import paper from "../../../../../docs/contracts/theme/fixtures/resolved_paper.json";
import slate from "../../../../../docs/contracts/theme/fixtures/resolved_slate.json";
import type { Active, ResolvedTheme, Scope, ThemeInfo, ThemeSource, ThemeValidateResult } from "./types";

/** The mock service's theme state; mirrors the slots and scope of `ipc.md` "Scope". */
export interface MockThemeState {
  themes: ThemeInfo[];
  /** The id each slot holds. */
  slots: { global: string; this_computer: string };
  scope: Scope;
}

declare module "../../service/mockClient" {
  interface MockOptions {
    /** Themes `theme.list` answers (default: the five built-ins). */
    themeList?: ThemeInfo[];
    /** The theme in effect (default: graphite, global). Its slot is set; the other slot copies it. */
    themeActive?: Active;
    /** The id of the global slot when it differs from the theme in effect (default: the same). */
    themeGlobalId?: string;
    /** A service before gaps1 row 7: `theme.get` reports no `slots` and refuses `slot` (default: reports them). */
    themeNoSlots?: boolean;
    /**
     * This computer's scope is in effect but its slot was never set (a config written by hand or by an older service):
     * it reads as a copy of the shared slot, and `slots.this_computer` is null until something writes it.
     */
    themeOwnNeverSet?: boolean;
    /** What `profile.get` answers, for `themeProfileName()` (default `{}`: the scaffold's answer). */
    themeProfile?: unknown;
  }
  interface MockServiceClient {
    themeState: MockThemeState;
    /** What `themeValidate` answers (default: valid, no theme). */
    themeValidateResult: ThemeValidateResult;
    themeProfile: unknown;
    /** Whether this mock answers like a service with gaps1 row 7 (`slots`, `slot`). */
    themeSlots: boolean;
  }
}

const BUILTINS = [graphite, slate, midnight, ember, paper] as unknown as ResolvedTheme[];

export const builtinInfo = (t: ResolvedTheme): ThemeInfo => ({
  id: t.id,
  name: t.name,
  scheme: t.scheme,
  builtin: true,
  on_keyboard: true,
  theme: t,
  errors: [],
});

const clone = <T,>(v: T): T => structuredClone(v);

/** Mock implementation (tests, browser demo). Every method starts with `m.enter(...)`. */
export function themeMock(m: MockServiceClient, opts: MockOptions): ThemeClient {
  const themes = clone(opts.themeList ?? BUILTINS.map(builtinInfo));
  const active = opts.themeActive ?? { id: graphite.id, scope: "global" as Scope, theme: graphite as unknown as ResolvedTheme };
  m.themeState = {
    themes,
    slots: { global: opts.themeGlobalId ?? active.id, this_computer: active.id },
    scope: active.scope,
  };
  m.themeValidateResult = { valid: true, errors: [], theme: null };
  m.themeProfile = opts.themeProfile ?? {};
  m.themeSlots = !opts.themeNoSlots;
  /** The slots as stored: this computer's is null while it was never set. */
  let ownSet = !opts.themeOwnNeverSet && (opts.themeActive?.scope === "this_computer" || (opts.themeGlobalId !== undefined && opts.themeGlobalId !== active.id));

  const find = (id: string) => m.themeState.themes.find((t) => t.id === id);
  const effective = (): Active => {
    const s = m.themeState;
    // This computer's slot while never set is a copy of the shared one.
    const id = s.scope === "this_computer" && !ownSet ? s.slots.global : s.slots[s.scope];
    const info = find(id) ?? find("graphite") ?? builtinInfo(graphite as unknown as ResolvedTheme);
    const theme = info.theme ?? (graphite as unknown as ResolvedTheme);
    return { id: theme.id, scope: s.scope, theme: clone(theme) };
  };
  const badId = (id: string, reason?: string) =>
    ServiceError.rpc(-32602, `unknown theme "${id}"`, reason ? { key: "id", reason } : { key: "id" });
  const slotsOf = () => ({
    global: m.themeState.slots.global,
    this_computer: ownSet ? m.themeState.slots.this_computer : null,
  });
  const badSlot = (msg: string) => ServiceError.rpc(-32602, msg, { key: "slot" });
  const notifyThemes = () => m.notify("theme", { themes: clone(m.themeState.themes) });

  return {
    async themeList() {
      await m.enter("themeList", []);
      return { themes: clone(m.themeState.themes) };
    },
    async themeGet(id) {
      await m.enter("themeGet", id === undefined ? [] : [id]);
      const info = id === undefined ? find(effective().id) : find(id);
      if (!info) throw badId(id ?? "");
      return {
        id: info.id,
        builtin: info.builtin,
        source: {} as ThemeSource,
        theme: clone(info.theme),
        errors: clone(info.errors),
        active: effective(),
        ...(m.themeSlots ? { slots: slotsOf() } : {}),
      };
    },
    async themeGetSlot(slot) {
      await m.enter("themeGetSlot", [slot]);
      if (!m.themeSlots || (slot !== "global" && slot !== "this_computer")) throw badSlot("bad slot");
      const s = m.themeState;
      // A this-computer slot never written is a copy of the shared one.
      const id = slot === "global" || ownSet ? s.slots[slot] : s.slots.global;
      const info = find(id) ?? find("graphite") ?? builtinInfo(graphite as unknown as ResolvedTheme);
      return {
        id: info.id,
        builtin: info.builtin,
        source: {} as ThemeSource,
        theme: clone(info.theme),
        errors: clone(info.errors),
        active: effective(),
        slots: slotsOf(),
      };
    },
    async themeSet(params) {
      await m.enter("themeSet", [params]);
      const s = m.themeState;
      if (params.slot !== undefined) {
        if (!m.themeSlots || (params.slot !== "global" && params.slot !== "this_computer")) throw badSlot("bad slot");
        if (params.scope !== undefined) throw badSlot("give either scope or slot, not both");
        // As the service answers it (host/docs/ipc/theme.md "Errors"): the missing id is the faulty param.
        if (params.id === undefined) throw ServiceError.rpc(-32602, 'theme.set with a "slot" needs an "id"', { key: "id" });
      }
      if (params.id === undefined && params.scope === undefined) {
        throw ServiceError.rpc(-32602, "theme.set needs id or scope", { key: "id" });
      }
      if (params.scope !== undefined && params.scope !== "global" && params.scope !== "this_computer") {
        throw ServiceError.rpc(-32602, "bad scope", { key: "scope" });
      }
      if (params.id !== undefined) {
        const info = find(params.id);
        if (!info) throw badId(params.id);
        if (!info.theme) {
          throw ServiceError.rpc(-32602, `theme "${info.id}" needs fixing`, { key: "id", errors: clone(info.errors) });
        }
      }
      const before = effective();
      if (params.slot !== undefined) {
        // That slot's theme, without switching the scope. An edit of the shared slot while this computer's scope is in
        // effect and its slot was never set first stores this computer's slot as the copy it reads as, in the same
        // write, so the theme in effect stays; `slots.this_computer` is then that id instead of null.
        if (params.slot === "global" && s.scope === "this_computer" && !ownSet) {
          s.slots.this_computer = s.slots.global;
          ownSet = true;
        }
        s.slots[params.slot] = params.id!;
        if (params.slot === "this_computer") ownSet = true;
      } else if (params.scope !== undefined) {
        s.scope = params.scope;
        if (params.scope === "this_computer") ownSet = true;
        if (params.id !== undefined) s.slots[params.scope] = params.id;
      } else if (params.id !== undefined) {
        s.slots[s.scope] = params.id;
        if (s.scope === "this_computer") ownSet = true;
      }
      const after = effective();
      if (after.id !== before.id || after.scope !== before.scope) m.notify("theme", { active: clone(after) });
      return { active: after };
    },
    async themeImport(path, replace) {
      await m.enter("themeImport", replace ? [path, true] : [path]);
      // The mock cannot read the file: it stores a copy of the theme in effect under the file's base name.
      const base = path.split(/[\\/]/).pop() ?? path;
      const id = base.replace(/\.json$/i, "").toLowerCase();
      const existing = find(id);
      if (existing && (existing.builtin || !replace)) {
        throw ServiceError.rpc(-32602, `theme "${id}" already exists`, { key: "id" });
      }
      const src = effective().theme;
      const info: ThemeInfo = {
        id,
        name: id,
        scheme: src.scheme,
        builtin: false,
        on_keyboard: m.themeState.themes.filter((t) => !t.builtin).length < 8,
        theme: { ...clone(src), id, name: id },
        errors: [],
      };
      const list = m.themeState.themes;
      if (existing) list[list.indexOf(existing)] = info;
      else list.push(info);
      notifyThemes();
      return { id };
    },
    async themeSave(source, replace) {
      await m.enter("themeSave", replace ? [source, true] : [source]);
      const raw = source as { id?: unknown; name?: unknown; scheme?: unknown } | null;
      if (!raw || typeof raw !== "object" || JSON.stringify(source).length > 64 * 1024) {
        throw ServiceError.rpc(-32602, "source must be an object of at most 64 KiB", { key: "source" });
      }
      if (!m.themeValidateResult.valid) {
        throw ServiceError.rpc(-32602, "the theme does not pass validation", { key: "source", errors: clone(m.themeValidateResult.errors) });
      }
      const id = typeof raw.id === "string" ? raw.id : "";
      const existing = find(id);
      if (existing?.builtin) throw ServiceError.rpc(-32602, `"${id}" is a built-in theme`, { key: "id" });
      if (existing && !replace) {
        throw ServiceError.rpc(-32602, `a user theme "${id}" exists; save with "replace": true to overwrite it`, { key: "id" });
      }
      // The mock cannot resolve a source: it stores a copy of the theme in effect under the source's id and name.
      const base = effective().theme;
      const name = typeof raw.name === "string" ? raw.name : id;
      const info: ThemeInfo = {
        id,
        name,
        scheme: raw.scheme === "light" || raw.scheme === "dark" ? raw.scheme : base.scheme,
        builtin: false,
        on_keyboard: m.themeState.themes.filter((t) => !t.builtin).length < 8,
        theme: { ...clone(base), id, name },
        errors: [],
      };
      const list = m.themeState.themes;
      if (existing) list[list.indexOf(existing)] = info;
      else list.push(info);
      notifyThemes();
      return { id };
    },
    async themeExport(id, path) {
      await m.enter("themeExport", [id, path]);
      if (!find(id)) throw badId(id);
      return {};
    },
    async themeDelete(id) {
      await m.enter("themeDelete", [id]);
      const info = find(id);
      if (!info) throw ServiceError.rpc(-32602, `unknown theme "${id}"`, { key: "id", reason: "unknown" });
      if (info.builtin) {
        throw ServiceError.rpc(-32602, `theme "${id}" is built in and cannot be deleted`, { key: "id", reason: "builtin" });
      }
      const before = effective();
      const s = m.themeState;
      s.themes = s.themes.filter((t) => t.id !== id);
      if (s.slots.global === id) s.slots.global = "graphite";
      if (s.slots.this_computer === id) s.slots.this_computer = "graphite";
      const after = effective();
      if (after.id !== before.id) m.notify("theme", { active: clone(after) });
      notifyThemes();
      return {};
    },
    async themeValidate(source) {
      await m.enter("themeValidate", [source]);
      return clone(m.themeValidateResult);
    },
    async themeProfileName() {
      await m.enter("themeProfileName", []);
      return profileNameOf(m.themeProfile);
    },
  };
}
