import { describeError, ServiceError } from "../../service/errors";
import type { Home, StatKey, Widget } from "./types";

/** Home has room for this many strips (ipc.md `home.set`). */
export const MAX_STRIPS = 3;
/** "Loading…" shows only after this long (appearance.md "States"). */
export const LOADING_MS = 300;
/** The keyboard-wide setting the Clock row reads and writes (docs/contracts/clock/). */
export const CLOCK_KEY = "clock.h12";
/** The new strip's values (appearance.md "Data and actions", Add strip). */
export const NEW_STRIP: readonly string[] = ["cpu", "mem", "cpu_temp"];

/** The names of the stat ids as the Stats page gives them (appearance.md "Strip selects"); the keyboard's own label is the item's caption. */
export const STAT_NAMES: Record<string, string> = {
  cpu: "CPU",
  gpu: "GPU active",
  mem: "Memory",
  gpu_mem: "GPU memory",
  cpu_temp: "CPU temperature",
  gpu_temp: "GPU temperature",
};

/** A key's name: the Stats page's, else the keyboard's label, else the key itself (a key this app does not know). */
export const statName = (key: string, keys: readonly StatKey[]): string =>
  STAT_NAMES[key] ?? keys.find((k) => k.key === key)?.label ?? key;

export const addStrip = (w: readonly Widget[]): Widget[] => [...w.map(copy), { kind: "stats", keys: [...NEW_STRIP] }];
export const removeStrip = (w: readonly Widget[], i: number): Widget[] => w.filter((_, at) => at !== i).map(copy);
export const moveStrip = (w: readonly Widget[], i: number, by: -1 | 1): Widget[] => {
  const out = w.map(copy);
  const j = i + by;
  if (j < 0 || j >= out.length) return out;
  [out[i], out[j]] = [out[j]!, out[i]!];
  return out;
};
export const setStripKey = (w: readonly Widget[], i: number, col: number, key: string): Widget[] =>
  w.map((s, at) => (at === i ? { ...s, keys: s.keys.map((k, c) => (c === col ? key : k)) } : copy(s)));
const copy = (s: Widget): Widget => ({ ...s, keys: [...s.keys] });

/** `widgets[1].keys[2]` of a `-32602`'s `data.key` as the strip and column it names; null for any other key. */
export function offendingSelect(e: unknown): { strip: number; col: number } | null {
  if (!(e instanceof ServiceError) || e.code !== -32602) return null;
  const key = (e.data as { key?: unknown } | undefined)?.key;
  const m = typeof key === "string" ? /^widgets\[(\d+)\]\.keys\[(\d+)\]$/.exec(key) : null;
  return m ? { strip: Number(m[1]), col: Number(m[2]) } : null;
}

/** The toast of a failed `home.set` or Clock write (appearance.md "States", Not saved). */
export const saveFailure = (e: unknown): string => `Could not save Home screen: ${describeError(e)}`;

/** The Media row's caption (appearance.md "States", Media on Home off). */
export const mediaCaption = (on: boolean): string =>
  on ? "What plays on this computer shows on Home. Track titles go only to the keyboard." : "Nothing about media is read or sent.";

/** `settings_device` notification params for the clock (clock contract K2). */
export const isClockChange = (n: unknown): n is { key: string; value: boolean; outcome?: string } =>
  !!n && typeof n === "object" && (n as { key?: unknown }).key === CLOCK_KEY && typeof (n as { value?: unknown }).value === "boolean" && (n as { outcome?: unknown }).outcome !== "refused";

/** A `-32001` with `device_code` 4: a firmware before the clock contract has no such key. */
export const isUnknownKey = (e: unknown): boolean =>
  e instanceof ServiceError && e.code === -32001 && (e.data as { device_code?: unknown } | undefined)?.device_code === 4;

export const isHome = (v: unknown): v is Home => {
  const h = v as { media?: unknown; widgets?: unknown; stat_keys?: unknown } | null;
  return !!h && typeof h.media === "boolean" && Array.isArray(h.widgets) && Array.isArray(h.stat_keys);
};
