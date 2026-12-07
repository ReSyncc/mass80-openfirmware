import type { ComponentType } from "react";
import type { ServiceClient } from "../service/client";
import type { MockOptions, MockServiceClient } from "../service/mockClient";
import type { Transport } from "../service/transport";

/** One nav entry. */
export interface RouteDef {
  /** URL hash (`#/<id>`) and React key. Unique across features. */
  id: string;
  label: string;
  /**
   * Position in the nav, ascending (ties: by id). Existing: overview 10, stats 20, settings 30,
   * plugins 40, files 50, planned deck 60, profiles 70, sleep 80. New features: 100+.
   */
  order: number;
  /** Screen component. Absent for "coming soon" entries. */
  component?: ComponentType;
  /** Shown disabled in the nav with a "Soon" tag. */
  comingSoon?: boolean;
  /** Where the design lives, for planned screens. */
  design?: string;
}

/** What a panel is given by the page that renders its slot: the page's scope view and this computer's name (null
 *  when unknown). */
export type PanelProps = { view: "global" | "this_computer"; computer: string | null };

/**
 * A panel a feature contributes to another page (`<PanelSlot slot="...">`, `PanelSlot.tsx`). Slots: `appearance`
 * (the Appearance page, after its Theme panel). Orders there: imaging 100 (Wallpaper), home 200 (Home screen), media
 * 300 (Media), sound 400 (Sound). No two panels share a slot and an order (registry.test.ts).
 */
export type PanelDef = { slot: string; order: number; component: ComponentType<PanelProps> };

/** Methods a feature adds to `ServiceClient`, built on the real transport. */
export type ClientSlice = (t: Transport) => Partial<ServiceClient>;

/**
 * The same methods for `MockServiceClient`. Called from the mock's constructor: initialise the
 * feature's own mock state on `mock` (from `opts`), return the methods. Each method should start
 * with `await mock.enter("<methodName>", [args])` so calls/fail/hold/latency/service-down apply.
 */
export type MockSlice = (mock: MockServiceClient, opts: MockOptions) => Partial<ServiceClient>;

/**
 * A feature's manifest: the default export of `src/features/<name>/index.ts`. Picked up by
 * `registry.ts` automatically (no registration line).
 */
export interface Feature {
  /** Folder name. */
  id: string;
  /** Nav entries. A route with the id of a planned "Soon" entry (routes.tsx) replaces it. */
  routes?: RouteDef[];
  /** Real implementation of the methods this feature adds to `ServiceClient`. */
  client?: ClientSlice;
  /** Mock implementation of the same methods (tests, browser demo). Must cover the same names. */
  mock?: MockSlice;
  /**
   * Extra m80d notification topics (e.g. `"power"`). The bridge subscribes them on every
   * (re)connect and delivers their notifications as `{type: "notification", method, params}`
   * events; read them with `useNotification`.
   */
  topics?: string[];
  /** Options merged into the browser-demo mock (`npm run dev`). */
  demo?: MockOptions;
  /**
   * Rendered once for the app's lifetime, inside the service provider, whatever the route (the UI
   * shell root hook): for work that is not a screen, e.g. the theme feature's runtime applier.
   * Usually renders nothing visible. A feature without `root` is unaffected.
   */
  root?: ComponentType;
  /** Panels for other pages' slots (the UI panel slot, docs/contracts/imaging/README.md "Seams this contract uses"). */
  panels?: PanelDef[];
}
