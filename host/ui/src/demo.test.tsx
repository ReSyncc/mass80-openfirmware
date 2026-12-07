import { act, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import { App } from "./App";
import { FEATURES } from "./features/registry";
import { DEMO_STATS, MockServiceClient, type MockOptions } from "./service/mockClient";
import { renderWith } from "./test/render";
import { expectServiceBody, expectServiceRow } from "./lifecycle/testing";

// `npm run dev` in a plain browser runs the app against the demo mock (service/factory.ts: every feature's
// `demo` options, DEMO_STATS, `?demo=down` or `?demo=nodevice`). This checks that every page shows real content
// there, so the app can be reviewed without a keyboard.
const demoOptions = (extra: MockOptions = {}): MockOptions => ({
  ...FEATURES.reduce<MockOptions>((o, f) => ({ ...o, ...f.demo }), {}),
  connected: true,
  stats: DEMO_STATS,
  ...extra,
});
const PAGES = ["Overview", "Appearance", "Stats", "Plugins", "Display & Sleep", "Files", "Computers", "Device"];

describe("demo mode", () => {
  it("every sidebar page renders with demo data and no error", async () => {
    renderWith(<App />, demoOptions());
    const nav = screen.getByRole("navigation", { name: "Sections" });
    for (const name of PAGES) {
      await userEvent.click(within(nav).getByRole("link", { name }));
      const h1 = await screen.findByRole("heading", { level: 1 });
      expect(h1.textContent!.length).toBeGreaterThan(0);
      await act(async () => { await new Promise((r) => setTimeout(r, 30)); });
      const main = screen.getByRole("main");
      expect(main.textContent!.length, name).toBeGreaterThan(80);
      expect(within(main).queryByRole("alert"), name).toBeNull();
      expect(main.textContent, name).not.toMatch(/Service not running|No keyboard found|Connecting to the service/);
    }
  });

  it("?demo=down and ?demo=nodevice show the service-down and no-keyboard states on Overview", async () => {
    const down = renderWith(<App />, demoOptions({ connected: false }));
    await expectServiceBody(screen);
    await expectServiceRow(screen, "not_running");
    down.unmount();
    const none = new MockServiceClient(demoOptions({ link: { state: "waiting", endpoint: "auto (usb 303a:4001)", generation: 0, attempt: 3, retry_in_ms: 1000, last_error: "no USB serial device" } }));
    renderWith(<App />, {}, none);
    expect(await screen.findByRole("heading", { name: "No keyboard found" })).toBeInTheDocument();
    expect(screen.getByRole("status", { name: "Keyboard" })).toHaveTextContent("Not connected");
  });
});
