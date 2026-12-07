// The window's address is its hash: "#/<route>" with an optional query for the page that opens
// ("#/deck?panel=activity": Quick Actions with its Activity panel open). No imports: any module may read it.

export interface HashRoute {
  /** The route id ("deck"); "" when the hash names none. */
  id: string;
  params: URLSearchParams;
}

export function parseHash(hash: string): HashRoute {
  const rest = hash.replace(/^#\/?/, "");
  const q = rest.indexOf("?");
  return { id: q < 0 ? rest : rest.slice(0, q), params: new URLSearchParams(q < 0 ? "" : rest.slice(q + 1)) };
}

/** "#/deck?panel=activity" without the "#": the value to assign to `location.hash`. */
export function hashFor(route: string, params?: Record<string, string>): string {
  const q = params ? new URLSearchParams(params).toString() : "";
  return q ? `/${route}?${q}` : `/${route}`;
}
