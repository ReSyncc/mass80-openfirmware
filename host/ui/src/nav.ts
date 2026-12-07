// The desktop sidebar's structure (design/SPEC.md section 11, components/desktop/sidebar.md): Overview, then the
// sections "Screen" and "Keyboard". Each item names the route it opens, its label, its Lucide glyph (the
// reference names of design/assets/icons/map.json) and its hue. Items whose route does not exist yet or is only planned ("Soon") are left out: the spec says nothing in the sidebar is disabled.
import type { RouteDef } from "./features/feature";

export type NavHue = "neutral" | "red" | "orange" | "yellow" | "green" | "teal" | "blue" | "purple" | "pink";

export interface NavItem {
  /** Route id (`#/<id>`). */
  route: string;
  label: string;
  icon: string;
  hue: NavHue;
}

export interface NavSection {
  /** Uppercase section label; absent for the Overview item at the top. */
  label?: string;
  items: NavItem[];
}

export const NAV: readonly NavSection[] = [
  { items: [{ route: "overview", label: "Overview", icon: "home", hue: "blue" }] },
  {
    label: "Screen",
    items: [
      { route: "appearance", label: "Appearance", icon: "theme", hue: "pink" },
      { route: "stats", label: "Stats", icon: "chart", hue: "green" },
      { route: "deck", label: "Quick Actions", icon: "grid", hue: "orange" },
      { route: "plugins", label: "Plugins", icon: "plug", hue: "purple" },
    ],
  },
  {
    label: "Keyboard",
    items: [
      { route: "sleep", label: "Display & Sleep", icon: "moon", hue: "yellow" },
      { route: "files", label: "Files", icon: "dir", hue: "teal" },
      { route: "profiles", label: "Computers", icon: "monitor", hue: "neutral" },
      { route: "device", label: "Device", icon: "chip", hue: "red" },
    ],
  },
];

/** The sections to draw: only items whose route exists and is not a "Soon" entry; routes the table does not
 *  know (a new feature) go in a last unlabelled section so no page is unreachable. Empty sections vanish. */
export function visibleNav(routes: readonly RouteDef[], nav: readonly NavSection[] = NAV): NavSection[] {
  const live = new Set(routes.filter((r) => !r.comingSoon).map((r) => r.id));
  const known = new Set(nav.flatMap((s) => s.items.map((i) => i.route)));
  const sections = nav.map((s) => ({ ...s, items: s.items.filter((i) => live.has(i.route)) }));
  const extra: NavItem[] = routes
    .filter((r) => !r.comingSoon && !known.has(r.id))
    .map((r) => ({ route: r.id, label: r.label, icon: "about", hue: "neutral" }));
  if (extra.length > 0) sections.push({ items: extra });
  return sections.filter((s) => s.items.length > 0);
}
