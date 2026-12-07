import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { DEMO_PLUGINS } from "../features/plugins/mock";
import { createClient } from "./factory";
import { DEMO_STATS, DEMO_WAITING_LINK, MockServiceClient } from "./mockClient";

describe("createClient in a plain browser", () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => {
    vi.useRealTimers();
    window.history.replaceState(null, "", "/");
  });

  it("returns the demo mock with core and feature demo data", () => {
    const c = createClient() as MockServiceClient;
    expect(c).toBeInstanceOf(MockServiceClient);
    expect(c.connected).toBe(true);
    expect(c.stats).toEqual(DEMO_STATS);
    expect(c.plugins).toEqual(DEMO_PLUGINS);
    expect(c.latency).toBe(150);
  });

  it("?demo=nodevice and ?demo=down show the empty states", () => {
    window.history.replaceState(null, "", "/?demo=nodevice");
    expect((createClient() as MockServiceClient).link).toEqual(DEMO_WAITING_LINK);
    window.history.replaceState(null, "", "/?demo=down");
    expect((createClient() as MockServiceClient).connected).toBe(false);
  });
});
