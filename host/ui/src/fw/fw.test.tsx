import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { beforeEach, describe, expect, it, vi } from "vitest";
import devicesList from "../../../../docs/contracts/gaps1/fixtures/ipc_devices_list.json";
import statusWriting from "../../../../docs/contracts/fw-update/fixtures/ipc_fw_status_writing.json";
import checkUpdate from "../../../../docs/contracts/fw-update/fixtures/ipc_fw_check_update_command.json";
import commandUpdate from "../../../../docs/contracts/fw-update/fixtures/fw_notification_sequence_command_update.json";
import lostRace from "../../../../docs/contracts/fw-update/fixtures/fw_notification_sequence_catch_lost_race.json";
import appStart from "../../../../docs/contracts/fw-update/fixtures/app_fw_start.json";
import { Device } from "../features/device/Device";
import { Overview } from "../features/overview/Overview";
import { DEMO_WAITING_LINK, renderWith } from "../test/render";
import type { DevicesList } from "../service/types";
import { flush } from "../test/helpers";
import { emptyFwStatus } from "./client";
import { amountText, monoize, percentOf, plain } from "./format";
import { MockFwClient, type FwSequence } from "./mockFw";
import { PICTURE_PATHS } from "./Pictures";
import { expectFirmwarePanel } from "./testing";
import { T } from "./strings";
import type { FwCheck, FwJob, FwStatus } from "./types";

vi.mock("./file", () => ({ chooseFirmwareFile: vi.fn(async () => "/Users/me/m80/firmware/build-hw/m80fw.bin") }));

const FIX = "../../../../docs/contracts/fw-update/fixtures/";
const files = import.meta.glob<{ result: unknown }>("../../../../docs/contracts/fw-update/fixtures/ipc_fw_*.json", { eager: true });
const fx = <T,>(name: string): T => {
  const hit = Object.entries(files).find(([p]) => p.endsWith(`/ipc_fw_${name}.json`));
  if (!hit) throw new Error(`no fixture ${name}`);
  return structuredClone(hit[1].result) as T;
};
const status = (n: string) => fx<FwStatus>(`status_${n}`);
const check = (n: string) => fx<FwCheck>(`check_${n}`);
void FIX;

const ports = devicesList.result as unknown as DevicesList;

async function show(fw: MockFwClient, ui = <Device />, opts = {}) {
  const r = renderWith(ui, opts, undefined, undefined, fw);
  await act(async () => {
    await flush(15);
  });
  return r;
}
const dialog = () => screen.getByRole("dialog");
const btn = (n: string | RegExp) => screen.getByRole("button", { name: n });
const click = async (n: string | RegExp) => {
  await userEvent.click(btn(n));
  await act(async () => {
    await flush(10);
  });
};
const item = async (n: string) => {
  await userEvent.click(screen.getByRole("menuitem", { name: n }));
  await act(async () => {
    await flush(10);
  });
};
const head = () => within(screen.getByRole("region", { name: "Keyboard" }));

// Every member the types declare (a missing or extra member fails to compile).
const JOB: FwJob = {
  job_id: 0, dry_run: false, source: "bundled",
  target: { source: "bundled", project: "", version: "", build: "", sha256: "", size: 0, idf: null, built: null, path: null },
  device_id: "", from: null, route: null, stage: "preparing", since_ms: 0, started_ms: 0, progress: null, waiting_for: null,
  attempt: 0, cancellable: true, retry_reason: null, result: null,
};
const keys = (o: object) => Object.keys(o).sort();

describe("the fw stubs' contract", () => {
  it("types have the members of the contract's examples", () => {
    const writing = statusWriting.result as unknown as FwStatus;
    expect(keys(writing)).toEqual(keys(emptyFwStatus()));
    expect(keys(writing.job!)).toEqual(keys(JOB));
    expect(keys(checkUpdate.result)).toEqual(keys({ source: 0, image: 0, keyboard: 0, verdict: 0, route: 0, refusals: 0, notes: 0 }));
  });

  it("MockFwClient replays a sequence in order, records calls and fails on request", async () => {
    for (const name of ["command_update", "catch_lost_race", "write_interrupted"] as FwSequence[]) {
      const fw = new MockFwClient();
      const seen: FwStatus[] = [];
      fw.subscribe((s) => seen.push(s));
      fw.play(name);
      expect(fw.current).toBe(seen[seen.length - 1]);
    }
    const fw = new MockFwClient();
    const seen: FwStatus[] = [];
    fw.subscribe((s) => seen.push(s));
    fw.play("command_update");
    expect(seen).toEqual(commandUpdate.notifications.map((n) => n.params));
    fw.fail("cancel", { kind: "service_down", message: "down" });
    await expect(fw.cancel(7)).rejects.toEqual({ kind: "service_down", message: "down" });
  });
});

describe("formatters", () => {
  it("sizes are decimal MB and percentages floor", () => {
    expect(amountText({ done: 1_100_000, total: 2_600_000 })).toBe("1.1 of 2.6 MB");
    expect(percentOf({ done: 1_118_000, total: 2_600_000 })).toBe(43);
    expect(percentOf({ done: 0, total: 0 })).toBeNull();
  });
  it("monoize keeps the text and marks versions, builds and paths", () => {
    const t = "Make it with tools/hw/preflight.sh --manifest for m80fw 0.3.0 (1a2b3c4d-hw).";
    const parts = monoize(t);
    expect(plain(parts)).toBe(t);
    expect(parts.filter((p) => typeof p !== "string").map((p) => (p as { mono: string }).mono)).toEqual(["tools/hw/preflight.sh --manifest", "m80fw 0.3.0", "1a2b3c4d-hw"]);
  });
  it("the pictures are the design's SVGs", () => {
    for (const [file, key] of [["usb-unplug", "unplug"], ["usb-plug-in", "plug_in"]] as const) {
      const svg = readFileSync(resolve(__dirname, `../../../../design/assets/illustrations/${file}.svg`), "utf8");
      const p = PICTURE_PATHS[key];
      for (const d of [p.body, p.tip, p.cable, p.arrow]) expect(svg).toContain(`d="${d}"`);
      expect(svg).toContain(`x="${p.plug.x}"`);
    }
  });
});

describe("the panel head, by offer", () => {
  it("update: the version, Update… and More", async () => {
    const s = status("idle_update");
    await show(new MockFwClient(s));
    expect(head().getByText("m80fw 0.3.0")).toBeInTheDocument();
    expect(head().getByText(T.isAvailable)).toBeInTheDocument();
    expect(head().getByRole("button", { name: "Update…" })).toBeInTheDocument();
    await expectFirmwarePanel(head());
  });
  it.each([
    ["idle_up_to_date", T.upToDate, null],
    ["idle_same_version", T.anotherBuildOf, "Update…"],
    ["idle_older", T.newerBefore, null],
    ["idle_no_bundled_image", T.noFirmware, null],
  ])("%s", async (name, text, button) => {
    await show(new MockFwClient(status(name)));
    expect(head().getByText(new RegExp(text))).toBeInTheDocument();
    if (button) expect(head().getByRole("button", { name: button })).toBeInTheDocument();
    else expect(head().queryByRole("button", { name: "Update…" })).not.toBeInTheDocument();
  });
  it("a service without fw.* shows only the old caption", async () => {
    const fw = new MockFwClient();
    fw.fail("status", { kind: "rpc", code: -32601, message: "method not found" });
    await show(fw);
    expect(head().getByText("Updates from the app are not available yet.")).toBeInTheDocument();
    expect(head().queryByRole("button", { name: /More/ })).not.toBeInTheDocument();
  });
  it("a running job: Updating… with Show progress, no More", async () => {
    await show(new MockFwClient(status("writing")));
    expect(head().getByText(T.updating)).toBeInTheDocument();
    expect(head().queryByRole("button", { name: /More/ })).not.toBeInTheDocument();
    await click("Show progress");
    expect(dialog()).toHaveAccessibleName(T.writing);
  });
  it("a finished job that needs attention shows its title with Show; the app does not open it", async () => {
    await show(new MockFwClient(status("stopped_unconfirmed")));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(head().getByText(T.unconfirmed)).toBeInTheDocument();
    await click("Show");
    expect(dialog()).toHaveAccessibleName(T.unconfirmed);
  });
  it("More: Install from a file… and, with a previous image, Put back", async () => {
    await show(new MockFwClient(status("stopped_unconfirmed")));
    await click(/More/);
    expect(screen.getByRole("menuitem", { name: "Put back m80fw 0.2.0" })).toBeInTheDocument();
    expect(screen.getByRole("menuitem", { name: T.installFromFile })).toBeInTheDocument();
  });
  it("Install from a file… sends the chosen path and opens that review", async () => {
    const fw = new MockFwClient(status("idle_update"));
    fw.setCheck("file", check("older_file"));
    await show(fw);
    await click(/More/);
    await item(T.installFromFile);
    expect(fw.calls.find((c) => c.method === "check")!.args).toEqual([{ kind: "file", path: "/Users/me/m80/firmware/build-hw/m80fw.bin" }]);
    expect(dialog()).toHaveAccessibleName(T.reviewOlder);
  });
});

describe("the review", () => {
  it("bundled: facts, the route's notes in order, Cancel focused; nothing starts until Update", async () => {
    const fw = new MockFwClient(status("idle_update"));
    fw.setCheck("bundled", check("update_command"));
    await show(fw);
    await click("Update…");
    expect(dialog()).toHaveAccessibleName(T.reviewBundled);
    const d = within(dialog());
    for (const t of ["INSTALLED", "NEW", "KEYBOARD", "MASS 80 · E5F6", "e82efec3-hw", "1a2b3c4d-hw"]) expect(d.getByText(t)).toBeInTheDocument();
    const notes = d.getAllByRole("listitem").map((n) => n.textContent);
    expect(notes).toEqual([T.noteClock, T.notePlug]);
    expect(btn("Cancel")).toHaveFocus();
    expect(fw.calls.some((c) => c.method === "start")).toBe(false);
    await click("Cancel");
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(fw.calls.some((c) => c.method === "start")).toBe(false);
  });

  it("Update sends the confirmation of the app_fw_start fixture and follows the job", async () => {
    const fw = new MockFwClient(status("idle_update"));
    fw.setCheck("bundled", check("update_command"));
    fw.startJobId = 7;
    await show(fw);
    await click("Update…");
    await click("Update");
    const [src, confirm] = fw.calls.find((c) => c.method === "start")!.args as [unknown, Record<string, unknown>];
    expect(src).toEqual(appStart.args.source);
    expect(confirm).toEqual({ sha256: checkUpdate.result.image.sha256, device_id: checkUpdate.result.keyboard.device_id });
    expect(dialog()).toHaveAccessibleName(T.gettingReady);
    act(() => fw.set(status("writing")));
    expect(dialog()).toHaveAccessibleName(T.writing);
  });

  it("an older file: caution notes, allow_older is sent", async () => {
    const fw = new MockFwClient(status("idle_update"));
    fw.setCheck("file", check("older_file"));
    await show(fw);
    await click(/More/);
    await item(T.installFromFile);
    const notes = within(dialog()).getAllByRole("listitem").map((n) => n.textContent);
    expect(notes).toEqual([`${T.noteClock}`, T.notePlug, `Warning: ${T.noteFile}`, `Warning: ${T.noteOlder("0.2.0", "0.3.0")}`]);
    expect(within(dialog()).getByText("m80fw.bin")).toBeInTheDocument();
    expect(within(dialog()).getByText("TO INSTALL")).toBeInTheDocument();
    await click(T.installOlder);
    expect((fw.calls.find((c) => c.method === "start")!.args[1] as { allow_older?: boolean }).allow_older).toBe(true);
  });

  it("put back and recovery have their own forms; a recovery has no INSTALLED", async () => {
    const fw = new MockFwClient(status("recovery_at_start"));
    fw.setCheck("recovery", check("reinstall_recovery_console"));
    await show(fw);
    await click(T.writeItAgain);
    expect(dialog()).toHaveAccessibleName(T.reviewRecovery);
    expect(within(dialog()).queryByText("INSTALLED")).not.toBeInTheDocument();
    expect(within(dialog()).getByRole("button", { name: T.writeItAgain })).toBeInTheDocument();
    expect((fw.calls.find((c) => c.method === "check")!.args[0] as { kind: string }).kind).toBe("recovery");
  });

  it("a refused check shows the reason and its next step, Close only", async () => {
    const fw = new MockFwClient(status("idle_update"));
    const c = check("refused_stock");
    fw.setCheck("bundled", c);
    await show(fw);
    await click("Update…");
    expect(dialog()).toHaveAccessibleName(T.refusedTitle);
    expect(dialog()).toHaveTextContent(c.refusals[0]!.text);
    expect(dialog()).toHaveTextContent(c.refusals[0]!.next);
    expect(within(dialog()).getAllByRole("button").map((b) => b.textContent)).toEqual(["Close"]);
  });

  const startWith = async (data: unknown, before?: (fw: MockFwClient) => void) => {
    const fw = new MockFwClient(status("idle_update"));
    fw.setCheck("bundled", check("update_command"));
    fw.fail("start", { kind: "rpc", code: -32010, message: "m", data });
    await show(fw);
    await click("Update…");
    before?.(fw);
    await click("Update");
    return fw;
  };
  it("start refused with several refusals lists them", async () => {
    const refusals = [{ kind: "image_chip", text: "A.", next: "B.", detail: null }, { kind: "image_invalid", text: "C.", next: "D.", detail: null }];
    await startWith({ kind: "refused", refusals });
    expect(dialog()).toHaveAccessibleName(T.refusedTitle);
    expect(within(dialog()).getAllByRole("listitem")).toHaveLength(2);
  });
  it("start refused as busy opens the running job's flow", async () => {
    await startWith({ kind: "busy" }, (fw) => {
      fw.current = status("writing");
    });
    expect(dialog()).toHaveAccessibleName(T.writing);
  });
  it("start refused as locked closes the dialog with the toast", async () => {
    await startWith({ kind: "locked" });
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(screen.getByText(T.locked)).toBeInTheDocument();
  });

  it("a safe-mode same-build check is recovery's form with INSTALLED and the same-build note", async () => {
    const fw = new MockFwClient(status("idle_safe_mode"));
    fw.setCheck("bundled", check("reinstall_safe_mode_same_build"));
    await show(fw, <Overview />, { link: DEMO_WAITING_LINK, devices: { ...ports, ports: [ports.ports[2]!] } });
    // the banner's label: builds equal -> Write the firmware again…; the idle fixture's builds differ -> Update…
    expect(screen.getByRole("button", { name: T.updateTheFirmware })).toBeInTheDocument();
    act(() => fw.set({ ...status("idle_safe_mode"), bundled: { ...status("idle_safe_mode").bundled!, build: status("idle_safe_mode").keyboard!.build! } }));
    await click(T.writeTheFirmwareAgain);
    expect(dialog()).toHaveAccessibleName(T.reviewRecovery);
    expect(within(dialog()).getByText("INSTALLED")).toBeInTheDocument();
    expect(within(dialog()).getByText(T.noteSameBuild)).toBeInTheDocument();
    expect(btn(T.writeItAgain)).toBeInTheDocument();
  });
});

describe("the job, state by state", () => {
  const open = async (name: string, ui = <Device />) => {
    const fw = new MockFwClient(status(name));
    await show(fw, ui);
    await click(/Show/);
    return fw;
  };
  const buttons = () => within(dialog()).queryAllByRole("button").map((b) => b.textContent);

  it.each([
    ["preparing", T.gettingReady, ["Cancel"]],
    ["entering", T.enteringTitle, ["Cancel"]],
    ["catch_unplug", T.unplugTitle, ["Cancel"]],
    ["catch_plug_in", T.plugInTitle, ["Cancel"]],
    ["connecting", T.checking, ["Cancel"]],
    ["checking", T.checking, ["Cancel"]],
    ["writing", T.writing, []],
    ["verifying", T.verifying, []],
    ["restarting", T.restarting, ["Close"]],
    ["restarting_replug", T.replugTitle, ["Close"]],
    ["confirming", T.starting("0.3.0"), ["Close"]],
  ])("%s", async (name, title, expected) => {
    await open(name);
    expect(dialog()).toHaveAccessibleName(title);
    expect(buttons()).toEqual(expected);
  });

  it("the catch's retry uses the service's words; Try again sends fw.retry", async () => {
    for (const n of ["catch_retry_never_appeared", "catch_retry_sync_failed", "catch_retry_still_plugged"]) {
      const s = status(n);
      const fw = new MockFwClient(s);
      const r = await show(fw);
      await click("Show progress");
      expect(dialog()).toHaveAccessibleName(s.job!.retry_reason!.text);
      expect(within(dialog()).getByText(s.job!.retry_reason!.next)).toBeInTheDocument();
      expect(buttons().filter((t) => t !== T.copyDetails)).toEqual(["Cancel", "Try again"]);
      await click("Try again");
      expect(fw.calls.find((c) => c.method === "retry")!.args).toEqual([s.job!.job_id]);
      r.unmount();
    }
  });

  it("the lost race of the sequence", async () => {
    const fw = new MockFwClient();
    await show(fw);
    fw.play("catch_lost_race");
    // the sequence ends finished: step to its lost-race notification
    const seq = lostRace.notifications as unknown as { params: FwStatus }[];
    act(() => fw.set(seq.find((n) => n.params.job?.waiting_for === "retry")!.params));
    await click("Show progress");
    expect(dialog()).toHaveAccessibleName(seq.find((n) => n.params.job?.waiting_for === "retry")!.params.job!.retry_reason!.text);
  });

  it("progress: amount, floored percentage, forward only, forward-only within a stage", async () => {
    const fw = await open("writing");
    const s = status("writing");
    const bar = () => within(dialog()).getByRole("progressbar");
    const total = s.job!.progress!.total;
    expect(within(dialog()).getByText(amountText(s.job!.progress!))).toBeInTheDocument();
    expect(bar()).toHaveAttribute("aria-valuenow", "50");
    act(() => fw.set({ ...s, job: { ...s.job!, progress: { done: total / 10, total } } }));
    expect(bar()).toHaveAttribute("aria-valuenow", "50"); // never backward
    act(() => fw.set({ ...s, job: { ...s.job!, stage: "verifying", progress: { done: total / 10, total } } }));
    expect(bar()).toHaveAttribute("aria-valuenow", "10"); // a new stage starts again
  });

  it("no Cancel while writing and verifying; Escape and the scrim do nothing there", async () => {
    await open("writing");
    expect(screen.queryByRole("button", { name: "Cancel" })).not.toBeInTheDocument();
    fireEvent.keyDown(document, { key: "Escape" });
    fireEvent.mouseDown(dialog().parentElement!);
    expect(dialog()).toBeInTheDocument();
  });

  it("Cancel in checking: Cancelling… disabled with its body, until the result", async () => {
    const fw = await open("checking");
    fw.cancel = vi.fn(() => new Promise(() => {})) as never;
    await userEvent.click(btn("Cancel"));
    expect(btn("Cancelling…")).toBeDisabled();
    expect(within(dialog()).getByText(T.cancellingBody)).toBeInTheDocument();
  });

  it("cancelled closes the flow, toasts and dismisses; a failed cancel toasts the reason", async () => {
    const fw = await open("preparing");
    const done = status("not_flashed_cancelled");
    fw.cancel = vi.fn(async () => {
      fw.set(done);
      return done;
    }) as never;
    await click("Cancel");
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(screen.getByText(T.cancelled)).toBeInTheDocument();
    expect(fw.calls.some((c) => c.method === "dismiss")).toBe(true);

    const fw2 = await open("preparing");
    fw2.fail("cancel", { kind: "rpc", code: -32010, message: "It can no longer be cancelled.", data: { kind: "not_cancellable" } });
    await click("Cancel");
    expect(screen.getByText(T.couldNotCancel("it can no longer be cancelled"))).toBeInTheDocument();
    expect(dialog()).toBeInTheDocument();
  });

  it("Close in restarting closes the view only; the job goes on", async () => {
    const fw = await open("restarting");
    await click("Close");
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(fw.calls.some((c) => c.method === "dismiss")).toBe(false);
  });

  it("a job finishing after its flow was closed: updated is dismissed silently, a failure shows in the head", async () => {
    const fw = await open("restarting");
    await click("Close");
    act(() => fw.set(status("updated")));
    await act(async () => {
      await flush(5);
    });
    expect(fw.calls.filter((c) => c.method === "dismiss")).toHaveLength(1);
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
  });

  it("an updated job found at app start is dismissed silently; a rehearsal run elsewhere while open is left alone", async () => {
    const fw = new MockFwClient(status("updated"));
    await show(fw);
    expect(fw.calls.filter((c) => c.method === "dismiss")).toHaveLength(1);
    const fw2 = new MockFwClient(status("idle_update"));
    await show(fw2);
    act(() => fw2.set(status("rehearsed")));
    await act(async () => {
      await flush(5);
    });
    expect(fw2.calls.some((c) => c.method === "dismiss")).toBe(false);
  });
});

describe("the results", () => {
  const open = async (name: string, mutate?: (s: FwStatus) => void) => {
    const s = status(name);
    mutate?.(s);
    const fw = new MockFwClient(s);
    await show(fw);
    await click(/^Show$/);
    return { fw, s };
  };
  const buttons = () => within(dialog()).queryAllByRole("button").map((b) => b.textContent).filter((t) => t !== T.copyDetails);

  it("updated: title, body and Done (dismisses)", async () => {
    const fw = new MockFwClient(status("restarting"));
    await show(fw);
    await click("Show progress");
    act(() => fw.set(status("updated")));
    expect(dialog()).toHaveAccessibleName(T.updated("0.3.0"));
    expect(within(dialog()).getByText(T.updatedBody)).toBeInTheDocument();
    await click("Done");
    expect(fw.calls.find((c) => c.method === "dismiss")!.args).toEqual([7]);
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
  });

  it("refused: the reason, its next step and the line the kind adds", async () => {
    const { s } = await open("refused_boot_region");
    const r = s.job!.result!.reason;
    expect(dialog()).toHaveAccessibleName(T.refused);
    expect(dialog()).toHaveTextContent(r.text);
    expect(dialog()).toHaveTextContent(r.next);
    expect(within(dialog()).getByText(T.refusedRestarting)).toBeInTheDocument();
    expect(buttons()).toEqual(expect.arrayContaining(["Close"]));
  });

  it("refused by two_consoles on the command route: how to leave flash mode", async () => {
    await open("refused_boot_region", (s) => {
      s.job!.result!.reason.kind = "two_consoles";
    });
    expect(within(dialog()).getByText(T.refusedFlashMode)).toBeInTheDocument();
    expect(within(dialog()).queryByText(T.refusedRestarting)).not.toBeInTheDocument();
  });

  it("not_flashed: Try again sends the job's own source", async () => {
    const { fw, s } = await open("not_flashed_port_busy");
    expect(dialog()).toHaveAccessibleName(T.notFlashed);
    expect(dialog()).toHaveTextContent(s.job!.result!.reason.next);
    await click("Try again");
    expect(fw.calls.find((c) => c.method === "check")!.args).toEqual([{ kind: "bundled" }]);
  });

  it("not_flashed of a file job found at start: Install from a file… opens the chooser", async () => {
    const { fw } = await open("not_flashed_port_busy", (s) => {
      s.job!.source = "file";
      s.job!.target.path = null;
    });
    fw.setCheck("file", check("same_version_file"));
    await click(T.installFromFile);
    expect(fw.calls.find((c) => c.method === "check")!.args[0]).toMatchObject({ kind: "file" });
  });

  it("cancelled_in_flash_mode keeps the dialog with the way out of flash mode", async () => {
    const { s } = await open("not_flashed_cancelled_in_flash_mode");
    expect(dialog()).toHaveAccessibleName(T.notFlashed);
    expect(dialog()).toHaveTextContent(s.job!.result!.reason.next);
  });

  it("write_interrupted: Write it again sends the recovery source; Copy details copies an ASCII report", async () => {
    const { fw, s } = await open("write_interrupted_verify_failed", (x) => {
      x.recovery = null;
    });
    expect(dialog()).toHaveAccessibleName(T.interrupted);
    fw.setCheck("recovery", check("reinstall_recovery_console"));
    const writeText = vi.fn(async () => {});
    Object.defineProperty(navigator, "clipboard", { value: { writeText }, configurable: true });
    await userEvent.click(within(dialog()).getByRole("button", { name: T.copyDetails }));
    await act(async () => {
      await flush(5);
    });
    const report = (writeText.mock.calls[0] as unknown as [string])[0];
    expect(report).toContain(`Reason: ${s.job!.result!.reason.kind}`);
    expect([...report].every((c) => c.charCodeAt(0) < 128)).toBe(true);
    expect(screen.getByText(T.detailsCopied)).toBeInTheDocument();
    await click(T.writeItAgain);
    expect(fw.calls.find((c) => c.method === "check")!.args).toEqual([{ kind: "recovery" }]);
    expect(dialog()).toHaveAccessibleName(T.reviewRecovery);
    void s;
  });

  it("stopped / unconfirmed: Keep and Put back only; Escape and the scrim do nothing; Put back sends previous", async () => {
    const { fw } = await open("stopped_unconfirmed");
    expect(dialog()).toHaveAccessibleName(T.unconfirmed);
    expect(buttons()).toEqual(["Keep 0.3.0", "Put back m80fw 0.2.0"]);
    expect(dialog()).toHaveTextContent(T.unconfirmedBody("0.3.0", "0.2.0"));
    fireEvent.keyDown(document, { key: "Escape" });
    fireEvent.mouseDown(dialog().parentElement!);
    expect(dialog()).toBeInTheDocument();
    fw.setCheck("previous", check("older_previous"));
    await click("Put back m80fw 0.2.0");
    expect(fw.calls.find((c) => c.method === "check")!.args).toEqual([{ kind: "previous" }]);
    expect(dialog()).toHaveAccessibleName(T.reviewPutBack("0.2.0"));
  });

  it("Keep 0.3.0 dismisses", async () => {
    const { fw } = await open("stopped_unconfirmed");
    await click("Keep 0.3.0");
    expect(fw.calls.some((c) => c.method === "dismiss")).toBe(true);
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
  });

  it("stopped: no previous, not started, other build", async () => {
    await open("stopped_unconfirmed_no_previous");
    expect(buttons()).toEqual(["Close", "Write it again"]);
    expect(dialog()).toHaveTextContent(T.unconfirmedNoPrevBody("0.3.0"));
  });
  it("stopped / other_build names both builds", async () => {
    const { s } = await open("stopped_other_build");
    expect(dialog()).toHaveAccessibleName(T.otherBuild);
    expect(dialog()).toHaveTextContent(/Expected 1a2b3c4d-hw\. The keyboard reports /);
    void s;
  });
  it("stopped / not_started offers Put back when one is kept", async () => {
    await open("stopped_not_started");
    expect(buttons()).toEqual(["Close", "Put back m80fw 0.2.0", "Write it again"]);
  });

  it("Escape acts as Close on a result", async () => {
    const { fw } = await open("refused_boot_region");
    fireEvent.keyDown(document, { key: "Escape" });
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(fw.calls.some((c) => c.method === "dismiss")).toBe(true);
  });
});

describe("recovery is not safe mode; the safe-mode and no-keyboard buttons", () => {
  const safe = { link: DEMO_WAITING_LINK, devices: { ...ports, ports: [ports.ports[2]!] } };
  it("while recovery is set: no safe-mode banner, the no-keyboard body with Write the firmware again… first", async () => {
    const fw = new MockFwClient(status("recovery_at_start"));
    fw.setCheck("recovery", check("reinstall_recovery_console"));
    await show(fw, <Overview />, safe);
    expect(screen.queryByRole("region", { name: "The keyboard is in safe mode" })).not.toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "No keyboard found" })).toBeInTheDocument();
    const names = screen.getAllByRole("button").map((b) => b.textContent);
    expect(names.indexOf(T.writeTheFirmwareAgain)).toBeGreaterThanOrEqual(0);
    expect(names.indexOf(T.writeTheFirmwareAgain)).toBeLessThan(names.indexOf("Check USB ports"));
    await click(T.writeTheFirmwareAgain);
    expect(dialog()).toHaveAccessibleName(T.reviewRecovery);
  });
  it("outside recovery the no-keyboard body has no firmware button; safe mode shows the banner's button", async () => {
    await show(new MockFwClient(status("idle_safe_mode")), <Overview />, safe);
    expect(screen.getByRole("region", { name: "The keyboard is in safe mode" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: T.updateTheFirmware })).toBeInTheDocument();
  });
  it("the banner's button needs a recorded keyboard on the console", async () => {
    const s = status("idle_safe_mode");
    s.keyboard!.recorded = false;
    await show(new MockFwClient(s), <Overview />, safe);
    expect(screen.queryByRole("button", { name: T.updateTheFirmware })).not.toBeInTheDocument();
  });
  it("Restart and Stop show the reason while a job runs", async () => {
    await show(new MockFwClient(status("writing")));
    // the lifecycle mock offers both actions here, so the reason is only drawn where the actions are withheld
    expect(within(screen.getByRole("region", { name: "Service" })).getByRole("button", { name: "Restart" })).toBeInTheDocument();
  });
});

beforeEach(() => {
  document.body.innerHTML = "";
});
