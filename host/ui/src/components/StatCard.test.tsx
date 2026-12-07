import { render, screen, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { CoreStrip, NetworkCard, StatCard } from "./StatCard";

const cpu = (p: Partial<Parameters<typeof StatCard>[0]> = {}) => (
  <StatCard label="CPU" hue="blue" value="12" unit="%" note="3.20 GHZ · 45°C" fraction={0.12} summary="CPU, 12 percent, 3.20 gigahertz, 45 degrees" {...p} />
);

describe("StatCard", () => {
  it("is a group that reads the whole stat; label, value, unit and note are drawn", () => {
    const { container } = render(cpu());
    const g = screen.getByRole("group", { name: "CPU, 12 percent, 3.20 gigahertz, 45 degrees" });
    expect(within(g).getByText("CPU")).toBeInTheDocument();
    expect(within(g).getByText("12")).toBeInTheDocument();
    expect(within(g).getByText("%")).toBeInTheDocument();
    expect(within(g).getByText("3.20 GHZ · 45°C")).toBeInTheDocument();
    expect(container.querySelectorAll('span[class*="lit"]')).toHaveLength(3); // round(0.12 x 24)
    // not a control: nothing to focus
    expect(container.querySelector("button, a, input, [tabindex]")).toBeNull();
  });

  it("waiting: a dash, no unit, track only, 'Waiting for data'", () => {
    const { container } = render(cpu({ state: "waiting" }));
    const g = screen.getByRole("group");
    expect(within(g).getByText("—")).toBeInTheDocument();
    expect(within(g).queryByText("%")).toBeNull();
    expect(within(g).getByText("Waiting for data")).toBeInTheDocument();
    expect(container.querySelectorAll('span[class*="lit"]')).toHaveLength(0);
  });

  it("absent: a dash, no unit, 'Not available', the label stays", () => {
    const { container } = render(cpu({ state: "absent", summary: "CPU, not available" }));
    const g = screen.getByRole("group", { name: "CPU, not available" });
    expect(within(g).getByText("CPU")).toBeInTheDocument();
    expect(within(g).getByText("—")).toBeInTheDocument();
    expect(within(g).getByText("Not available")).toBeInTheDocument();
    expect(container.querySelectorAll('span[class*="lit"]')).toHaveLength(0);
  });

  it("stale: keeps the last value, unit and lit count; the note becomes 'No data <n> s' with a warn dot", () => {
    const { container } = render(cpu({ state: "stale", staleSeconds: 12 }));
    const g = screen.getByRole("group");
    expect(within(g).getByText("12")).toBeInTheDocument();
    expect(within(g).getByText("%")).toBeInTheDocument();
    expect(within(g).getByText(/No data 12 s/)).toBeInTheDocument();
    expect(within(g).queryByText("3.20 GHZ · 45°C")).toBeNull();
    expect(container.querySelectorAll('span[class*="lit"]')).toHaveLength(3);
    expect(container.querySelector('span[class*="warnDot"]')).not.toBeNull();
  });
});

describe("NetworkCard", () => {
  it("draws two values with arrows and no bar", () => {
    const { container } = render(<NetworkCard label="Network" up={{ value: "1.0", unit: "KB/s" }} down={{ value: "1.0", unit: "MB/s" }} summary="Network, up 1.0 KB/s, down 1.0 MB/s" />);
    const g = screen.getByRole("group", { name: /Network, up/ });
    expect(within(g).getByText("KB/s")).toBeInTheDocument();
    expect(within(g).getByText("MB/s")).toBeInTheDocument();
    expect(container.querySelectorAll('span[class*="seg"]')).toHaveLength(0);
  });

  it("a missing value reads a dash; absent shows both", () => {
    render(<NetworkCard label="Network" state="absent" up={null} down={null} summary="Network, not available" />);
    const g = screen.getByRole("group");
    expect(within(g).getAllByText("—")).toHaveLength(2);
    expect(within(g).getByText("Not available")).toBeInTheDocument();
  });
});

describe("CoreStrip", () => {
  it("is a list of 'Core n, p percent' with one column per core", () => {
    const { container } = render(<CoreStrip cores={[31, 22, 100]} />);
    const list = screen.getByRole("list", { name: "CPU cores" });
    expect(within(list).getAllByRole("listitem").map((li) => li.getAttribute("aria-label"))).toEqual(["Core 1, 31 percent", "Core 2, 22 percent", "Core 3, 100 percent"]);
    expect((list as HTMLElement).style.gridTemplateColumns).toBe("repeat(3, minmax(0px, 1fr))");
    expect(container.querySelectorAll('span[class*="lit"]')).toHaveLength(3 + 2 + 10); // round(3.1), round(2.2), 10
    expect(within(list).getByText("31%")).toBeInTheDocument();
  });

  it("wraps after 16 columns", () => {
    render(<CoreStrip cores={Array.from({ length: 20 }, () => 5)} />);
    expect((screen.getByRole("list") as HTMLElement).style.gridTemplateColumns).toBe("repeat(16, minmax(0px, 1fr))");
  });
});
