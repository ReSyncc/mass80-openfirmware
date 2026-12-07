import { describe, expect, it } from "vitest";
import type { Feature } from "./features/feature";
import files from "./features/files";
import overview from "./features/overview";
import plugins from "./features/plugins";
import device from "./features/device";
import stats from "./features/stats";
import { hashFor, parseHash } from "./hashRoute";
import { buildRoutes, PLANNED, ROUTES, routeFromHash } from "./routes";

const Screen = () => null;
const nav = (routes: ReturnType<typeof buildRoutes>) => routes.map((r) => `${r.label}${r.comingSoon ? " (Soon)" : ""}`);

describe("routes", () => {
  it("builds today's nav from the five screens and the planned entries", () => {
    expect(nav(buildRoutes([overview, stats, device, plugins, files], PLANNED))).toEqual([
      "Overview",
      "Stats",
      "Device",
      "Plugins",
      "Files",
      "Deck (Soon)",
      "Computer profiles (Soon)",
      "Display & Sleep (Soon)",
    ]);
  });

  it("reads the route id from a hash with a query", () => {
    expect(routeFromHash("#/deck?panel=activity", ROUTES)).toBe("deck");
    expect(parseHash("#/deck?panel=activity").params.get("panel")).toBe("activity");
    expect(hashFor("deck", { panel: "activity" })).toBe("/deck?panel=activity");
    expect(hashFor("sleep")).toBe("/sleep");
  });

  it("keeps the existing entries first and in order in the real nav", () => {
    const fixed = ["overview", "stats", "device", "plugins", "files", "deck", "profiles", "sleep"];
    expect(ROUTES.map((r) => r.id).filter((id) => fixed.includes(id))).toEqual(fixed);
    expect(ROUTES[0]!.id).toBe("overview");
  });

  it("replaces a planned entry when a feature registers a route with its id", () => {
    const sleep: Feature = { id: "sleep", routes: [{ id: "sleep", label: "Display & Sleep", order: 80, component: Screen }] };
    const routes = buildRoutes([overview, sleep], PLANNED);
    expect(nav(routes)).toEqual(["Overview", "Deck (Soon)", "Computer profiles (Soon)", "Display & Sleep"]);
    expect(routes.find((r) => r.id === "sleep")!.component).toBe(Screen);
    expect(routeFromHash("#/sleep", routes)).toBe("sleep");
    expect(routeFromHash("#/sleep", buildRoutes([overview], PLANNED))).toBe("overview");
  });

  it("orders by the order key, then by id", () => {
    const f: Feature = {
      id: "x",
      routes: [
        { id: "zeta", label: "Zeta", order: 100, component: Screen },
        { id: "alpha", label: "Alpha", order: 100, component: Screen },
        { id: "early", label: "Early", order: 15, component: Screen },
      ],
    };
    expect(buildRoutes([f, overview], PLANNED).map((r) => r.id)).toEqual(["overview", "early", "deck", "profiles", "sleep", "alpha", "zeta"]);
  });

  it("rejects two routes with the same id", () => {
    const dup: Feature = { id: "dup", routes: [{ id: "overview", label: "Again", order: 1, component: Screen }] };
    expect(() => buildRoutes([overview, dup], PLANNED)).toThrow(/overview/);
  });
});
