import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it, vi } from "vitest";
import clockNotification from "../../../../../docs/contracts/clock/fixtures/ipc_settings_device_notification_h12.json";
import get from "../../../../../docs/contracts/home/fixtures/ipc_home_get.json";
import getDefault from "../../../../../docs/contracts/home/fixtures/ipc_home_get_default.json";
import notification from "../../../../../docs/contracts/home/fixtures/ipc_home_notification.json";
import setFx from "../../../../../docs/contracts/home/fixtures/ipc_home_set.json";
import errorCount from "../../../../../docs/contracts/home/fixtures/ipc_home_set_error_count.json";
import errorKey from "../../../../../docs/contracts/home/fixtures/ipc_home_set_error_key.json";
import mediaOff from "../../../../../docs/contracts/home/fixtures/ipc_home_set_media_off.json";
import { ServiceError } from "../../service/errors";
import type { MockOptions, MockServiceClient } from "../../service/mockClient";
import { DEMO_WAITING_LINK, renderWith } from "../../test/render";
import { resetAppearanceView, ThemeScreen } from "../theme/ThemeScreen";
import feature from "./index";
import { HomePanel } from "./HomePanel";
import type { Home } from "./types";

const as = <T,>(v: unknown) => v as T;
const home = (fx: { result: unknown }) => as<Home>(fx.result);
const wait = (ms = 30) => act(async () => { await new Promise((r) => setTimeout(r, ms)); });
const button = (name: string | RegExp) => screen.getByRole("button", { name });
const select = (strip: number, col: number) => screen.getByRole("button", { name: new RegExp(`^Strip ${strip}, value ${col}:`) });
const three: Home = { ...home(get), widgets: [0, 1, 2].map(() => ({ kind: "stats" as const, keys: ["cpu", "mem", "cpu_temp"] })) };
const two: Home = {
  ...home(get),
  widgets: [
    { kind: "stats", keys: ["cpu", "mem", "cpu_temp"] },
    { kind: "stats", keys: ["gpu", "mem", "gpu_mem"] },
  ],
};

/**
 * The keyboard's `clock.h12` as the service serves it (`settings.get` / `settings.set`, docs/contracts/clock/): the shared
 * mock answers other keys only, so the panel's two calls are answered here. `value` is what the keyboard holds.
 */
function keyboard(client: MockServiceClient, value: boolean | "unsupported" = false) {
  const state = { value };
  const sets: unknown[][] = [];
  const unsupported = () => ServiceError.rpc(-32001, "device error: clock.h12 (unknown key (4))", { device_code: 4, device_error: "unknown key", device_msg: "clock.h12" });
  vi.spyOn(client, "settingsGet").mockImplementation(async (key) => {
    if (state.value === "unsupported") throw unsupported();
    return { key, value: state.value };
  });
  vi.spyOn(client, "settingsSet").mockImplementation(async (key, v) => {
    sets.push([key, v]);
    if (state.value === "unsupported") throw unsupported();
    state.value = v as boolean;
  });
  return { state, sets };
}

/** Renders the panel with a clock-serving keyboard; `clock` and the options are the keyboard's and the service's. */
function panel(opts: MockOptions = {}, clock: boolean | "unsupported" = false, computer: string | null = "Studio Mac") {
  const r = renderWith(<HomePanel view="global" computer={computer} />, { homeState: home(get), ...opts });
  return { ...r, kb: keyboard(r.client, clock) };
}
const segment = (name: string) => screen.getByRole("radio", { name });

describe("Home screen panel: the Appearance slot", () => {
  it("contributes to the `appearance` slot at order 200 and reads the `home` topic", () => {
    expect(feature.panels?.map((p) => [p.slot, p.order, p.component])).toEqual([["appearance", 200, HomePanel]]);
    expect(feature.topics).toContain("home");
  });

  it("renders on the Appearance page after Theme and Wallpaper and before Media", async () => {
    resetAppearanceView();
    renderWith(<ThemeScreen />, {});
    await screen.findByRole("heading", { level: 2, name: "Home screen" });
    const heads = screen.getAllByRole("heading", { level: 2 }).map((h) => h.textContent);
    expect(heads.indexOf("Home screen")).toBeGreaterThan(heads.indexOf("Wallpaper"));
    expect(heads.indexOf("Home screen")).toBeLessThan(heads.indexOf("Media"));
  });

  it("shows the head with the fixed '<Computer> only' note and its per-computer tooltip", async () => {
    panel();
    expect(await screen.findByRole("heading", { level: 2, name: "Home screen" })).toBeInTheDocument();
    const pill = screen.getByText("Studio Mac only").closest("span[tabindex]")!;
    expect(pill).toHaveAccessibleDescription("Home screen settings are per computer, except 12 or 24 hour time.");
  });

  it("says 'This computer only' when the name is unknown, and asks profile.get's name when the page gives none", async () => {
    const { client } = panel({}, false, null);
    // The mock profile's name arrives through homeComputerName.
    expect(await screen.findByText("Studio Mac only")).toBeInTheDocument();
    expect(client.callsOf("homeComputerName")).toHaveLength(1);
  });

  it("falls back to 'This computer only' when profile.get fails", async () => {
    const r = renderWith(<HomePanel view="global" computer={null} />, { homeState: home(get) });
    keyboard(r.client);
    r.client.fail("profileGet", ServiceError.rpc(-32603, "x"));
    expect(await screen.findByText("This computer only")).toBeInTheDocument();
  });

  it("shows the rows in the design's order: Clock, Media on Home, Stats strips", async () => {
    panel();
    await screen.findByText("Stats strips");
    const labels = ["Clock", "Media on Home", "Stats strips"].map((t) => screen.getByText(t));
    for (let i = 1; i < labels.length; i++) {
      expect(labels[i - 1]!.compareDocumentPosition(labels[i]!) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    }
  });
});

describe("Home screen panel: Media on Home", () => {
  it("shows the switch on with its caption (ipc_home_get.json), and off with the other (ipc_home_set_media_off.json)", async () => {
    panel();
    const sw = await screen.findByRole("switch", { name: "Media on Home" });
    expect(sw).toBeChecked();
    expect(sw).toHaveAccessibleDescription("What plays on this computer shows on Home. Track titles go only to the keyboard.");
    panel({ homeState: home(mediaOff) });
    await waitFor(() => expect(screen.getAllByRole("switch", { name: "Media on Home" })).toHaveLength(2));
    expect(screen.getAllByRole("switch", { name: "Media on Home" })[1]).not.toBeChecked();
    expect(screen.getByText("Nothing about media is read or sent.")).toBeInTheDocument();
  });

  it("sends home.set {media} and changes the caption at once", async () => {
    const user = userEvent.setup();
    const { client } = panel();
    await user.click(await screen.findByRole("switch", { name: "Media on Home" }));
    expect(client.callsOf("homeSet")).toEqual([[mediaOff.params]]);
    expect(screen.getByText("Nothing about media is read or sent.")).toBeInTheDocument();
    expect(screen.getByRole("switch", { name: "Media on Home" })).not.toBeChecked();
  });

  it("goes back to the stored value and toasts when home.set fails (-32004)", async () => {
    const user = userEvent.setup();
    const { client } = panel();
    client.fail("homeSet", ServiceError.rpc(-32004, "could not write"));
    await user.click(await screen.findByRole("switch", { name: "Media on Home" }));
    await waitFor(() => expect(screen.getByRole("switch", { name: "Media on Home" })).toBeChecked());
    expect((await screen.findByRole("alert")).textContent).toMatch(/^Could not save Home screen: /);
  });
});

describe("Home screen panel: Clock (the keyboard's clock.h12, not home.set)", () => {
  it("reads settings.get clock.h12 and marks 24-hour (false) or 12-hour (true), with the pill and the note", async () => {
    const { client } = panel({}, false);
    await waitFor(() => expect(segment("24-hour")).toBeChecked());
    expect(vi.mocked(client.settingsGet).mock.calls).toEqual([["clock.h12"]]);
    expect(screen.getByText("This keyboard")).toBeInTheDocument();
    expect(screen.getByText("Kept on the keyboard, the same with every computer.", { selector: "span" })).toBeInTheDocument();
    expect(screen.getByRole("radiogroup", { name: "Clock" })).toBeInTheDocument();
  });

  it("marks 12-hour when the keyboard holds true", async () => {
    panel({}, true);
    await waitFor(() => expect(segment("12-hour")).toBeChecked());
  });

  it("sends settings.set {key: clock.h12, value} and never home.set", async () => {
    const user = userEvent.setup();
    const { client, kb } = panel({}, false);
    await waitFor(() => expect(segment("24-hour")).toBeChecked());
    await user.click(segment("12-hour"));
    expect(kb.sets).toEqual([["clock.h12", true]]);
    expect(segment("12-hour")).toBeChecked();
    await user.click(segment("24-hour"));
    expect(kb.sets).toEqual([["clock.h12", true], ["clock.h12", false]]);
    expect(client.callsOf("homeSet")).toEqual([]);
  });

  it("returns to the keyboard's value and toasts 'Could not save Home screen' when the write fails", async () => {
    const user = userEvent.setup();
    const { client } = panel({}, false);
    await waitFor(() => expect(segment("24-hour")).toBeChecked());
    (client.settingsSet as ReturnType<typeof vi.fn>).mockRejectedValueOnce(ServiceError.rpc(-32001, "x", { device_code: 2, device_msg: "bad payload" }));
    await user.click(segment("12-hour"));
    await waitFor(() => expect(segment("24-hour")).toBeChecked());
    expect((await screen.findByRole("alert")).textContent).toBe("Could not save Home screen: The keyboard refused the request: bad payload.");
  });

  it("follows a change made on the keyboard (the settings_device notification) in place, without a reload", async () => {
    const { client } = panel({}, false);
    await waitFor(() => expect(segment("24-hour")).toBeChecked());
    act(() => client.notify("settings_device", clockNotification));
    await waitFor(() => expect(segment("12-hour")).toBeChecked());
    expect(vi.mocked(client.settingsGet)).toHaveBeenCalledTimes(1);
    act(() => client.notify("settings_device", { ...clockNotification, key: "brightness", value: false }));
    act(() => client.notify("settings_device", { ...clockNotification, value: false, outcome: "refused" }));
    expect(segment("12-hour")).toBeChecked();
  });

  it("without a keyboard: disabled row, the last value marked once read, and 'Connect the keyboard to change this.'", async () => {
    panel({ link: DEMO_WAITING_LINK });
    expect(await screen.findByText("Connect the keyboard to change this.")).toBeInTheDocument();
    expect(screen.queryByText("Kept on the keyboard, the same with every computer.", { selector: "span" })).toBeNull();
    expect(segment("24-hour")).toBeDisabled();
    expect(segment("12-hour")).toBeDisabled();
    expect(screen.getByText("This keyboard")).toBeInTheDocument();
  });

  it("a firmware without the setting: no segment marked, disabled, 'Not available yet'", async () => {
    panel({}, "unsupported");
    await waitFor(() => expect(segment("24-hour")).toHaveAttribute("aria-disabled", "true"));
    expect(segment("24-hour")).not.toBeChecked();
    expect(segment("12-hour")).not.toBeChecked();
    expect(segment("24-hour")).toHaveAccessibleDescription("Not available yet");
  });
});

describe("Home screen panel: strips", () => {
  it("shows one row of three selects with the Stats page's names (ipc_home_get.json)", async () => {
    panel();
    expect(await screen.findByRole("button", { name: "Strip 1, value 1: CPU" })).toBeInTheDocument();
    expect(select(1, 2)).toHaveTextContent("Memory");
    expect(select(1, 3)).toHaveTextContent("CPU temperature");
    expect(screen.getAllByRole("group", { name: /^Strip \d$/ })).toHaveLength(1);
  });

  it("lists the six keys by name, in stat_keys order, with the keyboard's label as the caption", async () => {
    const user = userEvent.setup();
    panel();
    await user.click(await screen.findByRole("button", { name: /^Strip 1, value 1:/ }));
    const list = screen.getByRole("listbox", { name: "Strip 1, value 1" });
    const options = within(list).getAllByRole("option");
    expect(options.map((o) => o.textContent)).toEqual(["CPUCPU", "GPU activeGPU", "MemoryMEM", "GPU memoryGPU MEM", "CPU temperatureTEMP", "GPU temperatureGPU TEMP"]);
    expect(options[0]).toHaveAttribute("aria-selected", "true");
  });

  it("a choice sends the whole list (ipc_home_set.json's shape)", async () => {
    const user = userEvent.setup();
    const { client } = panel({ homeState: two });
    await user.click(await screen.findByRole("button", { name: "Strip 2, value 3: GPU memory" }));
    await user.click(screen.getByRole("option", { name: /^GPU temperature/ }));
    expect(client.callsOf("homeSet")).toEqual([[{ widgets: [two.widgets[0], { kind: "stats", keys: ["gpu", "mem", "gpu_temp"] }] }]]);
    expect(await screen.findByRole("button", { name: "Strip 2, value 3: GPU temperature" })).toBeInTheDocument();
  });

  it("choosing the current value sends nothing", async () => {
    const user = userEvent.setup();
    const { client } = panel();
    await user.click(await screen.findByRole("button", { name: /^Strip 1, value 1:/ }));
    await user.click(screen.getByRole("option", { name: /^CPU\s*CPU$/ }));
    expect(client.callsOf("homeSet")).toEqual([]);
  });

  it("Add strip appends cpu, mem, cpu_temp and sends the whole list", async () => {
    const user = userEvent.setup();
    const { client } = panel({ homeState: home(getDefault) });
    await user.click(await screen.findByRole("button", { name: "Add strip" }));
    expect(client.callsOf("homeSet")).toEqual([[setFx.params]]);
    expect(await screen.findByRole("button", { name: "Strip 1, value 1: CPU" })).toBeInTheDocument();
  });

  it("Add strip is disabled at three strips, with the tooltip, and sends nothing", async () => {
    const user = userEvent.setup();
    const { client } = panel({ homeState: three });
    const add = await screen.findByRole("button", { name: "Add strip" });
    expect(add).toHaveAttribute("aria-disabled", "true");
    expect(add).toHaveAccessibleDescription("Home has room for three strips.");
    await user.click(add);
    expect(client.callsOf("homeSet")).toEqual([]);
    expect(screen.getAllByRole("group", { name: /^Strip \d$/ })).toHaveLength(3);
  });

  it("Move up, Move down and Remove send the whole list; the first strip cannot move up and the last cannot move down", async () => {
    const user = userEvent.setup();
    const { client } = panel({ homeState: two });
    await screen.findByRole("group", { name: "Strip 2" });
    const row = (n: number) => within(screen.getByRole("group", { name: `Strip ${n}` }));
    expect(row(1).getByRole("button", { name: "Move up" })).toBeDisabled();
    expect(row(2).getByRole("button", { name: "Move down" })).toBeDisabled();
    await user.click(row(2).getByRole("button", { name: "Move up" }));
    expect(client.callsOf("homeSet")[0]).toEqual([{ widgets: [two.widgets[1], two.widgets[0]] }]);
    await user.click(row(1).getByRole("button", { name: "Move down" }));
    expect(client.callsOf("homeSet")[1]).toEqual([{ widgets: [two.widgets[0], two.widgets[1]] }]);
    await user.click(row(1).getByRole("button", { name: "Remove" }));
    expect(client.callsOf("homeSet")[2]).toEqual([{ widgets: [two.widgets[1]] }]);
    await waitFor(() => expect(screen.getAllByRole("group", { name: /^Strip \d$/ })).toHaveLength(1));
  });

  it("shows the note with strips and none without; no rows without strips, but Add strip", async () => {
    panel({ homeState: home(getDefault) });
    await screen.findByRole("button", { name: "Add strip" });
    expect(screen.queryByText("While media plays, only the first strip shows.")).toBeNull();
    expect(screen.queryAllByRole("group", { name: /^Strip \d$/ })).toHaveLength(0);
    panel();
    expect(await screen.findByText("While media plays, only the first strip shows.")).toBeInTheDocument();
  });

  it("a -32602 with data.key marks that select, restores the stored list and toasts (ipc_home_set_error_key.json)", async () => {
    const user = userEvent.setup();
    const { client } = panel({ homeState: two });
    client.fail("homeSet", ServiceError.rpc(errorKey.error.code, errorKey.error.message, { key: "widgets[1].keys[2]" }));
    await user.click(await screen.findByRole("button", { name: "Strip 2, value 3: GPU memory" }));
    await user.click(screen.getByRole("option", { name: /^CPU temperature/ }));
    const bad = await screen.findByRole("button", { name: "Strip 2, value 3: GPU memory" });
    expect(bad).toHaveAttribute("aria-invalid", "true");
    expect(select(2, 2)).not.toHaveAttribute("aria-invalid");
    expect(select(1, 3)).not.toHaveAttribute("aria-invalid");
    expect((await screen.findByRole("alert")).textContent).toMatch(/^Could not save Home screen: /);
    // The next edit clears the rim.
    await user.click(screen.getByRole("switch", { name: "Media on Home" }));
    await waitFor(() => expect(select(2, 3)).not.toHaveAttribute("aria-invalid"));
  });

  it("a refused count (ipc_home_set_error_count.json) restores the list and marks no select", async () => {
    const user = userEvent.setup();
    const { client } = panel({ homeState: two });
    client.fail("homeSet", ServiceError.rpc(errorCount.error.code, errorCount.error.message, errorCount.error.data));
    await user.click(await screen.findByRole("button", { name: "Add strip" }));
    await screen.findByRole("alert");
    expect(screen.getAllByRole("group", { name: /^Strip \d$/ })).toHaveLength(2);
    expect(document.querySelector('[aria-invalid="true"]')).toBeNull();
  });
});

describe("Home screen panel: notifications and the sound switches", () => {
  it("a `home` notification updates the panel without a reload (ipc_home_notification.json)", async () => {
    const { client } = panel({ homeState: home(getDefault) });
    await screen.findByRole("button", { name: "Add strip" });
    expect(screen.queryAllByRole("group", { name: /^Strip \d$/ })).toHaveLength(0);
    act(() => client.notify("home", notification));
    expect(await screen.findByRole("button", { name: "Strip 1, value 3: CPU temperature" })).toBeInTheDocument();
    act(() => client.notify("home", { ...notification, media: false, widgets: [] }));
    await waitFor(() => expect(screen.getByRole("switch", { name: "Media on Home" })).not.toBeChecked());
    expect(screen.queryAllByRole("group", { name: /^Strip \d$/ })).toHaveLength(0);
    expect(client.callsOf("homeGet")).toHaveLength(1);
  });

  it("ignores a notification that is not a Home", async () => {
    const { client } = panel();
    await screen.findByRole("button", { name: /^Strip 1, value 1:/ });
    act(() => client.notify("home", { nope: true }));
    act(() => client.notify("home", null));
    expect(select(1, 1)).toBeInTheDocument();
  });

  it("a notification that arrives before the first answer wins over it", async () => {
    const { client } = panel({ homeState: home(getDefault) });
    const release = client.hold("homeGet");
    act(() => client.notify("home", notification));
    release();
    expect(await screen.findByRole("button", { name: /^Strip 1, value 1:/ })).toBeInTheDocument();
  });

  it("is unchanged by the sound switches: no sound control here, and sound / sound_level change nothing in it", async () => {
    const { client, container } = panel();
    await screen.findByRole("button", { name: /^Strip 1, value 1:/ });
    expect(screen.getAllByRole("switch")).toHaveLength(1);
    expect(screen.queryByText(/sound/i)).toBeNull();
    const before = container.innerHTML;
    act(() => client.notify("home", { ...notification, sound: false, sound_level: false }));
    await wait();
    expect(container.innerHTML).toBe(before);
    // The panel's own writes never carry the switches (they are the Sound panel's).
    const user = userEvent.setup();
    await user.click(screen.getByRole("switch", { name: "Media on Home" }));
    expect(client.callsOf("homeSet")).toEqual([[{ media: false }]]);
  });
});

describe("Home screen panel: loading and failing", () => {
  it("shows 'Loading…' only after 300 ms", async () => {
    const r = renderWith(<HomePanel view="global" computer="Studio Mac" />, { homeState: home(get) });
    keyboard(r.client);
    const release = r.client.hold("homeGet");
    expect(screen.queryByText("Loading…")).toBeNull();
    expect(await screen.findByText("Loading…", {}, { timeout: 1000 })).toBeInTheDocument();
    release();
    await screen.findByText("Stats strips");
    expect(screen.queryByText("Loading…")).toBeNull();
  });

  it("shows the error with Retry when home.get fails, and loads on Retry", async () => {
    const user = userEvent.setup();
    const r = renderWith(<HomePanel view="global" computer="Studio Mac" />, { homeState: home(get) });
    keyboard(r.client);
    r.client.fail("homeGet", ServiceError.rpc(-32603, "boom"));
    expect((await screen.findByRole("alert")).textContent).toMatch(/^Could not load: /);
    await user.click(button("Retry"));
    expect(await screen.findByText("Stats strips")).toBeInTheDocument();
  });
});

describe("no colour literal in the feature", () => {
  it("src/features/home/** outside the tests uses tokens only", () => {
    const dir = __dirname;
    for (const f of readdirSync(dir).filter((n) => !/\.test\.tsx?$/.test(n))) {
      const text = readFileSync(join(dir, f), "utf8");
      expect(text, f).not.toMatch(/#[0-9a-fA-F]{3,8}\b|\brgba?\(|\bhsla?\(|\boklch\(|\bhwb\(/);
    }
  });
});
