import { screen, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import statusClock from "../../../../../docs/contracts/clock/fixtures/ipc_status_clock.json";
import { MockServiceClient } from "../../service/mockClient";
import { DEMO_DEVICE_LINK } from "../../service/demo";
import type { DeviceClock, LinkStatus } from "../../service/types";
import { flush } from "../../test/helpers";
import { renderWith } from "../../test/render";
import { clockFact } from "./clockFact";
import { Device } from "./Device";

const FIXTURE = statusClock.result.link.device.status.extra.clock as DeviceClock;
const at = (y: number, mo: number, d: number, h: number, mi: number) => new Date(y, mo, d, h, mi).getTime();
const NOW = at(2026, 10, 17, 18, 0);

describe("the CLOCK fact", () => {
  it("synced today: the local time of set_ms", () => {
    expect(clockFact({ state: "synced", set_ms: at(2026, 10, 17, 10, 12) }, NOW)).toEqual({ text: "Synced 10:12", muted: false, drift: null });
    expect(clockFact({ state: "synced", set_ms: at(2026, 10, 17, 9, 5) }, NOW).text).toBe("Synced 09:05");
  });
  it("synced on another day: its date", () => {
    expect(clockFact({ state: "synced", set_ms: at(2026, 10, 12, 10, 12) }, NOW).text).toBe("Synced 12 Nov");
    expect(clockFact({ state: "synced", set_ms: at(2025, 10, 17, 10, 12) }, NOW).text).toBe("Synced 17 Nov");
  });
  it("kept and none", () => {
    expect(clockFact({ state: "kept" }, NOW)).toEqual({ text: "Kept by the keyboard since its restart", muted: false, drift: null });
    expect(clockFact({ state: "none", skew_ms: 5000, span_s: 999999 }, NOW)).toEqual({ text: "Not set", muted: true, drift: null });
  });
  it("the drift line: |skew| in s to one decimal, span in whole days, only from a day on, only with both", () => {
    expect(clockFact({ state: "synced", set_ms: NOW, skew_ms: 1840, span_s: 259200 }, NOW).drift).toBe("Drifted 1.8 s in 3 days");
    expect(clockFact({ state: "synced", set_ms: NOW, skew_ms: -1840, span_s: 259200 }, NOW).drift).toBe("Drifted 1.8 s in 3 days");
    expect(clockFact(FIXTURE, NOW).drift).toBe("Drifted 1.3 s in 1 day");
    expect(clockFact({ state: "synced", set_ms: NOW, skew_ms: 1840, span_s: 86399 }, NOW).drift).toBeNull();
    expect(clockFact({ state: "synced", set_ms: NOW, skew_ms: null, span_s: 259200 }, NOW).drift).toBeNull();
    expect(clockFact({ state: "synced", set_ms: NOW, skew_ms: 1840, span_s: null }, NOW).drift).toBeNull();
    expect(clockFact({ state: "kept", skew_ms: 200, span_s: 172800 }, NOW).drift).toBe("Drifted 0.2 s in 2 days");
    expect(clockFact({ state: "synced", set_ms: NOW, skew_ms: 0, span_s: 129600 }, NOW).drift).toBe("Drifted 0.0 s in 2 days");
  });
});

const withClock = (clock: DeviceClock | undefined): LinkStatus => {
  const link = structuredClone(DEMO_DEVICE_LINK);
  link.device!.status = { ...link.device!.status!, extra: clock ? { fw_ver: "0.3.0", clock } : { fw_ver: "0.3.0" } };
  return link;
};
async function render(link: LinkStatus) {
  renderWith(<Device />, { link }, new MockServiceClient({ link }));
  await flush(12);
}

describe("the CLOCK fact in the Keyboard panel", () => {
  it("shows the fixture's clock with its drift line", async () => {
    await render(withClock(FIXTURE));
    const kbd = screen.getByRole("region", { name: "Keyboard" });
    expect(within(kbd).getByText("Clock")).toBeInTheDocument();
    expect(within(kbd).getByText(/^Synced /)).toBeInTheDocument();
    expect(within(kbd).getByText("Drifted 1.3 s in 1 day")).toBeInTheDocument();
  });
  it("Not set is muted", async () => {
    await render(withClock({ state: "none" }));
    const kbd = screen.getByRole("region", { name: "Keyboard" });
    expect(within(kbd).getByText("Not set").closest("dd")).toHaveClass(/absent/);
  });
  it("is not drawn while extra.clock is absent", async () => {
    await render(withClock(undefined));
    expect(within(screen.getByRole("region", { name: "Keyboard" })).queryByText("Clock")).not.toBeInTheDocument();
  });
});
