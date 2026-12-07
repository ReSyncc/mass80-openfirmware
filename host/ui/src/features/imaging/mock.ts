import { ServiceError } from "../../service/errors";
import type { MockOptions, MockServiceClient } from "../../service/mockClient";
import type { ImagingClient } from "./client";
import { baseName } from "./logic";
import getFx from "../../../../../docs/contracts/imaging/fixtures/ipc_imaging_get.json";
import imageFx from "../../../../../docs/contracts/imaging/fixtures/ipc_imaging_image.json";
import inspectFx from "../../../../../docs/contracts/imaging/fixtures/ipc_imaging_inspect.json";
import type { ImageResult, InspectResult, Scope, Wallpaper, Wallpapers } from "./types";

/** One slot as the service stores it: its list and interval. */
interface Slot {
  ids: string[];
  rotate_s: number;
}

/** The mock service's wallpaper state; mirrors the slots and scope of `ipc.md` "Scope". */
export interface MockImagingState {
  scope: Scope;
  /** `null`: never written (this computer's reads as a copy of the shared one; the shared one as the theme's default). */
  global: Slot | null;
  this_computer: Slot | null;
  /** The theme's `default-wallpaper`, what a never-written shared slot lists. */
  defaultIds: string[];
  starters: Wallpaper[];
  /** Everything a list can name: starters and pictures added so far. */
  library: Map<string, Wallpaper>;
}

declare module "../../service/mockClient" {
  interface MockOptions {
    /** What `imaging.get` answers (default: the contract's `ipc_imaging_get.json`); its `slot` says whose view it is. */
    imagingState?: Wallpapers;
    /** The other slot's view, when this computer uses its own wallpapers (default: never written). */
    imagingOther?: Wallpapers;
    /** A service before the `slot` param: `imaging.get` reports no `slot` and refuses it (default: reports it). */
    imagingNoSlot?: boolean;
    /** What the picture chooser returns (default: `/Users/me/Pictures/field.jpg`; null = cancelled). */
    imagingPicked?: string | null;
    /** What `imaging.inspect` answers (default: the contract's 4032 x 3024 JPEG). */
    imagingInspect?: InspectResult;
    /** PNG base64 `imaging.image` answers per wallpaper id (default: the contract's flat-colour PNG for every id). */
    imagingImages?: Record<string, string>;
  }
  interface MockServiceClient {
    imagingSim: MockImagingState;
    imagingPicked: string | null;
    imagingInspectResult: InspectResult;
    imagingImages: Record<string, string>;
    imagingSlotParam: boolean;
  }
}

const clone = <T,>(v: T): T => structuredClone(v);
const isScope = (v: unknown): v is Scope => v === "global" || v === "this_computer";
const bad = (key: string, message: string, reason?: string) =>
  ServiceError.rpc(-32602, message, reason ? { key, reason } : { key });

/** A stable 16-hex id and a 64-hex "hash" out of a name (the mock cannot hash a file it cannot read). */
function fakeHash(text: string): string {
  let h = 0x811c9dc5;
  let out = "";
  for (let round = 0; round < 8; round++) {
    for (const ch of `${round}:${text}`) h = Math.imul(h ^ ch.charCodeAt(0), 0x01000193) >>> 0;
    out += h.toString(16).padStart(8, "0");
  }
  return out;
}

/** Mock implementation (tests, browser demo). Every method starts with `m.enter(...)`. */
export function imagingMock(m: MockServiceClient, opts: MockOptions): ImagingClient {
  const first = clone((opts.imagingState ?? getFx.result) as unknown as Wallpapers);
  const other = opts.imagingOther ? clone(opts.imagingOther) : undefined;
  const library = new Map<string, Wallpaper>();
  for (const w of [...first.starters, ...first.wallpapers, ...(other?.wallpapers ?? [])]) library.set(w.id, w);
  const slotOf = (v: Wallpapers): Slot => ({ ids: v.wallpapers.map((w) => w.id), rotate_s: v.rotate_s });
  const sim: MockImagingState = {
    scope: first.scope,
    global: null,
    this_computer: null,
    defaultIds: [],
    starters: first.starters,
    library,
  };
  for (const v of other ? [first, other] : [first]) {
    if (v.default) sim.defaultIds = v.wallpapers.map((w) => w.id);
    else sim[v.slot ?? first.scope] = slotOf(v);
  }
  m.imagingSim = sim;
  m.imagingPicked = opts.imagingPicked === undefined ? "/Users/me/Pictures/field.jpg" : opts.imagingPicked;
  m.imagingInspectResult = opts.imagingInspect ?? (inspectFx.result as unknown as InspectResult);
  m.imagingImages = opts.imagingImages ?? {};
  m.imagingSlotParam = !opts.imagingNoSlot;

  const slotView = (s: Scope): { slot: Slot; written: boolean } => {
    const own = sim[s];
    if (own) return { slot: own, written: true };
    if (s === "this_computer") return { slot: slotView("global").slot, written: false };
    return { slot: { ids: sim.defaultIds, rotate_s: 0 }, written: false };
  };
  const wallpaper = (id: string): Wallpaper => ({ ...(sim.library.get(id) as Wallpaper) });
  /** `Wallpapers` for slot `s` (the active one by default). */
  const view = (s: Scope = sim.scope): Wallpapers => {
    const { slot } = slotView(s);
    const dflt = slotView(s).written ? false : s === "global" ? true : slotView("global").written === false;
    return {
      scope: sim.scope,
      ...(m.imagingSlotParam ? { slot: s } : {}),
      wallpapers: slot.ids.map(wallpaper),
      rotate_s: slot.rotate_s,
      default: dflt && sim.defaultIds.length > 0,
      starters: clone(sim.starters),
    } as Wallpapers;
  };

  /** The edit's target slot and the scope switch (`ipc.md` "scope" and "slot"). */
  const target = (p: { scope?: unknown; slot?: unknown }): { slot: Scope; scope?: Scope } => {
    if (p.slot !== undefined) {
      if (!m.imagingSlotParam || !isScope(p.slot)) throw bad("slot", "bad slot");
      if (p.scope !== undefined) throw bad("slot", "slot and scope cannot be given together");
      return { slot: p.slot };
    }
    if (p.scope !== undefined) {
      if (!isScope(p.scope)) throw bad("scope", "bad scope");
      return { slot: p.scope, scope: p.scope };
    }
    return { slot: sim.scope };
  };

  /**
   * Applies `edit` to the target slot, as the service does: the scope switch first (through the theme feature), this
   * computer's slot stored as the copy it reads as before the shared one is edited under it, one `imaging`
   * notification when the active slot or scope changed.
   */
  const commit = async (t: { slot: Scope; scope?: Scope }, edit: ((s: Slot) => void) | null): Promise<Wallpapers> => {
    const before = JSON.stringify(view());
    if (t.scope !== undefined && t.scope !== sim.scope) {
      // The theme's own switch; its refusal leaves the wallpapers untouched.
      if (m.themeSet) await m.themeSet({ scope: t.scope });
      sim.scope = t.scope;
    }
    if (edit) {
      if (t.slot === "global" && sim.scope === "this_computer" && !sim.this_computer) {
        sim.this_computer = clone(slotView("this_computer").slot);
      }
      edit((sim[t.slot] ??= clone(slotView(t.slot).slot)));
    }
    const after = view();
    if (t.slot === sim.scope && JSON.stringify(after) !== before) m.notify("imaging", after);
    else if (t.scope !== undefined && JSON.stringify(after) !== before) m.notify("imaging", after);
    return view(t.slot);
  };

  return {
    async imagingGet(slot) {
      await m.enter("imagingGet", slot === undefined ? [] : [slot]);
      if (slot !== undefined && (!m.imagingSlotParam || !isScope(slot))) throw bad("slot", "bad slot");
      return view(slot);
    },
    async imagingInspect(path) {
      await m.enter("imagingInspect", [path]);
      if (!/\.(png|jpe?g)$/i.test(path)) throw bad("path", "not a PNG or JPEG file", "unsupported");
      return clone(m.imagingInspectResult);
    },
    async imagingAdd(params) {
      await m.enter("imagingAdd", [params]);
      const p = params as { path?: string; crop?: { x: number; y: number; size: number }; starter?: string };
      if ((p.path === undefined) === (p.starter === undefined)) throw bad(p.path === undefined ? "path" : "starter", "give path or starter");
      const t = target(params);
      let id: string;
      if (p.starter !== undefined) {
        if (!sim.starters.some((s) => s.id === p.starter)) throw bad("starter", `unknown starter "${p.starter}"`);
        id = p.starter;
      } else {
        if (!/\.(png|jpe?g)$/i.test(p.path!)) throw bad("path", "not a PNG or JPEG file", "unsupported");
        const info = m.imagingInspectResult;
        const c = p.crop;
        if (c && (c.size === 0 || c.x < 0 || c.y < 0 || c.x + c.size > info.w || c.y + c.size > info.h)) {
          throw bad("crop", `the crop square leaves the picture (${info.w} x ${info.h})`, "outside");
        }
        const hash = fakeHash(`${p.path}:${JSON.stringify(c ?? null)}`);
        id = hash.slice(0, 16);
        const file = baseName(p.path!).replace(/\.[^.]*$/, "");
        sim.library.set(id, { id, name: file.charAt(0).toUpperCase() + file.slice(1), starter: false, sha256: hash });
      }
      const state = await commit(t, (s) => {
        if (s.ids.includes(id)) return;
        if (s.ids.length >= 64) throw bad("wallpapers", "a wallpaper list holds at most 64 pictures", "full");
        s.ids.push(id);
      });
      return { id, state };
    },
    async imagingRemove(params) {
      await m.enter("imagingRemove", [params]);
      const t = target(params);
      if (!sim.library.has(params.id)) throw bad("id", `unknown wallpaper "${params.id}"`, "unknown");
      return commit(t, (s) => {
        s.ids = s.ids.filter((id) => id !== params.id);
      });
    },
    async imagingSet(params) {
      await m.enter("imagingSet", [params]);
      const t = target(params);
      const { wallpapers, rotate_s } = params;
      if (wallpapers === undefined && rotate_s === undefined && params.scope === undefined) {
        throw bad("wallpapers", "imaging.set needs wallpapers, rotate_s or scope");
      }
      if (wallpapers !== undefined) {
        if (wallpapers.length > 64) throw bad("wallpapers", "a wallpaper list holds at most 64 pictures", "full");
        wallpapers.forEach((id, i) => {
          if (!sim.library.has(id)) throw bad(`wallpapers[${i}]`, `unknown wallpaper "${id}"`, "unknown");
          if (wallpapers.indexOf(id) !== i) throw bad(`wallpapers[${i}]`, `"${id}" is listed twice`, "duplicate");
        });
      }
      if (rotate_s !== undefined && (rotate_s !== 0 && (rotate_s < 60 || rotate_s > 604800))) {
        throw bad("rotate_s", "rotate_s is 0 or 60 to 604800");
      }
      if (wallpapers === undefined && rotate_s === undefined) return commit(t, null);
      return commit(t, (s) => {
        if (wallpapers !== undefined) s.ids = [...wallpapers];
        if (rotate_s !== undefined) s.rotate_s = rotate_s;
      });
    },
    async imagingImage(id, size) {
      await m.enter("imagingImage", size === undefined ? [id] : [id, size]);
      if (!sim.library.has(id)) throw bad("id", `unknown wallpaper "${id}"`);
      const n = size ?? 128;
      if (n < 16 || n > 480) throw bad("size", "size is 16 to 480");
      const r: ImageResult = { w: n, h: n, png_base64: m.imagingImages[id] ?? imageFx.result.png_base64 };
      return r;
    },
    async imagingPickPicture() {
      await m.enter("imagingPickPicture", []);
      return m.imagingPicked;
    },
  };
}
