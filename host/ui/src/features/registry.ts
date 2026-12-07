import type { ComponentType } from "react";
import type { Feature } from "./feature";

/**
 * Every feature, found by convention: the default export of `src/features/<name>/index.ts`. Adding
 * a folder is all it takes; nothing is registered by hand. Sorted by path for a stable order.
 *
 * Imported only by the composition roots (`routes.tsx`, `App.tsx`, `tauriClient.ts`, `mockClient.ts`),
 * never by a feature, so feature modules cannot form an import cycle with it.
 */
const modules = import.meta.glob<Feature>("./*/index.ts", { eager: true, import: "default" });

export const FEATURES: readonly Feature[] = Object.keys(modules)
  .sort()
  .map((path) => modules[path]!);

/** Every extra notification topic features declared, deduplicated and sorted. */
export const FEATURE_TOPICS: readonly string[] = [...new Set(FEATURES.flatMap((f) => f.topics ?? []))].sort();

/** Every feature's `root` component (the UI shell root hook), in registry order, keyed by feature id. */
export const FEATURE_ROOTS: readonly { id: string; Root: ComponentType }[] = FEATURES.flatMap((f) =>
  f.root ? [{ id: f.id, Root: f.root }] : [],
);
