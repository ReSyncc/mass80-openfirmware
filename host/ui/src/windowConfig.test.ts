import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";
import { windowBandOn } from "./windowBand";

// The bridge's window (design/components/desktop/app-shell.md): 1200 x 760, minimum 960 x 600, and on macOS the
// overlay title bar with the traffic lights over the sidebar's top band. Read as data: the bridge's own tests check
// that Tauri accepts the file.
const here = (p: string) => resolve(process.cwd(), "src-tauri", p); // vitest runs in host/ui
const conf = JSON.parse(readFileSync(here("tauri.conf.json"), "utf8"));
const caps = JSON.parse(readFileSync(here("capabilities/default.json"), "utf8"));

describe("window config", () => {
  const w = conf.app.windows[0];
  it("is 1200 x 760 with a 960 x 600 minimum", () => {
    expect([w.width, w.height, w.minWidth, w.minHeight]).toEqual([1200, 760, 960, 600]);
  });
  it("uses the overlay title bar, no title text, the lights at x 20, y 16", () => {
    expect(w.titleBarStyle).toBe("Overlay");
    expect(w.hiddenTitle).toBe(true);
    expect(w.trafficLightPosition).toEqual({ x: 20, y: 16 });
    expect(w.decorations).not.toBe(false); // trafficLightPosition needs decorations
  });
  it("lets the main window start a drag from the band", () => {
    expect(caps.windows).toContain("main");
    expect(caps.permissions).toContain("core:window:allow-start-dragging");
  });
});

describe("window band", () => {
  it("is off in a plain browser and in tests, on when forced by the address", () => {
    expect(windowBandOn()).toBe(false);
    window.history.replaceState(null, "", "/?band=on");
    expect(windowBandOn()).toBe(true);
    window.history.replaceState(null, "", "/");
  });
});
