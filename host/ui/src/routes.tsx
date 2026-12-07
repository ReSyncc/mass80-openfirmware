import type { Feature, RouteDef } from "./features/feature";
import { FEATURES } from "./features/registry";
import { parseHash } from "./hashRoute";

export type { RouteDef } from "./features/feature";

/**
 * Planned screens (not shown in the sidebar, which has no disabled form, until a feature registers them). A feature that registers a route
 * with the same id replaces its entry automatically; nobody edits this list for that.
 */
export const PLANNED: readonly RouteDef[] = [
  { id: "deck", label: "Deck", order: 60, comingSoon: true, design: "docs/DESIGN-profiles-and-deck.md" },
  { id: "profiles", label: "Computer profiles", order: 70, comingSoon: true, design: "docs/DESIGN-profiles-and-deck.md" },
  { id: "sleep", label: "Display & Sleep", order: 80, comingSoon: true, design: "docs/DESIGN-sleep.md" },
];

/** Feature routes plus the planned entries they do not replace, by `order` (ties: by id). */
export function buildRoutes(features: readonly Feature[], planned: readonly RouteDef[]): RouteDef[] {
  const real = features.flatMap((f) => f.routes ?? []);
  const ids = new Set<string>();
  for (const r of real) {
    if (ids.has(r.id)) throw new Error(`Two routes have the id "${r.id}".`);
    ids.add(r.id);
  }
  return [...real, ...planned.filter((p) => !ids.has(p.id))].sort(
    (a, b) => a.order - b.order || (a.id < b.id ? -1 : a.id > b.id ? 1 : 0),
  );
}

/** The nav: every feature's routes (src/features/<name>/index.ts) and the remaining planned ones. */
export const ROUTES: readonly RouteDef[] = buildRoutes(FEATURES, PLANNED);

export const DEFAULT_ROUTE = "overview";

export function routeFromHash(hash: string, routes: readonly RouteDef[] = ROUTES): string {
  const { id } = parseHash(hash);
  const r = routes.find((x) => x.id === id);
  return r && !r.comingSoon ? r.id : DEFAULT_ROUTE;
}
