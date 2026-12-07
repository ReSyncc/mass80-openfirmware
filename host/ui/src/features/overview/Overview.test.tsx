import { act, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import activityRecent from "../../../../../docs/contracts/gaps1/fixtures/ipc_activity_recent.json";
import devicesList from "../../../../../docs/contracts/gaps1/fixtures/ipc_devices_list.json";
import { ServiceError } from "../../service/errors";
import { MockServiceClient, type MockOptions } from "../../service/mockClient";
import type { DevicesList } from "../../service/types";
import { STATUS_POLL_MS } from "../../state/ServiceProvider";
import { flush } from "../../test/helpers";
import { DEMO_WAITING_LINK, renderWith } from "../../test/render";
import type { ActivityEntry } from "../activity/types";
import type { PowerState } from "../power/types";
import { Overview } from "./Overview";

const entries = activityRecent.result.entries as ActivityEntry[];
const ports = devicesList.result as unknown as DevicesList;
const kbd = (id: string, path: string) => ({ ...ports.ports[0]!, device_id: id, path });
const defaultPower = () => new MockServiceClient().powerState;

const render = async (opts: MockOptions = {}, client = new MockServiceClient(opts)) => {
  const r = renderWith(<Overview />, {}, client);
  await act(async () => {
    await flush(12);
  });
  return r;
};
const panel = (name: string) => screen.getByRole("region", { name });

describe("Overview: the page", () => {
  it("has the title, the description line and no Linked pill", async () => {
    await render();
    expect(screen.getByRole("heading", { level: 1, name: "Overview" })).toBeInTheDocument();
    expect(screen.getByText("The keyboard, the MASS80 service and what the screen shows right now.")).toBeInTheDocument();
    expect(screen.queryByText("Linked")).not.toBeInTheDocument();
    expect(screen.queryByText("Not linked")).not.toBeInTheDocument();
  });

  it("shows the four panels; the firmware status and the Clock fact are on the Device page, not here", async () => {
    await render();
    for (const name of ["Keyboard", "Service", "Showing now", "Recent"]) expect(panel(name)).toBeInTheDocument();
    expect(screen.queryByRole("heading", { name: "Firmware updates" })).not.toBeInTheDocument();
    expect(within(panel("Keyboard")).queryByRole("button", { name: /^More/ })).not.toBeInTheDocument();
    expect(within(panel("Keyboard")).queryByText("Clock")).not.toBeInTheDocument();
  });

  it("refreshes status periodically", async () => {
    vi.useFakeTimers();
    try {
      const { client } = renderWith(<Overview />);
      await flush();
      await act(async () => {
        await vi.advanceTimersByTimeAsync(STATUS_POLL_MS * 2 + 10);
      });
      expect(client.callsOf("status").length).toBeGreaterThanOrEqual(3);
    } finally {
      vi.useRealTimers();
    }
  });
});

describe("Overview: the Keyboard panel", () => {
  it("shows the facts of the linked keyboard", async () => {
    const client = new MockServiceClient();
    client.link = { ...client.link, device: { ...client.link.device!, device_id: "a1b2c3d4e5f6", fw: "m80fw", fw_ver: "0.4.1" } };
    await render({}, client);
    const k = within(panel("Keyboard"));
    expect(k.getByText("Connected")).toBeInTheDocument();
    expect(k.getByText("MASS 80")).toBeInTheDocument();
    expect(k.getByText("E5F6")).toBeInTheDocument(); // the last four hex digits, upper case
    expect(k.getByText("m80fw 0.4.1")).toBeInTheDocument();
    expect(k.getByText("13 min 56 s")).toBeInTheDocument(); // uptime 836835 ms
    expect(k.getByText("80%")).toBeInTheDocument();
  });

  it("gives the full id as the ID's tooltip", async () => {
    await render();
    expect(within(panel("Keyboard")).getByText("0001").closest("[tabindex]")).toHaveAccessibleDescription("5e1180000001");
  });

  it("shows this computer's name from profile.get", async () => {
    await render();
    expect(await within(panel("Keyboard")).findByText("Studio Mac")).toBeInTheDocument();
  });

  it("storage: used and total from sd_total and sd_free, a 24-segment bar rounded to whole segments", async () => {
    await render();
    const bar = within(panel("Keyboard")).getByRole("meter", { name: "SD card used" });
    expect(bar).toHaveAttribute("value", String(Math.round(0.25 * 24) / 24)); // 2 of 8 GiB used
    expect(panel("Keyboard")).toHaveTextContent("2.1 of 8.6 GB"); // decimal: 2 GiB = 2.15 GB, 8 GiB = 8.59 GB
  });

  it("storage almost full (under 5 % free) adds the words", async () => {
    const client = new MockServiceClient();
    client.link = { ...client.link, device: { ...client.link.device!, status: { ...client.link.device!.status!, sd_total: 1000, sd_free: 40 } } };
    await render({}, client);
    expect(panel("Keyboard")).toHaveTextContent("almost full");
  });

  it("no SD card: 'No card'", async () => {
    const client = new MockServiceClient();
    client.link = { ...client.link, device: { ...client.link.device!, status: { ...client.link.device!.status!, sd_total: 0, sd_free: 0 } } };
    await render({}, client);
    expect(panel("Keyboard")).toHaveTextContent("No card");
  });

  it("a device that did not answer INFO: dashes with the tooltip", async () => {
    const client = new MockServiceClient();
    client.link = { ...client.link, device: { ...client.link.device!, status: null } };
    await render({}, client);
    const k = within(panel("Keyboard"));
    expect(k.getAllByText("—").length).toBeGreaterThanOrEqual(3);
    expect(k.getAllByText("—")[0]!.closest("[tabindex]")).toHaveAccessibleDescription("The keyboard did not report this.");
  });
});

describe("Overview: Showing now", () => {
  it("shows the state line, the sentence from the policy, Since, Showing and Brightness", async () => {
    await render();
    const p = within(panel("Showing now"));
    expect(p.getByText("On: you are active")).toBeInTheDocument();
    expect(p.getByText(/The screen dims after 2 min without activity and turns off after 5 min\./)).toBeInTheDocument();
    expect(p.getByText("Since")).toBeInTheDocument();
    expect(p.getByText("Showing")).toBeInTheDocument();
    expect(p.getByText("Home")).toBeInTheDocument(); // link.device.page
    expect(p.getByText("80%")).toBeInTheDocument();
  });

  it("hides the Showing row while the page is absent", async () => {
    const client = new MockServiceClient();
    const { page: _page, ...device } = client.link.device!;
    void _page;
    client.link = { ...client.link, device };
    await render({}, client);
    expect(within(panel("Showing now")).queryByText("Showing")).not.toBeInTheDocument();
  });

  it("names another page with a capital first letter, and follows link events", async () => {
    const { client } = await render();
    await act(async () => client.emit({ type: "link", link: { ...client.link, device: { ...client.link.device!, page: "stats" } } }));
    expect(within(panel("Showing now")).getByText("Stats")).toBeInTheDocument();
  });

  it("Sleep now sends the sleep override", async () => {
    const { client } = await render();
    await userEvent.click(within(panel("Showing now")).getByRole("button", { name: "Sleep now" }));
    expect(client.callsOf("powerOverride")).toEqual([["sleep"]]);
  });

  it("Keep awake for 1 hour sends the awake override for 3600 s, then the panel shows the override", async () => {
    const { client } = await render();
    await userEvent.click(within(panel("Showing now")).getByRole("button", { name: "Keep awake for 1 hour" }));
    expect(client.callsOf("powerOverride")).toEqual([["awake", 3600]]);
    expect(await within(panel("Showing now")).findByRole("button", { name: "Cancel" })).toBeInTheDocument();
  });

  it("while an override runs: the sentence counts down and one Cancel button replaces the two", async () => {
    const powerState: PowerState = { ...defaultPower(), override: { mode: "awake", until_ms: Date.now() + 25 * 60_000 - 5_000 } };
    const client = new MockServiceClient({ powerState });
    await render({}, client);
    const p = within(panel("Showing now"));
    expect(p.getByText(/Kept awake for another/)).toBeInTheDocument();
    expect(p.getByText("25 min").className).toMatch(/mono/i);
    expect(p.queryByRole("button", { name: "Sleep now" })).not.toBeInTheDocument();
    await userEvent.click(p.getByRole("button", { name: "Cancel" }));
    expect(client.callsOf("powerOverride")).toEqual([["none"]]);
  });

  it("a sleep override and one with no end have their sentences", async () => {
    const a = await render({}, new MockServiceClient({ powerState: { ...defaultPower(), override: { mode: "sleep", until_ms: null } } }));
    expect(within(panel("Showing now")).getByText("Asleep until the next touch or activity.")).toBeInTheDocument();
    a.unmount();
    await render({}, new MockServiceClient({ powerState: { ...defaultPower(), override: { mode: "awake", until_ms: null } } }));
    expect(within(panel("Showing now")).getByText("Kept awake until you cancel.")).toBeInTheDocument();
  });

  it.each([
    [{ state: "dim", why: "timer" }, "Dimmed: no activity", "It turns off after 5 min without activity."],
    [{ state: "off", why: "host_locked" }, "Off: the computer is locked", "A touch or activity on the computer wakes it."],
    [{ state: "ambient", why: "static_watchdog" }, "Ambient clock", "The dim clock moves every 30 seconds to protect the screen."],
    [{ state: "on", why: "touch" }, "On: the screen was touched", null],
    [{ state: "on", why: "boot" }, "On", null],
  ])("display %j reads '%s'", async (display, line, sentence) => {
    const powerState = { ...defaultPower(), display: { ...display, since_ms: Date.now() - 60_000 } } as PowerState;
    await render({}, new MockServiceClient({ powerState }));
    const p = within(panel("Showing now"));
    expect(p.getByText(line)).toBeInTheDocument();
    if (sentence) expect(p.getByText(sentence)).toBeInTheDocument();
  });

  it("with the always-on clock the on-sentence ends 'shows the clock after'", async () => {
    const base = defaultPower();
    await render({}, new MockServiceClient({ powerState: { ...base, policy: { ...base.policy, always_on_clock: true } } }));
    expect(within(panel("Showing now")).getByText(/and shows the clock after 5 min\./)).toBeInTheDocument();
  });

  it("power unavailable: 'Screen state not reported' and both buttons disabled", async () => {
    const client = new MockServiceClient();
    client.fail("powerGet", ServiceError.rpc(-32601, "method not found"));
    await render({}, client);
    const p = within(panel("Showing now"));
    expect(p.getByText("Screen state not reported")).toBeInTheDocument();
    expect(p.getByRole("button", { name: "Sleep now" })).toBeDisabled();
    expect(p.getByRole("button", { name: "Keep awake for 1 hour" })).toBeDisabled();
  });

  it("a refused override is a toast 'Sleep now failed: <reason>'", async () => {
    const client = new MockServiceClient();
    await render({}, client);
    client.fail("powerOverride", ServiceError.rpc(-32002, "x"));
    await userEvent.click(within(panel("Showing now")).getByRole("button", { name: "Sleep now" }));
    expect(await screen.findByText(/^Sleep now failed: the keyboard did not answer in time/)).toBeInTheDocument();
  });

  it("'Display & Sleep' opens the Display & Sleep page", async () => {
    await render();
    await userEvent.click(within(panel("Showing now")).getByRole("button", { name: "Display & Sleep" }));
    expect(window.location.hash).toBe("#/sleep");
  });

  it("draws Home in the preview", async () => {
    await render();
    expect(within(panel("Showing now")).getByRole("img", { name: "Keyboard screen preview: Home" })).toBeInTheDocument();
  });

  it("with no link (safe mode) the preview is its placeholder, not a Home with the time", async () => {
    await render({ link: DEMO_WAITING_LINK, devices: { ...ports, ports: [ports.ports[2]!] } });
    const preview = within(panel("Showing now")).getByRole("img", { name: "Keyboard screen preview: not available" });
    expect(preview).toBeEmptyDOMElement();
    expect(within(panel("Showing now")).queryByRole("img", { name: /: Home/ })).not.toBeInTheDocument();
  });
});

describe("Overview: Recent", () => {
  const withActivity = () => new MockServiceClient({ activity: entries });

  it("asks for the newest five and words each kind", async () => {
    const client = withActivity();
    await render({}, client);
    expect(client.callsOf("activityRecent")[0]).toEqual([{ limit: 5 }]);
    const r = within(panel("Recent"));
    expect(r.getAllByRole("listitem")).toHaveLength(5);
    expect(r.getByText("Brightness set on the keyboard")).toBeInTheDocument(); // keyboard_setting: its title
    expect(r.getByText("55%")).toBeInTheDocument();
    expect(r.getByText("desk.jpg received")).toBeInTheDocument(); // transfer
    expect(r.getByText("2.4 MB into /wallpapers")).toBeInTheDocument();
    expect(r.getByText("Screen woke")).toBeInTheDocument(); // display: the why sentence
    expect(r.getByText("The screen was touched")).toBeInTheDocument();
    expect(r.getByText("Keyboard connected")).toBeInTheDocument(); // link
    expect(r.getByText("USB · m80fw 0.1.0")).toBeInTheDocument();
  });

  it("profile_sync: 'Synced with <computer>' and the sections in words", async () => {
    await render({}, withActivity());
    const r = within(panel("Recent"));
    expect(await r.findByText("Synced with Studio Mac")).toBeInTheDocument();
    expect(r.getByText("Stats and theme")).toBeInTheDocument();
  });

  it("merges `activity` notifications by id, newest first, five at most", async () => {
    const client = withActivity();
    await render({}, client);
    const entry: ActivityEntry = {
      id: 58,
      t_ms: Date.now(),
      kind: "problem",
      title: "Another program is using the keyboard’s port",
      detail: "The port is open elsewhere.",
      data: { event: "set", id: "link.port_busy", severity: "error", feature: "link" },
    };
    await act(async () => client.addActivity(entry));
    await act(async () => client.addActivity(entry)); // the same id twice: one row
    const items = within(panel("Recent")).getAllByRole("listitem");
    expect(items).toHaveLength(5);
    expect(items[0]).toHaveTextContent("Another program is using the keyboard’s port");
    expect(items[0]).toHaveTextContent("The port is open elsewhere");
    expect(items[0]!.textContent).not.toContain("elsewhere."); // a service full stop is dropped (overview.md)
    expect(within(panel("Recent")).queryByText("Keyboard connected")).not.toBeInTheDocument(); // the oldest left
  });

  it("empty: 'Nothing has happened yet.'", async () => {
    await render();
    expect(within(panel("Recent")).getByText("Nothing has happened yet.")).toBeInTheDocument();
  });

  it("an error: the panel's line with 'Try again'", async () => {
    const client = withActivity();
    client.fail("activityRecent", ServiceError.rpc(-32602, "limit"));
    await render({}, client);
    expect(within(panel("Recent")).getByRole("alert")).toHaveTextContent("Could not load recent activity:");
    await userEvent.click(within(panel("Recent")).getByRole("button", { name: "Try again" }));
    await act(async () => {
      await flush();
    });
    expect(within(panel("Recent")).getAllByRole("listitem")).toHaveLength(5);
  });

  it("'Activity' opens Quick Actions with its Activity panel open", async () => {
    await render();
    await userEvent.click(within(panel("Recent")).getByRole("button", { name: "Activity" }));
    expect(window.location.hash).toBe("#/deck?panel=activity");
  });
});

describe("Overview: no keyboard", () => {
  it("the whole body is the no-keyboard state under the header", async () => {
    await render({ link: DEMO_WAITING_LINK });
    expect(screen.getByRole("heading", { level: 1, name: "Overview" })).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "No keyboard found" })).toBeInTheDocument();
    expect(screen.queryByRole("region", { name: "Keyboard" })).not.toBeInTheDocument();
    expect(screen.getByText("Plug the keyboard in with a USB cable that carries data. Some cables only charge.")).toBeInTheDocument();
    expect(screen.getByText(/Looking for the keyboard on USB · next try in 1 s \(attempt 3\)/)).toBeInTheDocument();
    expect(screen.getByText("Last try: no USB serial device with VID:PID 303a:4001")).toBeInTheDocument();
  });

  it("with the chip's own port and no keyboard port: the safe-mode banner replaces the Keyboard panel", async () => {
    await render({ link: DEMO_WAITING_LINK, devices: { ...ports, ports: [ports.ports[2]!] } });
    expect(screen.getByRole("region", { name: "The keyboard is in safe mode" })).toBeInTheDocument();
    expect(screen.queryByRole("region", { name: "Keyboard" })).not.toBeInTheDocument();
    expect(panel("Service")).toBeInTheDocument();
    // the other panels in their no-keyboard forms
    expect(within(panel("Showing now")).getByText("Not connected")).toBeInTheDocument();
    expect(within(panel("Showing now")).getByRole("button", { name: "Sleep now" })).toBeDisabled();
    expect(screen.queryByRole("heading", { name: "No keyboard found" })).not.toBeInTheDocument();
    // way 2 points at the Device page, which has the Restore panel (banner.md)
    expect(screen.getByText("Tap Flash mode on the keyboard, then use a flashing tool. See Restore the original firmware on the Device page.")).toBeInTheDocument();
  });

  it("a keyboard port beside the chip's port is not safe mode", async () => {
    await render({ link: DEMO_WAITING_LINK, devices: { ...ports, ports: [ports.ports[0]!, ports.ports[2]!] } });
    expect(screen.getByRole("heading", { name: "No keyboard found" })).toBeInTheDocument();
  });

  it("reacts to link events (the keyboard unplugged)", async () => {
    const { client } = await render();
    await act(async () => client.emit({ type: "link", link: DEMO_WAITING_LINK }));
    expect(await screen.findByRole("heading", { name: "No keyboard found" })).toBeInTheDocument();
    expect(screen.queryByRole("region", { name: "Keyboard" })).not.toBeInTheDocument();
  });
});

describe("Overview: the no-keyboard port list", () => {
  const renderPorts = async (devices: DevicesList, client = new MockServiceClient({ link: DEMO_WAITING_LINK, devices })) => {
    await render({}, client);
    await userEvent.click(screen.getByRole("button", { name: "Check USB ports" }));
    return { client };
  };
  const list = () => screen.findByRole("list", { name: "Serial ports" });

  it("labels each port by role with the keyboard's short id, and the filter line under the list", async () => {
    await renderPorts(ports);
    const rows = within(await list()).getAllByRole("listitem");
    expect(rows).toHaveLength(4);
    expect(rows[0]).toHaveTextContent("/dev/cu.usbmodem1101");
    expect(rows[0]).toHaveTextContent("MASS80 keyboard · ID E5F6");
    expect(rows[2]).toHaveTextContent("Keyboard in safe mode or flash mode · USB JTAG/serial debug unit");
    expect(rows[3]).toHaveTextContent("Other device");
    expect(screen.getByText("Looking for USB ID 303a:4001 named “MASS80 Screen (m80fw)”.")).toBeInTheDocument();
  });

  it("two keyboards: 'In use' on the selected one, 'Use this one' on the other → devices.select, then read again", async () => {
    const { client } = await renderPorts(ports);
    const rows = within(await list()).getAllByRole("listitem");
    expect(within(rows[0]!).getByText("In use")).toBeInTheDocument();
    expect(within(rows[0]!).queryByRole("button")).not.toBeInTheDocument();
    await userEvent.click(within(rows[1]!).getByRole("button", { name: "Use this one" }));
    expect(client.callsOf("devicesSelect")).toEqual([["0a0b0c0d0e0f"]]);
    // the list is read again and "In use" moves to the other row
    const after = within(await list()).getAllByRole("listitem");
    expect(within(after[1]!).getByText("In use")).toBeInTheDocument();
    expect(within(after[0]!).getByRole("button", { name: "Use this one" })).toBeInTheDocument();
  });

  it("with no choice made every keyboard row offers 'Use this one'", async () => {
    await renderPorts({ ...ports, selected: null });
    await list();
    expect(screen.getAllByRole("button", { name: "Use this one" })).toHaveLength(2);
  });

  it("one keyboard: no end slot", async () => {
    await renderPorts({ ...ports, ports: [ports.ports[0]!, ports.ports[3]!] });
    await list();
    expect(screen.queryByText("In use")).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Use this one" })).not.toBeInTheDocument();
  });

  it("a fixed endpoint: no buttons", async () => {
    await renderPorts({ ...ports, endpoint: "tcp://127.0.0.1:7880", ports: [kbd("a1b2c3d4e5f6", "/a"), kbd("0a0b0c0d0e0f", "/b")] });
    await list();
    expect(screen.queryByRole("button", { name: "Use this one" })).not.toBeInTheDocument();
  });

  it("choosing reads 'Choosing…' and is disabled until the call answers; a failure is a toast", async () => {
    const { client } = await renderPorts(ports);
    await list();
    const release = client.hold("devicesSelect");
    client.fail("devicesSelect", ServiceError.rpc(-32602, "the link endpoint is fixed", { key: "device_id", reason: "endpoint" }));
    await userEvent.click(screen.getByRole("button", { name: "Use this one" }));
    expect(await screen.findByRole("button", { name: "Choosing…" })).toBeDisabled();
    await act(async () => release());
    expect(await screen.findByText(/^Could not choose the keyboard:/)).toBeInTheDocument();
  });

  it("no ports: 'No serial ports found.'", async () => {
    await renderPorts({ ...ports, ports: [] });
    expect(await screen.findByText("No serial ports found.")).toBeInTheDocument();
  });

  it("reports a failing port check", async () => {
    const client = new MockServiceClient({ link: DEMO_WAITING_LINK });
    await render({}, client);
    client.fail("devicesList", ServiceError.rpc(-32004, "enumeration failed"));
    await userEvent.click(screen.getByRole("button", { name: "Check USB ports" }));
    expect(await screen.findByRole("alert")).toHaveTextContent(/^Could not list USB ports: /);
  });
});
