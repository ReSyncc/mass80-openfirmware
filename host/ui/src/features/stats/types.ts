// Wire types of `stats.layout.*` (docs/contracts/gaps1/README.md "Rows 10 and 11").

export type StatId = "cpu" | "gpu" | "mem" | "net" | "cpu_temp" | "gpu_mem" | "gpu_temp";

/** Every stat id, in the contract's order (the first four are the built cards, the last three are new). */
export const STAT_IDS: readonly StatId[] = ["cpu", "gpu", "mem", "net", "cpu_temp", "gpu_mem", "gpu_temp"];

/** What the keyboard shows (1 to 4 distinct stats, in order) and how often the computer samples. */
export interface StatsLayout {
  shown: StatId[];
  interval_ms: number;
}

export const INTERVALS_MS = [1000, 2000, 5000] as const;
export const MAX_SHOWN = 4;
/** The layout of a computer that never chose one (the device uses it when the profile has no `stats.cbor`). */
export const DEFAULT_LAYOUT: StatsLayout = { shown: ["cpu", "gpu", "mem", "net"], interval_ms: 1000 };
