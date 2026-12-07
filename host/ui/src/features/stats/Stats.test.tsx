import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import layoutGet from "../../../../../docs/contracts/gaps1/fixtures/ipc_stats_layout_get.json";
import layoutSet from "../../../../../docs/contracts/gaps1/fixtures/ipc_stats_layout_set.json";
import layoutSetError from "../../../../../docs/contracts/gaps1/fixtures/ipc_stats_layout_set_error.json";
import layoutIntervalError from "../../../../../docs/contracts/gaps1/fixtures/ipc_stats_layout_set_interval_error.json";
import { ServiceError } from "../../service/errors";
import { DEMO_STATS, DEMO_WAITING_LINK, MockServiceClient } from "../../service/mockClient";
import type { Transport } from "../../service/transport";
import { flush } from "../../test/helpers";
import { renderWith } from "../../test/render";
import { Stats, STALE_MIN_MS } from "./Stats";
import { statsClient } from "./client";
import { checkLayoutChange } from "./mock";
import { expectServiceBody } from "../../lifecycle/testing";

/** A stat card is a group that reads "CPU, 58 percent, ..."; the lead is its label. */
const lead = (name: string) => new RegExp(`^${name},`);
const card = (name: string) => screen.getByRole("group", { name: lead(name) });
const tile = (name: string) => within(card(name));
const FULL = { ...DEMO_STATS, gpu: 425, gpu_temp: 610, gpu_mem_used: 2048, gpu_mem_total: 8192 };

describe("System stats", () => {
  it("shows the service-down state", async () => {
    renderWith(<Stats />, { connected: false });
    await expectServiceBody(screen);
  });

  it("with no keyboard the live panels say so and the layout stays editable", async () => {
    const { client } = renderWith(<Stats />, { link: DEMO_WAITING_LINK, stats: null });
    expect(await screen.findAllByText("Stats are sent while the keyboard is connected.")).toHaveLength(2);
    expect(screen.queryByRole("heading", { name: "No keyboard found" })).not.toBeInTheDocument();
    // the layout arrives after the panels' text: the switch is disabled until it has
    await waitFor(() => expect(screen.getByRole("switch", { name: "Show CPU on the keyboard" })).not.toHaveAttribute("aria-disabled"));
    await userEvent.click(screen.getByRole("switch", { name: "Show CPU on the keyboard" }));
    await waitFor(() => expect(client.callsOf("statsLayoutSet")).toEqual([[{ shown: ["gpu", "mem", "net"] }]]));
  });

  it("waits for the first sample when there is none", async () => {
    renderWith(<Stats />, { stats: null });
    expect(await screen.findByText("Waiting for the first sample…")).toBeInTheDocument();
  });

  it("converts protocol units from the initial status sample", async () => {
    renderWith(<Stats />, { stats: DEMO_STATS });
    await screen.findByRole("group", { name: lead("CPU") });
    expect(card("CPU")).toHaveAccessibleName("CPU, 58 percent, 3.23 gigahertz, 56 degrees"); // 584 / 10, 563 / 10
    expect(tile("CPU").getByText("58")).toBeInTheDocument();
    expect(tile("CPU").getByText("3.23 GHZ · 56°C")).toBeInTheDocument();
    expect(tile("Memory").getByText("27.3")).toBeInTheDocument();
    expect(tile("Memory").getByText("GB")).toBeInTheDocument();
    expect(tile("Memory").getByText("OF 32 GB")).toBeInTheDocument();
    expect(card("Network")).toHaveAccessibleName("Network, up 1.1 KB/s, down 1.0 KB/s");
    expect(tile("Network").getAllByText("KB/s")).toHaveLength(2);
    // the cores have a panel of their own
    const cores = within(screen.getByRole("region", { name: "CPU cores" }));
    expect(cores.getAllByRole("listitem")).toHaveLength(4);
    expect(cores.getByRole("listitem", { name: "Core 3, 77 percent" })).toBeInTheDocument();
    expect(cores.getByText("77%")).toBeInTheDocument();
    expect(cores.getByText("4 cores · same scale as CPU")).toBeInTheDocument();
  });

  it("updates live from stats events", async () => {
    const { client } = renderWith(<Stats />, { stats: DEMO_STATS });
    await screen.findByRole("group", { name: lead("CPU") });
    await act(async () =>
      client.emit({ type: "stats", stats: { ...DEMO_STATS, cpu: 1000, cpu_temp: -52, net_down: 5 * 1000 * 1000, mem_used: 512, mem_total: 1024 } }),
    );
    expect(card("CPU")).toHaveAccessibleName(/^CPU, 100 percent, .*, -5 degrees$/);
    expect(tile("CPU").getByText(/-5°C/)).toBeInTheDocument();
    expect(card("Network")).toHaveAccessibleName(/down 5\.0 MB\/s$/);
    expect(tile("Memory").getByText("OF 1 GB")).toBeInTheDocument();
    expect(tile("Memory").getByText("512")).toBeInTheDocument();
    expect(tile("Memory").getByText("MB")).toBeInTheDocument();
  });

  it("shows the first pushed sample when none existed", async () => {
    const { client } = renderWith(<Stats />, { stats: null });
    await screen.findByText("Waiting for the first sample…");
    await act(async () => client.emit({ type: "stats", stats: { cpu: 250 } }));
    expect(card("CPU")).toHaveAccessibleName(/^CPU, 25 percent/);
  });

  it("handles missing fields and an absent GPU gracefully", async () => {
    renderWith(<Stats />, { stats: { cpu: 100 } });
    await screen.findByRole("group", { name: lead("CPU") });
    expect(tile("GPU active").getByText("Not available")).toBeInTheDocument();
    expect(tile("CPU").getByText("— GHZ · —")).toBeInTheDocument(); // the parts the sample lacks read a dash (clock, temperature)
    expect(card("Memory")).toHaveAccessibleName("Memory, not available");
    expect(tile("Memory").getByText("—")).toBeInTheDocument();
    expect(tile("Memory").getByText("Not available")).toBeInTheDocument();
    expect(tile("Network").getAllByText("—")).toHaveLength(2);
    expect(screen.getByText("This computer reports no per-core values.")).toBeInTheDocument();
    expect(screen.queryByText("NaN", { exact: false })).not.toBeInTheDocument();
  });

  it("shows GPU values with unit conversion when they are present", async () => {
    renderWith(<Stats />, { stats: FULL, statsLayout: { shown: ["gpu", "gpu_mem", "gpu_temp", "cpu_temp"], interval_ms: 1000 } });
    await screen.findByRole("group", { name: lead("GPU memory") });
    expect(card("GPU active")).toHaveAccessibleName("GPU active, 43 percent, 61 degrees");
    expect(tile("GPU active").getByText("TEMP 61°C")).toBeInTheDocument();
    expect(card("GPU memory")).toHaveAccessibleName("GPU memory, 2.0 GB of 8.0 GB");
    expect(tile("GPU memory").getByText("OF 8 GB")).toBeInTheDocument();
    expect(card("GPU temperature")).toHaveAccessibleName("GPU temperature, 61 degrees");
    expect(card("CPU temperature")).toHaveAccessibleName("CPU temperature, 56 degrees");
    expect(screen.queryByText(/reports no GPU temperature/)).not.toBeInTheDocument();
  });

  it("says when the computer reports no GPU temperature (the honest label stays)", async () => {
    renderWith(<Stats />, { stats: DEMO_STATS });
    await screen.findByRole("group", { name: lead("CPU") });
    expect(screen.getByText(/is the share of time the GPU was busy/)).toHaveTextContent("GPU active is the share of time the GPU was busy. It is not load and not memory use. This computer reports no GPU temperature, so the note reads TEMP —.");
  });

  it("explains when the device has not requested stats", async () => {
    const client = new MockServiceClient({ stats: null });
    const orig = client.status.bind(client);
    client.status = async () => ({ ...(await orig()), stats_stream: { active: false, interval_ms: 1000, keys: null } });
    renderWith(<Stats />, {}, client);
    expect(await screen.findByText("The keyboard has not asked for stats yet. They appear here when it does.")).toBeInTheDocument();
    expect(screen.queryByText(/Updating every/)).not.toBeInTheDocument();
  });

  it("titles the Live panel with this computer's name, and says 'Live values' without one", async () => {
    renderWith(<Stats />, { stats: DEMO_STATS, themeProfile: { name: "Studio Mac" } });
    expect(await screen.findByRole("heading", { name: "Live from Studio Mac" })).toBeInTheDocument();
  });
});

describe("Stats: the layout the Live panel follows (gaps1 rows 10 and 11)", () => {
  it("shows the stats of `shown`, in that order", async () => {
    renderWith(<Stats />, { stats: FULL, statsLayout: { shown: ["mem", "cpu", "net", "gpu_temp"], interval_ms: 2000 } });
    await screen.findByRole("group", { name: lead("GPU temperature") });
    const live = within(screen.getByRole("region", { name: "Live values" }));
    expect(live.getAllByRole("group").map((r) => r.querySelector('[class*="label"]')?.textContent)).toEqual(["Memory", "CPU", "Network", "GPU temperature"]);
    expect(screen.queryByRole("group", { name: lead("GPU active") })).not.toBeInTheDocument();
  });

  it("reads the layout once and lists shown, then the rest (not shown), in sentence-case names", async () => {
    const { client } = renderWith(<Stats />, { stats: DEMO_STATS, statsLayout: layoutGet.result as never });
    await screen.findByRole("group", { name: lead("CPU") });
    expect(client.callsOf("statsLayoutGet")).toHaveLength(1);
    const shown = within(screen.getByRole("list", { name: "Shown on the keyboard" }));
    const names = (li: HTMLElement) => within(li).getByTestId("stat-name").textContent;
    expect(shown.getAllByRole("listitem").map(names)).toEqual(["CPU", "GPU active", "Memory", "Network"]);
    const rest = within(screen.getByRole("list", { name: "Not shown" }));
    expect(rest.getAllByRole("listitem").map(names)).toEqual([
      "CPU temperature",
      "GPU memory",
      "GPU temperature",
    ]);
    expect(screen.getByText("The Stats screen has room for four. Drag to change the order.")).toBeInTheDocument();
    expect(screen.getByRole("radio", { name: "1 s" })).toHaveAttribute("aria-checked", "true");
  });

  it("a stat the sample has no value for reads 'Not available' instead of a switch, in Not shown", async () => {
    renderWith(<Stats />, { stats: { ...DEMO_STATS } }); // no gpu_mem, gpu_temp
    await screen.findByRole("group", { name: lead("CPU") });
    const rest = within(screen.getByRole("list", { name: "Not shown" }));
    expect(rest.getByText("GPU memory").closest("li")).toHaveTextContent("Not available");
    expect(rest.queryByRole("switch", { name: "Show GPU memory on the keyboard" })).not.toBeInTheDocument();
    expect(rest.getByRole("switch", { name: "Show CPU temperature on the keyboard" })).toBeInTheDocument(); // cpu_temp is in the sample
  });

  describe("switches", () => {
    it("switching one off saves `shown` without it and moves it to the top of Not shown", async () => {
      const { client } = renderWith(<Stats />, { stats: FULL });
      await userEvent.click(await screen.findByRole("switch", { name: "Show GPU active on the keyboard" }));
      expect(client.callsOf("statsLayoutSet")).toEqual([[{ shown: ["cpu", "mem", "net"] }]]);
      expect(await screen.findByText("Saved")).toBeInTheDocument();
      const rest = within(screen.getByRole("list", { name: "Not shown" }));
      expect(rest.getAllByRole("listitem")[0]).toHaveTextContent("GPU active");
      expect(screen.queryByRole("group", { name: lead("GPU active") })).not.toBeInTheDocument();
    });

    it("switching one on appends it", async () => {
      const { client } = renderWith(<Stats />, { stats: FULL, statsLayout: { shown: ["cpu", "mem"], interval_ms: 1000 } });
      await userEvent.click(await screen.findByRole("switch", { name: "Show GPU temperature on the keyboard" }));
      expect(client.callsOf("statsLayoutSet")).toEqual([[{ shown: ["cpu", "mem", "gpu_temp"] }]]);
      expect(await screen.findByRole("group", { name: lead("GPU temperature") })).toBeInTheDocument();
    });

    it("a fifth is refused with the tooltip 'Turn another stat off first.' and nothing is sent", async () => {
      const { client } = renderWith(<Stats />, { stats: FULL });
      const sw = await screen.findByRole("switch", { name: "Show CPU temperature on the keyboard" });
      expect(sw).toHaveAttribute("aria-disabled", "true");
      expect(sw).toHaveAccessibleDescription("Turn another stat off first.");
      await userEvent.click(sw);
      expect(sw).not.toBeChecked();
      expect(client.callsOf("statsLayoutSet")).toHaveLength(0);
    });

    it("the last one cannot be switched off: 'Keep at least one stat'", async () => {
      const { client } = renderWith(<Stats />, { stats: FULL, statsLayout: { shown: ["mem"], interval_ms: 1000 } });
      const sw = await screen.findByRole("switch", { name: "Show Memory on the keyboard" });
      await waitFor(() => expect(sw).toHaveAttribute("aria-disabled", "true")); // once the stored layout is read
      expect(sw).toHaveAccessibleDescription("Keep at least one stat");
      await userEvent.click(sw);
      expect(sw).toBeChecked();
      expect(client.callsOf("statsLayoutSet")).toHaveLength(0);
    });
  });

  describe("order", () => {
    it("the handle's arrow keys move a stat and save the new order", async () => {
      const { client } = renderWith(<Stats />, { stats: FULL });
      const handle = await screen.findByRole("button", { name: "Move Memory" });
      handle.focus();
      await userEvent.keyboard("{ArrowUp}");
      expect(client.callsOf("statsLayoutSet")).toEqual([[{ shown: ["cpu", "mem", "gpu", "net"] }]]);
      await userEvent.keyboard("{ArrowDown}{ArrowDown}");
      expect(client.callsOf("statsLayoutSet").at(-1)).toEqual([{ shown: ["cpu", "gpu", "net", "mem"] }]);
      await userEvent.keyboard("{ArrowDown}"); // already last: nothing
      expect(client.callsOf("statsLayoutSet")).toHaveLength(3);
    });

    const dt = () => ({ setData: vi.fn(), getData: vi.fn(), effectAllowed: "", dropEffect: "" });
    /** The stored layout has been read: the rows can be dragged. */
    const ready = () => waitFor(() => expect(screen.getByRole("list", { name: "Shown on the keyboard" }).querySelector("li")).toHaveAttribute("draggable", "true"));
    const li = (name: string) => screen.getByText(name, { selector: "li span" }).closest("li")!;

    it("dragging a row before another reorders and saves", async () => {
      const { client } = renderWith(<Stats />, { stats: FULL });
      await screen.findByRole("switch", { name: "Show Network on the keyboard" });
      await ready();
      const data = dt();
      fireEvent.dragStart(li("Network"), { dataTransfer: data });
      fireEvent.dragOver(li("CPU"), { dataTransfer: data });
      fireEvent.drop(li("CPU"), { dataTransfer: data });
      await flush();
      expect(client.callsOf("statsLayoutSet")).toEqual([[{ shown: ["net", "cpu", "gpu", "mem"] }]]);
    });

    it("dropping below the last row moves it to the end", async () => {
      const { client } = renderWith(<Stats />, { stats: FULL });
      await screen.findByRole("switch", { name: "Show Network on the keyboard" });
      await ready();
      const data = dt();
      fireEvent.dragStart(li("CPU"), { dataTransfer: data });
      fireEvent.dragOver(screen.getByRole("list", { name: "Shown on the keyboard" }), { dataTransfer: data });
      fireEvent.drop(screen.getByRole("list", { name: "Shown on the keyboard" }), { dataTransfer: data });
      await flush();
      expect(client.callsOf("statsLayoutSet")).toEqual([[{ shown: ["gpu", "mem", "net", "cpu"] }]]);
    });

    it("dropping a row where it is sends nothing", async () => {
      const { client } = renderWith(<Stats />, { stats: FULL });
      await screen.findByRole("switch", { name: "Show Network on the keyboard" });
      await ready();
      const data = dt();
      fireEvent.dragStart(li("GPU active"), { dataTransfer: data });
      fireEvent.drop(li("GPU active"), { dataTransfer: data });
      expect(client.callsOf("statsLayoutSet")).toHaveLength(0);
    });

    it("a fifth dragged into the shown list is refused: the row returns to where it was", async () => {
      const { client } = renderWith(<Stats />, { stats: FULL });
      await screen.findByRole("switch", { name: "Show Network on the keyboard" });
      await ready();
      const data = dt();
      fireEvent.dragStart(li("GPU memory"), { dataTransfer: data });
      fireEvent.dragOver(li("CPU"), { dataTransfer: data });
      fireEvent.drop(li("CPU"), { dataTransfer: data });
      await flush();
      expect(client.callsOf("statsLayoutSet")).toHaveLength(0);
      expect(within(screen.getByRole("list", { name: "Not shown" })).getByText("GPU memory")).toBeInTheDocument();
    });

    it("a stat dragged in from Not shown joins at the drop position when there is room", async () => {
      const { client } = renderWith(<Stats />, { stats: FULL, statsLayout: { shown: ["cpu", "mem"], interval_ms: 1000 } });
      await screen.findByRole("switch", { name: "Show Memory on the keyboard" });
      await ready();
      const data = dt();
      fireEvent.dragStart(li("GPU memory"), { dataTransfer: data });
      fireEvent.dragOver(li("Memory"), { dataTransfer: data });
      fireEvent.drop(li("Memory"), { dataTransfer: data });
      await flush();
      expect(client.callsOf("statsLayoutSet")).toEqual([[{ shown: ["cpu", "gpu_mem", "mem"] }]]);
    });

    it("a shown row dragged onto Not shown is switched off", async () => {
      const { client } = renderWith(<Stats />, { stats: FULL });
      await screen.findByRole("switch", { name: "Show Network on the keyboard" });
      await ready();
      const data = dt();
      fireEvent.dragStart(li("Network"), { dataTransfer: data });
      const rest = screen.getByRole("list", { name: "Not shown" }).parentElement!;
      fireEvent.dragOver(rest, { dataTransfer: data });
      fireEvent.drop(rest, { dataTransfer: data });
      await flush();
      expect(client.callsOf("statsLayoutSet")).toEqual([[{ shown: ["cpu", "gpu", "mem"] }]]);
    });
  });

  describe("Update every", () => {
    it("saves interval_ms at once", async () => {
      const { client } = renderWith(<Stats />, { stats: FULL });
      await userEvent.click(await screen.findByRole("radio", { name: "5 s" }));
      expect(client.callsOf("statsLayoutSet")).toEqual([[{ interval_ms: 5000 }]]);
      expect(screen.getByRole("radio", { name: "5 s" })).toHaveAttribute("aria-checked", "true");
      await userEvent.click(screen.getByRole("radio", { name: "2 s" }));
      expect(client.callsOf("statsLayoutSet").at(-1)).toEqual([{ interval_ms: 2000 }]);
    });

    it("the current choice sends nothing", async () => {
      const { client } = renderWith(<Stats />, { stats: FULL });
      await userEvent.click(await screen.findByRole("radio", { name: "1 s" }));
      expect(client.callsOf("statsLayoutSet")).toHaveLength(0);
    });

    it("the pill shows the cadence the keyboard asked for (stats_stream), not the stored choice", async () => {
      const client = new MockServiceClient({ stats: FULL, statsLayout: { shown: ["cpu"], interval_ms: 5000 } });
      const orig = client.status.bind(client);
      client.status = async () => ({ ...(await orig()), stats_stream: { active: true, interval_ms: 2000, keys: null } });
      renderWith(<Stats />, {}, client);
      expect(await screen.findByText("Updating every 2 s")).toBeInTheDocument();
      await waitFor(() => expect(screen.getByRole("radio", { name: "5 s" })).toHaveAttribute("aria-checked", "true"));
    });
  });

  describe("errors", () => {
    it("a refused change (-32602, the fixture's) puts the list back and toasts the reason", async () => {
      const { client } = renderWith(<Stats />, { stats: FULL });
      const e = layoutSetError.error;
      client.fail("statsLayoutSet", ServiceError.rpc(e.code, e.message, e.data));
      await userEvent.click(await screen.findByRole("switch", { name: "Show GPU active on the keyboard" }));
      expect(await screen.findByRole("alert")).toHaveTextContent("Could not save Stats: shown holds 1 to 4 different stats");
      const shown = within(screen.getByRole("list", { name: "Shown on the keyboard" }));
      expect(shown.getAllByRole("listitem")).toHaveLength(4);
      expect(shown.getByRole("switch", { name: "Show GPU active on the keyboard" })).toBeChecked();
      expect(within(screen.getByRole("list", { name: "Not shown" })).queryByText("GPU active")).not.toBeInTheDocument();
    });

    it("a configuration that could not be written (-32004) puts the interval back", async () => {
      const { client } = renderWith(<Stats />, { stats: FULL });
      client.fail("statsLayoutSet", ServiceError.rpc(-32004, "config.toml is read-only"));
      await userEvent.click(await screen.findByRole("radio", { name: "5 s" }));
      expect(await screen.findByRole("alert")).toHaveTextContent("Could not save Stats: Local file problem: config.toml is read-only");
      expect(screen.getByRole("radio", { name: "1 s" })).toHaveAttribute("aria-checked", "true");
    });

    it("a timeout toasts and reverts", async () => {
      const { client } = renderWith(<Stats />, { stats: FULL });
      client.fail("statsLayoutSet", ServiceError.rpc(-32002, "timeout"));
      await userEvent.click(await screen.findByRole("radio", { name: "2 s" }));
      expect(await screen.findByRole("alert")).toHaveTextContent("Could not save Stats: The keyboard did not answer in time.");
      expect(screen.getByRole("radio", { name: "1 s" })).toHaveAttribute("aria-checked", "true");
    });

    it("a service without stats.layout.* (-32601): read-only, with the tooltip 'Not available yet', Live shows the default four", async () => {
      const { client } = renderWith(<Stats />, { stats: FULL, statsLayoutMissing: true });
      await screen.findByRole("group", { name: lead("CPU") });
      const sw = screen.getByRole("switch", { name: "Show CPU on the keyboard" });
      await waitFor(() => expect(sw).toHaveAccessibleDescription("Not available yet"));
      expect(sw).toHaveAttribute("aria-disabled", "true");
      expect(sw).toHaveAccessibleDescription("Not available yet");
      expect(screen.getByRole("radio", { name: "2 s" })).toHaveAttribute("aria-disabled", "true");
      expect(screen.getByRole("radio", { name: "2 s" })).toHaveAccessibleDescription("Not available yet");
      expect(screen.getByRole("button", { name: "Move CPU" })).toHaveAttribute("aria-disabled", "true");
      await userEvent.click(sw);
      await userEvent.click(screen.getByRole("radio", { name: "2 s" }));
      expect(client.callsOf("statsLayoutSet")).toHaveLength(0);
      expect(screen.getByRole("group", { name: lead("GPU active") })).toBeInTheDocument();
    });

    it("a layout that cannot be read shows the error and retries", async () => {
      const client = new MockServiceClient({ stats: FULL });
      client.fail("statsLayoutGet", ServiceError.rpc(-32002, "timeout"));
      renderWith(<Stats />, {}, client);
      expect(await screen.findByRole("alert")).toHaveTextContent(/Could not load which stats the keyboard shows: The keyboard did not answer/);
      await userEvent.click(screen.getByRole("button", { name: "Retry" }));
      expect(await screen.findByRole("switch", { name: "Show CPU on the keyboard" })).not.toHaveAttribute("aria-disabled");
    });

    it("changes made one after the other are sent in order", async () => {
      const { client } = renderWith(<Stats />, { stats: FULL });
      await screen.findByRole("radio", { name: "5 s" });
      await userEvent.click(screen.getByRole("radio", { name: "5 s" }));
      await userEvent.click(screen.getByRole("switch", { name: "Show Network on the keyboard" }));
      expect(client.callsOf("statsLayoutSet")).toEqual([[{ interval_ms: 5000 }], [{ shown: ["cpu", "gpu", "mem"] }]]);
    });
  });

  describe("stale (3 x the interval, at least 3 s)", () => {
    beforeEach(() => vi.useFakeTimers({ shouldAdvanceTime: true }));
    afterEach(() => vi.useRealTimers());
    const advance = async (ms: number) => {
      await act(async () => {
        vi.advanceTimersByTime(ms);
      });
    };

    it("after 3 s without a sample (interval 1 s): the pill, the notes and muted values", async () => {
      const { client } = renderWith(<Stats />, { stats: DEMO_STATS });
      await flush(8);
      expect(screen.getByText("Updating every 1 s")).toBeInTheDocument();
      await advance(STALE_MIN_MS - 1000);
      expect(screen.queryByText(/No data for/)).not.toBeInTheDocument();
      await advance(1100);
      expect(screen.getByText("No data for 3 s")).toBeInTheDocument();
      expect(screen.getAllByText("No data 3 s").length).toBeGreaterThanOrEqual(3); // the cards that have a value (GPU active has none)
      expect(card("CPU")).toHaveAccessibleName("CPU, no data for 3 seconds, last 58 percent"); // the last value stays
      expect(tile("CPU").getByText("58")).toBeInTheDocument();
      // the next sample recovers by itself
      await act(async () => client.emit({ type: "stats", stats: { ...DEMO_STATS, cpu: 100 } }));
      expect(screen.queryByText(/No data for/)).not.toBeInTheDocument();
      expect(screen.getByText("Updating every 1 s")).toBeInTheDocument();
    });

    it("a 5 s cadence is stale after 15 s", async () => {
      const client = new MockServiceClient({ stats: DEMO_STATS });
      const orig = client.status.bind(client);
      client.status = async () => ({ ...(await orig()), stats_stream: { active: true, interval_ms: 5000, keys: null } });
      renderWith(<Stats />, {}, client);
      await flush(8);
      await advance(14_000);
      expect(screen.queryByText(/No data for/)).not.toBeInTheDocument();
      await advance(2000);
      expect(screen.getByText(/No data for 1[56] s/)).toBeInTheDocument();
    });
  });
});

describe("stats.layout on the wire and in the mock", () => {
  it("the client sends the fixtures' params", async () => {
    const rpc = vi.fn(async () => layoutGet.result);
    const t: Transport = { rpc: rpc as Transport["rpc"], command: () => Promise.reject(new Error("unused")) };
    const c = statsClient(t);
    expect(await c.statsLayoutGet()).toEqual(layoutGet.result);
    await c.statsLayoutSet(layoutSet.params as never);
    await c.statsLayoutSet(layoutIntervalError.params);
    expect(rpc.mock.calls).toEqual([["stats.layout.get"], ["stats.layout.set", layoutSet.params], ["stats.layout.set", layoutIntervalError.params]]);
  });

  it("the mock applies a change, all or nothing, and refuses as the contract does", async () => {
    const m = new MockServiceClient();
    expect(await m.statsLayoutSet(layoutSet.params as never)).toEqual(layoutSet.result);
    expect(await m.statsLayoutGet()).toEqual(layoutSet.result);
    await expect(m.statsLayoutSet(layoutSetError.params as never)).rejects.toMatchObject({ code: -32602, data: { key: "shown" } });
    await expect(m.statsLayoutSet(layoutIntervalError.params)).rejects.toMatchObject({ code: -32602, data: { key: "interval_ms" } });
    expect(await m.statsLayoutGet()).toEqual(layoutSet.result); // unchanged
    expect(() => checkLayoutChange({})).toThrow();
    expect(() => checkLayoutChange({ shown: [] })).toThrow();
    expect(() => checkLayoutChange({ shown: ["cpu", "cpu"] })).toThrow();
    expect(() => checkLayoutChange({ shown: ["cpu", "nope" as never] })).toThrow();
    expect(() => checkLayoutChange({ shown: ["cpu"], interval_ms: 5000 })).not.toThrow();
  });

  it("without the methods the mock answers -32601", async () => {
    const m = new MockServiceClient({ statsLayoutMissing: true });
    await expect(m.statsLayoutGet()).rejects.toMatchObject({ code: -32601 });
    await expect(m.statsLayoutSet({ interval_ms: 2000 })).rejects.toMatchObject({ code: -32601 });
  });
});
