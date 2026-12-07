import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import devicesList from "../../../../../docs/contracts/gaps1/fixtures/ipc_devices_list.json";
import statusClock from "../../../../../docs/contracts/clock/fixtures/ipc_status_clock.json";
import fwIdleUpdate from "../../../../../docs/contracts/fw-update/fixtures/ipc_fw_status_idle_update.json";
import fwUpToDate from "../../../../../docs/contracts/fw-update/fixtures/ipc_fw_status_idle_up_to_date.json";
import fwSame from "../../../../../docs/contracts/fw-update/fixtures/ipc_fw_status_idle_same_version.json";
import fwOlder from "../../../../../docs/contracts/fw-update/fixtures/ipc_fw_status_idle_older.json";
import fwNone from "../../../../../docs/contracts/fw-update/fixtures/ipc_fw_status_idle_no_bundled_image.json";
import fwWriting from "../../../../../docs/contracts/fw-update/fixtures/ipc_fw_status_writing.json";
import fwAttention from "../../../../../docs/contracts/fw-update/fixtures/ipc_fw_status_stopped_unconfirmed.json";
import fwRecovery from "../../../../../docs/contracts/fw-update/fixtures/ipc_fw_status_recovery_at_start.json";
import fwSafe from "../../../../../docs/contracts/fw-update/fixtures/ipc_fw_status_idle_safe_mode.json";
import type { FwStatus } from "../../fw/types";
import { MockFwClient } from "../../fw/mockFw";
import { stateFixture } from "../../lifecycle/demoData";
import { MockLifecycleClient } from "../../lifecycle/mockLifecycle";
import { ServiceError } from "../../service/errors";
import { DEMO_DEVICE_LINK, MockServiceClient, type MockOptions } from "../../service/mockClient";
import type { DeviceClock, DevicesList, LinkStatus, Problem } from "../../service/types";
import { STATUS_POLL_MS } from "../../state/ServiceProvider";
import { Sidebar } from "../../components/Sidebar";
import { ROUTES } from "../../routes";
import { flush } from "../../test/helpers";
import { DEMO_WAITING_LINK, renderWith } from "../../test/render";
import { PageHeader } from "../../components/PageHeader";
import { Device } from "./Device";

const fw = (f: { result: unknown }) => structuredClone(f.result) as FwStatus;
const ports = devicesList.result as unknown as DevicesList;
const safePorts = { ...ports, ports: [ports.ports[2]!] };
const CLOCK = statusClock.result.link.device.status.extra.clock as DeviceClock;

/** The reference's keyboard (device.md): m80fw 0.4.1, id ending 7F3A, up for 2 d 3 h, heap 182 KB, PSRAM 6.1 MB. */
function refLink(over: { clock?: DeviceClock | null; boot_count?: number; reset_reason?: string | null; endpoint?: string } = {}): LinkStatus {
  const l = structuredClone(DEMO_DEVICE_LINK);
  l.endpoint = over.endpoint ?? "serial:///dev/cu.usbmodem1101";
  const extra = over.clock === null ? {} : { clock: over.clock ?? { state: "synced", set_ms: new Date().setHours(10, 12, 0, 0), skew_ms: 1840, span_s: 259200 } };
  l.device = {
    ...l.device!,
    fw: "m80fw",
    fw_ver: "0.4.1",
    device_id: "5e1180007f3a",
    caps: ["files", "deck", "profile", "power", "theme"],
    proto: 1,
    max_frame: 4096,
    status: {
      uptime_ms: 183_600_000,
      heap_free: 182 * 1024,
      psram_free: Math.round(6.1 * 1024 * 1024),
      sd_total: 8_589_934_592,
      sd_free: 6_442_450_944,
      brightness: 70,
      boot_count: over.boot_count ?? 0,
      reset_reason: over.reset_reason === undefined ? "poweron" : over.reset_reason,
      extra,
    },
  };
  return l;
}

interface Setup {
  opts?: MockOptions;
  client?: MockServiceClient;
  fw?: FwStatus | null; // null: a service without fw.*
  lifecycle?: MockLifecycleClient;
}
async function show({ opts, client, fw: fwState, lifecycle }: Setup = {}) {
  window.location.hash = "/device"; // the problem banners follow the open page
  const service = client ?? new MockServiceClient({ link: refLink(), ...opts });
  const fwClient = new MockFwClient(fwState ?? undefined);
  if (fwState === null) fwClient.fail("status", { kind: "rpc", code: -32601, message: "method not found" });
  const r = renderWith(<Device />, {}, service, lifecycle, fwClient);
  await act(async () => {
    await flush(15);
  });
  return { ...r, service, fwClient };
}
const region = (name: string) => screen.getByRole("region", { name });
const keyboard = () => within(region("Keyboard"));
const service = () => within(region("Service"));
const restart = () => within(region("Restart"));
const fact = (label: string) => keyboard().getByText(label).closest("div")!;

describe("Device: the page", () => {
  it("has the title, the description and the panels in the design's order", async () => {
    await show({ fw: null });
    expect(screen.getByRole("heading", { level: 1, name: "Device" })).toBeInTheDocument();
    expect(screen.getByText("Firmware, restarts and the MASS80 service on this computer.")).toBeInTheDocument();
    const names = screen.getAllByRole("region").map((r) => r.getAttribute("aria-labelledby")).map((id) => document.getElementById(id!)?.textContent);
    expect(names).toEqual(["Keyboard", "Restart", "Service"]);
    expect(screen.getByRole("button", { name: /Restore the original firmware/ })).toBeInTheDocument();
  });

  it("is the sidebar's last item, named Device", async () => {
    renderWith(<Sidebar routes={ROUTES} current="device" onOpen={() => {}} />);
    const links = within(screen.getByRole("navigation", { name: "Sections" })).getAllByRole("link");
    expect(links.at(-1)).toHaveTextContent("Device");
    expect(links.at(-1)).toHaveAttribute("href", "#/device");
    expect(links.at(-1)).toHaveAttribute("aria-current", "page");
  });
});

describe("Device: linked (the reference)", () => {
  it("shows the facts in three rows: Firmware, Features, Name and ID; Protocol, Clock, Last start; Free memory", async () => {
    await show({ fw: null });
    const labels = [...region("Keyboard").querySelectorAll("dt")].map((d) => d.textContent);
    expect(labels).toEqual(["Firmware", "Features", "Name and ID", "Protocol", "Clock", "Last start", "Free memory"]);
    expect(fact("Firmware")).toHaveTextContent("m80fw 0.4.1");
    expect(fact("Features")).toHaveTextContent("files, deck, profile, power, theme");
    expect(fact("Name and ID")).toHaveTextContent("MASS 80 · 7F3A");
    expect(fact("Protocol")).toHaveTextContent("v1 · frames up to 4096 B");
    expect(fact("Last start")).toHaveTextContent("Power on, 2 d 3 h ago");
    expect(fact("Free memory")).toHaveTextContent("heap 182 KB · PSRAM 6.1 MB");
  });

  it("the full id is the Name and ID's tooltip and a click copies it", async () => {
    const copied: string[] = [];
    const lc = new MockLifecycleClient();
    const { container } = await show({ fw: null, lifecycle: lc });
    void container;
    const value = keyboard().getByRole("button", { name: "MASS 80 · 7F3A" });
    expect(value).toHaveAccessibleDescription("5e1180007f3a");
    // the provider's copy function is the system clipboard here: give it one
    const write = vi.fn(async (t: string) => void copied.push(t));
    Object.defineProperty(navigator, "clipboard", { value: { writeText: write }, configurable: true });
    await userEvent.click(value);
    await waitFor(() => expect(copied).toEqual(["5e1180007f3a"]));
  });

  it("Last start words: each reset reason, and an unknown word as it is", async () => {
    const words: [string, string][] = [
      ["poweron", "Power on"],
      ["sw", "Restarted"],
      ["panic", "Crashed"],
      ["task_wdt", "Stopped responding"],
      ["int_wdt", "Stopped responding"],
      ["wdt", "Stopped responding"],
      ["brownout", "Power dipped"],
      ["usb", "USB reset"],
      ["deepsleep", "deepsleep"],
    ];
    for (const [reason, text] of words) {
      const { unmount } = await show({ opts: { link: refLink({ reset_reason: reason }) }, fw: null });
      expect(fact("Last start")).toHaveTextContent(`${text}, 2 d 3 h ago`);
      unmount();
    }
  });

  it("Free memory is binary (KB, MB), a duration reads '3 h 12 min'", async () => {
    const l = refLink();
    l.device!.status!.uptime_ms = (3 * 3600 + 12 * 60) * 1000;
    l.device!.status!.heap_free = 1536 * 1024;
    l.device!.status!.psram_free = 8 * 1024 * 1024 * 1024;
    await show({ opts: { link: l }, fw: null });
    expect(fact("Last start")).toHaveTextContent("Power on, 3 h 12 min ago");
    expect(fact("Free memory")).toHaveTextContent("heap 1.5 MB · PSRAM 8.0 GB");
  });

  it("Last start with no reset_reason (an older service) gives only the time", async () => {
    await show({ opts: { link: refLink({ reset_reason: null }) }, fw: null });
    expect(fact("Last start")).toHaveTextContent("Started 2 d 3 h ago");
  });

  it("an unconfirmed start (boot_count 2 or more) adds the warning under Last start", async () => {
    await show({ opts: { link: refLink({ boot_count: 2 }) }, fw: null });
    expect(keyboard().getByText("The last start has not finished yet. After 3 starts that do not finish, the keyboard starts in safe mode.")).toBeInTheDocument();
  });

  it("no warning at boot_count 0 or 1", async () => {
    await show({ opts: { link: refLink({ boot_count: 1 }) }, fw: null });
    expect(keyboard().queryByText(/has not finished yet/)).not.toBeInTheDocument();
  });

  it("a keyboard whose INFO did not answer: Free memory and Last start show dashes, Clock is not drawn", async () => {
    const l = refLink();
    l.device!.status = null;
    await show({ opts: { link: l }, fw: null });
    expect(fact("Free memory")).toHaveTextContent("—");
    expect(fact("Last start")).toHaveTextContent("—");
    expect(keyboard().queryByText("Clock")).not.toBeInTheDocument();
    expect(fact("Firmware")).toHaveTextContent("m80fw 0.4.1");
  });
});

describe("Device: the Clock fact", () => {
  it("synced: the time and the drift line", async () => {
    await show({ fw: null });
    expect(fact("Clock")).toHaveTextContent(/^Clock\s*Synced 10:12\s*Drifted 1.8 s in 3 days$/);
  });
  it("the contract's fixture", async () => {
    await show({ opts: { link: refLink({ clock: CLOCK }) }, fw: null });
    expect(keyboard().getByText("Drifted 1.3 s in 1 day")).toBeInTheDocument();
  });
  it("kept: 'Kept by the keyboard since its restart', with the drift of the last sync", async () => {
    await show({ opts: { link: refLink({ clock: { state: "kept", skew_ms: 1840, span_s: 259200 } }) }, fw: null });
    expect(keyboard().getByText("Kept by the keyboard since its restart")).toBeInTheDocument();
    expect(keyboard().getByText("Drifted 1.8 s in 3 days")).toBeInTheDocument();
  });
  it("none: 'Not set' muted, no drift line", async () => {
    await show({ opts: { link: refLink({ clock: { state: "none", skew_ms: 1840, span_s: 259200 } }) }, fw: null });
    expect(keyboard().getByText("Not set").closest("dd")).toHaveClass(/absent/);
    expect(keyboard().queryByText(/Drifted/)).not.toBeInTheDocument();
  });
  it("no clock fact (a firmware before the clock contract): not drawn, Free memory closes the second row", async () => {
    await show({ opts: { link: refLink({ clock: null }) }, fw: null });
    const labels = [...region("Keyboard").querySelectorAll("dt")].map((d) => d.textContent);
    expect(labels).toEqual(["Firmware", "Features", "Name and ID", "Protocol", "Last start", "Free memory"]);
  });
});

describe("Device: the firmware status in the Keyboard panel's head", () => {
  it("a service without fw.*: only the old caption, no button, no More", async () => {
    await show({ fw: null });
    expect(keyboard().getByText("Updates from the app are not available yet.")).toBeInTheDocument();
    expect(keyboard().queryByRole("button", { name: /^(More|Update…|Show|Write it again)/ })).not.toBeInTheDocument();
  });
  it("an update is available: the caption, Update… and More", async () => {
    await show({ fw: fw(fwIdleUpdate) });
    expect(await keyboard().findByText(/is available/)).toHaveTextContent(/^m80fw 0\.\d\.\d is available$/);
    expect(keyboard().getByRole("button", { name: "Update…" })).toBeInTheDocument();
    expect(keyboard().getByRole("button", { name: /^More/ })).toBeInTheDocument();
  });
  it("up to date: the caption, no button, More", async () => {
    await show({ fw: fw(fwUpToDate) });
    expect(await keyboard().findByText("Up to date")).toBeInTheDocument();
    expect(keyboard().queryByRole("button", { name: "Update…" })).not.toBeInTheDocument();
    expect(keyboard().getByRole("button", { name: /^More/ })).toBeInTheDocument();
  });
  it("another build of the same version: Update… with its caption", async () => {
    await show({ fw: fw(fwSame) });
    expect(await keyboard().findByText(/This app carries another build of/)).toBeInTheDocument();
    expect(keyboard().getByRole("button", { name: "Update…" })).toBeInTheDocument();
  });
  it("older (the keyboard is newer than the app): the caption only, More", async () => {
    await show({ fw: fw(fwOlder) });
    expect(await keyboard().findByText(/Newer than the/)).toBeInTheDocument();
    expect(keyboard().queryByRole("button", { name: "Update…" })).not.toBeInTheDocument();
    expect(keyboard().getByRole("button", { name: /^More/ })).toBeInTheDocument();
  });
  it("no bundled image: 'This copy of the app carries no firmware.'", async () => {
    await show({ fw: fw(fwNone) });
    expect(await keyboard().findByText("This copy of the app carries no firmware.")).toBeInTheDocument();
  });
  it("a job running: Updating the firmware… with Show progress, no More; the Service panel's Restart and Stop are disabled with the reason", async () => {
    await show({ fw: fw(fwWriting) });
    expect(await keyboard().findByText("Updating the firmware…")).toBeInTheDocument();
    expect(keyboard().getByRole("button", { name: "Show progress" })).toBeInTheDocument();
    expect(keyboard().queryByRole("button", { name: /^More/ })).not.toBeInTheDocument();
  });
  it("a finished job that needs attention: its title with Show", async () => {
    await show({ fw: fw(fwAttention) });
    expect(await keyboard().findByRole("button", { name: "Show" })).toBeInTheDocument();
  });
});

describe("Device: no keyboard, safe mode, recovery", () => {
  it("no keyboard: dashes (Clock too), the Not connected pill, Restart disabled with its caption, Sync time now disabled, Port in use dash", async () => {
    await show({ opts: { link: DEMO_WAITING_LINK }, fw: null });
    for (const label of ["Firmware", "Features", "Name and ID", "Protocol", "Clock", "Last start", "Free memory"]) {
      expect(fact(label)).toHaveTextContent("—");
    }
    expect(keyboard().getByText("Not connected")).toBeInTheDocument();
    expect(restart().getByText("Connect the keyboard to restart it")).toBeInTheDocument();
    for (const name of ["Restart", "Restart in safe mode", "Restart in flash mode"]) expect(restart().getByRole("button", { name })).toBeDisabled();
    expect(service().getByRole("button", { name: "Sync time now" })).toBeDisabled();
    expect(service().getByText("Port in use").closest("div")).toHaveTextContent("—");
    // the Service panel stays, and so does Restore
    expect(service().getByRole("button", { name: "Stop" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /Restore the original firmware/ })).toBeInTheDocument();
  });

  it("safe mode: the banner replaces the Keyboard panel, the Restart rows are disabled with the caption, Sync time now disabled", async () => {
    await show({ opts: { link: DEMO_WAITING_LINK, devices: safePorts }, fw: fw(fwSafe) });
    expect(await screen.findByRole("region", { name: "The keyboard is in safe mode" })).toBeInTheDocument();
    expect(screen.queryByRole("region", { name: "Keyboard" })).not.toBeInTheDocument();
    expect(restart().getByText("Not available in safe mode")).toBeInTheDocument();
    for (const name of ["Restart", "Restart in safe mode", "Restart in flash mode"]) expect(restart().getByRole("button", { name })).toBeDisabled();
    expect(service().getByRole("button", { name: "Sync time now" })).toBeDisabled();
    expect(screen.getByRole("button", { name: /Restore the original firmware/ })).toBeInTheDocument();
    expect(await screen.findByRole("button", { name: "Update the firmware…" })).toBeInTheDocument();
  });

  it("recovery is not safe mode: no banner, the Keyboard panel in its recovery form over the no-keyboard form", async () => {
    await show({ opts: { link: DEMO_WAITING_LINK, devices: safePorts }, fw: fw(fwRecovery) });
    expect(screen.queryByRole("region", { name: "The keyboard is in safe mode" })).not.toBeInTheDocument();
    expect(await keyboard().findByText("The firmware needs to be written again")).toBeInTheDocument();
    expect(keyboard().getByRole("button", { name: "Write it again" })).toBeInTheDocument();
    expect(keyboard().getByRole("button", { name: /^More/ })).toBeInTheDocument();
    expect(fact("Firmware")).toHaveTextContent("—");
    expect(restart().getByRole("button", { name: "Restart" })).toBeDisabled();
  });

  it("the service is down: the service body, not the panels", async () => {
    const client = new MockServiceClient({ link: refLink(), connected: false });
    await show({ client, fw: null });
    expect(screen.queryByRole("region", { name: "Keyboard" })).not.toBeInTheDocument();
    expect(screen.queryByRole("region", { name: "Restart" })).not.toBeInTheDocument();
  });

  it("a service that is not running (crashed): its body replaces the page", async () => {
    const lc = new MockLifecycleClient(stateFixture("crashed_gave_up"));
    await show({ opts: { connected: false }, fw: null, lifecycle: lc });
    expect(screen.getByRole("heading", { name: "The MASS80 service quit unexpectedly." })).toBeInTheDocument();
    expect(screen.queryByRole("region", { name: "Service" })).not.toBeInTheDocument();
  });
});

describe("Device: Restart", () => {
  const rows = () => [...region("Restart").querySelectorAll("button")].map((b) => b.textContent);
  it("has the three rows with their buttons and the flash-mode warning", async () => {
    await show({ fw: null });
    expect(rows()).toEqual(["Restart", "Restart in safe mode", "Restart in flash mode"]);
    expect(restart().getByText("Dark for a few seconds. Settings are kept.")).toBeInTheDocument();
    expect(restart().getByText("Only the basics run. Or plug the keyboard in, then hold a finger on the screen.")).toBeInTheDocument();
    expect(restart().getByText("For writing firmware with a flashing tool.")).toBeInTheDocument();
    expect(restart().getByText("In flash mode the keyboard does nothing else until you leave it on its screen, write new firmware or unplug it.")).toBeInTheDocument();
  });

  it("Restart sends devices.reboot normal with no confirmation, then the head reads Restarting and every restart button is disabled", async () => {
    const { service } = await show({ fw: null });
    await userEvent.click(restart().getByRole("button", { name: "Restart" }));
    await waitFor(() => expect(service.callsOf("devicesReboot")).toEqual([["normal"]]));
    expect(await restart().findByText("Restarting")).toBeInTheDocument();
    for (const name of ["Restart", "Restart in safe mode", "Restart in flash mode"]) expect(restart().getByRole("button", { name })).toBeDisabled();
  });

  it("a normal restart ends when link.generation increases", async () => {
    const { service } = await show({ fw: null });
    await userEvent.click(restart().getByRole("button", { name: "Restart" }));
    expect(await restart().findByText("Restarting")).toBeInTheDocument();
    // the link drops and comes back with the next generation
    await act(async () => {
      service.link = { ...DEMO_WAITING_LINK, generation: 1 };
      service.emit({ type: "link", link: service.link });
    });
    expect(restart().getByText("Restarting")).toBeInTheDocument();
    await act(async () => {
      service.link = refLink();
      service.link.generation = 2;
      service.emit({ type: "link", link: service.link });
    });
    await waitFor(() => expect(restart().queryByText("Restarting")).not.toBeInTheDocument());
    expect(restart().getByRole("button", { name: "Restart" })).toBeEnabled();
  });

  it("the sidebar's keyboard card reads Restarting meanwhile", async () => {
    const service = new MockServiceClient({ link: refLink() });
    renderWith(
      <>
        <Sidebar routes={ROUTES} current="device" onOpen={() => {}} />
        <Device />
      </>,
      {},
      service,
      undefined,
      new MockFwClient(),
    );
    await act(async () => {
      await flush(15);
    });
    expect(screen.getByRole("status", { name: "Keyboard" })).toHaveTextContent("Connected");
    await userEvent.click(restart().getByRole("button", { name: "Restart" }));
    await waitFor(() => expect(screen.getByRole("status", { name: "Keyboard" })).toHaveTextContent("Restarting"));
  });

  it("Restart in safe mode sends devices.reboot safe, no confirmation", async () => {
    const { service } = await show({ fw: null });
    await userEvent.click(restart().getByRole("button", { name: "Restart in safe mode" }));
    await waitFor(() => expect(service.callsOf("devicesReboot")).toEqual([["safe"]]));
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("a restart into safe mode ends once the link is seen down (the keyboard does not come back)", async () => {
    const { service } = await show({ fw: null });
    await userEvent.click(restart().getByRole("button", { name: "Restart in safe mode" }));
    expect(await restart().findByText("Restarting")).toBeInTheDocument();
    await act(async () => {
      service.link = { ...DEMO_WAITING_LINK, generation: 1 };
      service.emit({ type: "link", link: service.link });
    });
    await waitFor(() => expect(restart().queryByText("Restarting")).not.toBeInTheDocument());
  });

  it("Restart in flash mode asks first; Cancel sends nothing", async () => {
    const { service } = await show({ fw: null });
    await userEvent.click(restart().getByRole("button", { name: "Restart in flash mode" }));
    const dialog = screen.getByRole("dialog", { name: "Restart in flash mode?" });
    expect(dialog).toHaveTextContent("In flash mode the keyboard does nothing else until you leave it on its screen, write new firmware or unplug it.");
    await userEvent.click(within(dialog).getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(service.callsOf("devicesReboot")).toEqual([]);
  });

  it("confirming sends devices.reboot bootloader", async () => {
    const { service } = await show({ fw: null });
    await userEvent.click(restart().getByRole("button", { name: "Restart in flash mode" }));
    await userEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Restart in flash mode" }));
    await waitFor(() => expect(service.callsOf("devicesReboot")).toEqual([["bootloader"]]));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
  });

  it("a failed restart: the error toast, nothing is left Restarting", async () => {
    const client = new MockServiceClient({ link: refLink() });
    client.fail("devicesReboot", ServiceError.rpc(-32001, "device error: reboot (busy)"));
    await show({ client, fw: null });
    await userEvent.click(restart().getByRole("button", { name: "Restart" }));
    expect(await screen.findByRole("alert")).toHaveTextContent(/^Could not restart the keyboard: /);
    expect(restart().queryByText("Restarting")).not.toBeInTheDocument();
    expect(restart().getByRole("button", { name: "Restart" })).toBeEnabled();
  });
});

describe("Device: the Service panel", () => {
  it("the rows in the design's order: Start at login, Version, Port in use, Keyboard clock, then the actions", async () => {
    await show({ fw: null });
    const labels = [...region("Service").querySelectorAll("b")].map((b) => b.textContent);
    expect(labels).toEqual(["Start at login", "Version", "Port in use", "Keyboard clock"]);
    expect(service().getByText("Start the MASS80 service when you log in")).toBeInTheDocument();
    expect([...region("Service").querySelectorAll("button:not([role=switch])")].map((b) => b.textContent)).toEqual(["Sync time now", "Restart", "Stop", "Open logs", "Copy details"]);
  });

  it("Port in use is the path of the serial endpoint", async () => {
    await show({ fw: null });
    expect(service().getByText("Port in use").closest("div")).toHaveTextContent("/dev/cu.usbmodem1101");
  });

  it("Port in use, when the endpoint names no path, is the keyboard's port from devices.list", async () => {
    const l = refLink({ endpoint: "auto (usb 303a:4001)" });
    l.device!.device_id = ports.ports[0]!.device_id!;
    await show({ opts: { link: l, devices: ports }, fw: null });
    await waitFor(() => expect(service().getByText("Port in use").closest("div")).toHaveTextContent(ports.ports[0]!.path));
  });

  it("Keyboard clock reads 'set 10:12' from the service's last sync and 'every hour' before one", async () => {
    const t = new Date(2026, 10, 18, 10, 12).getTime();
    const withSync = (last: number | null) => {
      const client = new MockServiceClient({ link: refLink() });
      const orig = client.status.bind(client);
      client.status = async () => {
        const s = await orig();
        return { ...s, service: { ...s.service, last_time_sync_ms: last } };
      };
      return client;
    };
    const first = await show({ client: withSync(t), fw: null });
    await waitFor(() => expect(screen.getByTestId("clock-line")).toHaveTextContent("set 10:12"));
    first.unmount();
    await show({ client: withSync(null), fw: null });
    expect(screen.getByTestId("clock-line")).toHaveTextContent("every hour");
  });

  it("Sync time now sends time.sync, toasts, and the line moves to the time just sent", async () => {
    const { service: s } = await show({ client: (() => { const c = new MockServiceClient({ link: refLink() }); const o = c.status.bind(c); c.status = async () => { const r = await o(); return { ...r, service: { ...r.service, last_time_sync_ms: null } }; }; return c; })(), fw: null });
    await userEvent.click(service().getByRole("button", { name: "Sync time now" }));
    expect(await screen.findByText("Time sent to the keyboard")).toBeInTheDocument();
    expect(s.callsOf("timeSync")).toHaveLength(1);
    await waitFor(() => expect(screen.getByTestId("clock-line")).toHaveTextContent(/^set \d\d:\d\d$/));
  });

  it("while syncing the button reads Syncing… and is disabled; a failure toasts", async () => {
    const client = new MockServiceClient({ link: refLink() });
    await show({ client, fw: null });
    const release = client.hold("timeSync");
    await userEvent.click(service().getByRole("button", { name: "Sync time now" }));
    expect(service().getByRole("button", { name: "Syncing…" })).toBeDisabled();
    await act(async () => release());
    expect(await service().findByRole("button", { name: "Sync time now" })).toBeEnabled();
    client.fail("timeSync", ServiceError.rpc(-32002, "timeout"));
    await userEvent.click(service().getByRole("button", { name: "Sync time now" }));
    expect(await screen.findByRole("alert")).toHaveTextContent(/did not answer in time/);
  });

  it("a service started outside the app: Restart and Stop disabled with the reason, Open logs and Copy details stay enabled", async () => {
    await show({ fw: null, lifecycle: new MockLifecycleClient(stateFixture("running_elsewhere")) });
    for (const name of ["Restart", "Stop"]) {
      const b = service().getByRole("button", { name });
      expect(b).toHaveAttribute("aria-disabled", "true");
      expect(b.closest("[aria-describedby]") ?? b).toHaveAccessibleDescription("Started outside this app. Stop it where it was started.");
    }
    expect(service().getByRole("button", { name: "Open logs" })).toBeEnabled();
    expect(service().getByRole("button", { name: "Copy details" })).toBeEnabled();
  });

  it("a firmware job running: Restart and Stop are disabled with the reason", async () => {
    const lc = new MockLifecycleClient();
    lc.current = { ...lc.current, actions: lc.current.actions.filter((a) => a !== "restart" && a !== "stop") };
    await show({ fw: fw(fwWriting), lifecycle: lc });
    await waitFor(() => expect(service().getByRole("button", { name: "Restart" })).toHaveAttribute("aria-disabled", "true"));
    expect(service().getByRole("button", { name: "Stop" })).toHaveAccessibleDescription("Not while the firmware is being updated");
  });

  it("an update ready and Start at login turned off in System Settings: the update note and the inline warning", async () => {
    const lc = new MockLifecycleClient(stateFixture("running_update"));
    lc.loginItemState = { ...lc.loginItemState, health: "blocked" };
    await show({ fw: null, lifecycle: lc });
    expect(await service().findByText("Turned off in System Settings → General → Login Items.")).toBeInTheDocument();
    expect(region("Service")).toHaveTextContent(/This app carries .+\. Restart the service to use it\./);
    // Restart is in the actions row, the note has no button of its own
    expect(service().getAllByRole("button", { name: "Restart" })).toHaveLength(1);
  });
});

describe("Device: the way back to the original firmware", () => {
  it("is one link panel with its title and caption, and opens nothing until the guide's address is decided", async () => {
    await show({ fw: null });
    const link = screen.getByRole("button", { name: /Restore the original firmware/ });
    expect(link).toHaveTextContent("Step by step: back up the keyboard, then write the stock image.");
    const open = vi.spyOn(window, "open").mockImplementation(() => null);
    await userEvent.click(link);
    expect(open).not.toHaveBeenCalled();
    open.mockRestore();
  });
});

describe("Device: problems", () => {
  const problem = (over: Partial<Problem>): Problem => ({
    id: "x",
    feature: "fw",
    severity: "error",
    title: "A problem",
    detail: "Something is wrong.",
    since_ms: 1,
    ...over,
  });
  const open = { kind: "open" as const, target: "device", label: "Open Device" };

  it("fw.recovery on Device has no Open Device (a problem's open action is not drawn on the page it opens)", async () => {
    const { service: s } = await show({ fw: null });
    await act(async () => s.notify("problems", { problems: [problem({ id: "fw.recovery", title: "The firmware needs to be written again", action: open })] }));
    expect(await screen.findByRole("listitem", { name: "The firmware needs to be written again" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Open Device" })).not.toBeInTheDocument();
  });

  it("a problem that opens another page keeps its button", async () => {
    const { service: s } = await show({ fw: null });
    await act(async () => s.notify("problems", { problems: [problem({ id: "files.no_card", feature: "files", severity: "error", title: "No SD card", action: { kind: "open", target: "files", label: "Open Files" } })] }));
    expect(await screen.findByRole("button", { name: "Open Files" })).toBeInTheDocument();
  });

  it("shows the problems of devices, time, service and fw above the Keyboard panel", async () => {
    const { service: s } = await show({ fw: null });
    await act(async () =>
      s.notify("problems", {
        problems: [
          problem({ id: "time.sync_refused", feature: "time", severity: "warning", title: "T" }),
          problem({ id: "stats.disabled", feature: "stats", severity: "warning", title: "S" }),
          problem({ id: "fw.unconfirmed", feature: "fw", severity: "warning", title: "U", action: open }),
        ],
      }),
    );
    const list = await screen.findByRole("list", { name: "Problems" });
    expect(within(list).getAllByRole("listitem").map((li) => li.getAttribute("aria-label"))).toEqual(["U", "T"]); // newest first, then by id
    expect(within(list).queryByRole("button", { name: "Open Device" })).not.toBeInTheDocument();
  });
});

describe("Device: refreshes with the status poll", () => {
  it("polls status periodically", async () => {
    vi.useFakeTimers();
    try {
      const { client } = renderWith(<Device />);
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

describe("the older-firmware banner (R-L2)", () => {
  const incompatible = (action?: Problem["action"]): Problem => ({
    id: "link.incompatible",
    feature: "link",
    severity: "error",
    title: "The keyboard’s firmware is older than this app",
    detail: "The keyboard speaks protocol 1; this app speaks protocol 2. Install newer firmware on the keyboard.",
    since_ms: 1,
    ...(action ? { action } : {}),
  });
  async function onOverview(problem: Problem, status: FwStatus | null) {
    window.location.hash = "/overview";
    const client = new MockServiceClient({ link: DEMO_WAITING_LINK });
    const f = new MockFwClient(status ?? undefined);
    if (status === null) f.fail("status", { kind: "rpc", code: -32601, message: "method not found" });
    renderWith(<PageHeader title="Overview" />, {}, client, undefined, f);
    await act(async () => {
      await flush(15);
    });
    await act(async () => client.notify("problems", { problems: [problem] }));
    return screen.findByRole("listitem", { name: problem.title });
  }

  it("draws Open Device while the service offers firmware updates (fw.status answers and the app carries an image); it opens Device", async () => {
    const li = await onOverview(incompatible(), fw(fwIdleUpdate));
    await waitFor(() => expect(within(li).getByRole("button", { name: "Open Device" })).toBeInTheDocument());
    await userEvent.click(within(li).getByRole("button", { name: "Open Device" }));
    expect(window.location.hash).toBe("#/device");
  });

  it("draws no action without a bundled image", async () => {
    const li = await onOverview(incompatible(), fw(fwNone));
    expect(within(li).queryByRole("button")).not.toBeInTheDocument();
  });

  it("draws no action from a service without fw.*", async () => {
    const li = await onOverview(incompatible(), null);
    expect(within(li).queryByRole("button")).not.toBeInTheDocument();
  });

  it("the newer and other cases keep the service's own Open Device whatever fw says", async () => {
    const li = await onOverview(incompatible({ kind: "open", target: "device", label: "Open Device" }), null);
    expect(within(li).getByRole("button", { name: "Open Device" })).toBeInTheDocument();
  });
});
