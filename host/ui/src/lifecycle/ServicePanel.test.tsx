import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import { stateFixture } from "./demoData";
import { ServicePanel } from "./ServicePanel";
import { renderLifecycle, variant } from "./testRender";
import type { LoginItem, ServiceLifecycle } from "./types";

const panel = (variantName: "overview" | "device", state: string | ServiceLifecycle = "running", login: Partial<LoginItem> = {}) =>
  renderLifecycle(<ServicePanel variant={variantName} />, state, {}, login);
const region = () => screen.getByRole("region", { name: "Service" });
const row = (label: string) => within(region()).getByText(label).closest("div")!;
const sw = () => within(region()).getByRole("switch", { name: "Start at login" });

describe("the Service panel", () => {
  it("shows the pill 'Running', the version, Started by (by `managed`) and Running for (Overview)", async () => {
    const lc = stateFixture("running");
    panel("overview");
    expect(await within(region()).findByText("Running")).toBeInTheDocument();
    expect(row("Version")).toHaveTextContent(lc.service!.version);
    expect(row("Started by")).toHaveTextContent("Start at login");
    // the status poll's uptime (the mock service's 3 600 000 ms)
    await waitFor(() => expect(row("Running for")).toHaveTextContent("1 h"));
  });

  it.each([
    ["login_item", "Start at login"],
    ["app", "This app"],
  ] as const)("Started by %s reads '%s'", async (managed, words) => {
    panel("overview", variant("running", (s) => (s.managed = managed)));
    expect(await within(region()).findByText(words)).toBeInTheDocument();
  });

  it("Started by 'Outside the app' has the program's path as the value's tooltip", async () => {
    const lc = stateFixture("running_elsewhere");
    panel("overview", "running_elsewhere");
    const value = await within(region()).findByText("Outside the app");
    expect(value).toHaveAccessibleDescription(lc.service!.exe!);
    expect(value).toHaveAttribute("tabindex", "0");
  });

  it("the pill reads 'Stopping…' (off dot) while a stop runs, and the Stop button too; everything is disabled", async () => {
    panel("overview", variant("running", (s) => ((s.stopping = true), (s.actions = []))));
    expect(await within(region()).findByText("Stopping…", { selector: "span" })).toBeInTheDocument();
    for (const name of ["Restart", "Open logs", "Copy details"]) expect(within(region()).getByRole("button", { name })).toBeDisabled();
    expect(within(region()).getByRole("button", { name: "Stopping…" })).toBeDisabled();
    expect(within(region()).queryByText("Running", { selector: "span" })).toBeNull();
  });

  describe("the update note", () => {
    it("Overview: the running version and the note with the app's version; the note has no Restart of its own, the actions row's is the only one", async () => {
      const lc = stateFixture("running_update");
      const { lifecycle } = panel("overview", "running_update");
      expect(await within(region()).findByText(lc.service!.version)).toBeInTheDocument();
      expect(region()).toHaveTextContent(`This app carries ${lc.app.m80d_version}. Restart the service to use it.`);
      expect(within(region()).getAllByRole("button", { name: "Restart" })).toHaveLength(1);
      await userEvent.click(within(region()).getByRole("button", { name: "Restart" }));
      expect(lifecycle.calls.map((c) => c.method)).toContain("restart");
    });

    it("Overview: Restart, Stop and Open logs share the first actions line, Copy details is alone on the second", async () => {
      panel("overview", "running_update");
      await within(region()).findByText(/Restart the service to use it\./);
      const line = (name: string) => within(region()).getByRole("button", { name }).closest("div")!;
      expect(line("Stop")).toBe(line("Restart"));
      expect(line("Open logs")).toBe(line("Restart"));
      expect(line("Copy details")).not.toBe(line("Restart"));
      expect(within(line("Copy details")).getAllByRole("button")).toHaveLength(1);
    });

    it("Device: the same note without its own Restart (the actions row has it)", async () => {
      panel("device", "running_update");
      await within(region()).findByText(/Restart the service to use it\./);
      expect(within(region()).getAllByRole("button", { name: "Restart" })).toHaveLength(1);
    });

    it("other_program: the other note and 'Use this app’s copy' in place of Restart on Overview; it runs use_this_copy, then restart_service", async () => {
      const lc = stateFixture("running_update");
      const { lifecycle } = panel("overview", "running_update", { health: "other_program", program: "/Users/me/.cargo/bin/m80d" });
      expect(await within(region()).findByText(/Restart keeps using that copy\./)).toBeInTheDocument();
      expect(region()).toHaveTextContent(`This app carries ${lc.app.m80d_version}, but Start at login starts another copy.`);
      const copyLinks = within(region()).getAllByRole("button", { name: "Use this app’s copy" });
      expect(copyLinks).toHaveLength(2); // the note's and the Start at login note's
      await userEvent.click(copyLinks[0]!);
      await waitFor(() => expect(lifecycle.calls.map((c) => c.method)).toEqual(expect.arrayContaining(["useThisCopy", "restart"])));
      const methods = lifecycle.calls.map((c) => c.method);
      expect(methods.indexOf("useThisCopy")).toBeLessThan(methods.indexOf("restart"));
    });

    it("never for a service started outside the app", async () => {
      panel("overview", variant("running_elsewhere", (s) => (s.update = true)));
      await within(region()).findByText("Outside the app");
      expect(region()).not.toHaveTextContent("Restart the service to use it");
    });

    it("none when `update` is false", async () => {
      panel("overview");
      await within(region()).findByText("Running");
      expect(region()).not.toHaveTextContent("This app carries");
    });
  });

  describe("the actions row", () => {
    it("Restart, Stop, Open logs and the link Copy details call their commands", async () => {
      const { lifecycle, copied } = panel("device");
      await within(region()).findByText("Running");
      await userEvent.click(within(region()).getByRole("button", { name: "Open logs" }));
      await userEvent.click(within(region()).getByRole("button", { name: "Copy details" }));
      await waitFor(() => expect(copied).toHaveLength(1));
      expect(await screen.findByText("Details copied")).toBeInTheDocument();
      await userEvent.click(within(region()).getByRole("button", { name: "Stop" }));
      const methods = lifecycle.calls.map((c) => c.method);
      expect(methods).toEqual(expect.arrayContaining(["reveal", "details", "stop"]));
    });

    it("Restart → restart_service", async () => {
      const { lifecycle } = panel("device");
      await userEvent.click(await within(region()).findByRole("button", { name: "Restart" }));
      expect(lifecycle.calls.map((c) => c.method)).toContain("restart");
    });

    it("a service started outside the app: Restart and Stop disabled with the tooltip; Open logs and Copy details work", async () => {
      panel("device", "running_elsewhere");
      await within(region()).findByText("Running");
      for (const name of ["Restart", "Stop"]) {
        const b = within(region()).getByRole("button", { name });
        expect(b).toHaveAttribute("aria-disabled", "true");
        expect(b).toHaveAccessibleDescription("Started outside this app. Stop it where it was started.");
        await userEvent.click(b);
        await act(async () => b.blur());
        await act(async () => b.focus());
        expect(await screen.findByRole("tooltip")).toHaveTextContent("Started outside this app. Stop it where it was started.");
        await act(async () => b.blur());
      }
      expect(within(region()).getByRole("button", { name: "Open logs" })).toBeEnabled();
      expect(within(region()).getByRole("button", { name: "Copy details" })).toBeEnabled();
    });

    it("without `open_logs`: Open logs is disabled with 'The service writes no log file'", async () => {
      panel("device", variant("running", (s) => (s.actions = ["restart", "stop", "copy_details"])));
      await within(region()).findByText("Running");
      const b = within(region()).getByRole("button", { name: "Open logs" });
      expect(b).toHaveAttribute("aria-disabled", "true");
      expect(b).toHaveAccessibleDescription("The service writes no log file");
      await userEvent.click(b);
    });
  });
});

describe("the Start at login row", () => {
  it("on (health ok): the switch is on, the caption and the path tooltip (Device); no note", async () => {
    panel("device", "running", { path: "/Users/me/Library/LaunchAgents/dev.m80.m80d.plist" });
    await waitFor(() => expect(sw()).toBeChecked());
    expect(region()).toHaveTextContent("Start the MASS80 service when you log in");
    expect(sw()).toHaveAccessibleDescription("/Users/me/Library/LaunchAgents/dev.m80.m80d.plist");
    expect(region().querySelector("[class*=note]")).toBeNull();
  });

  it("Overview's compact row has no caption", async () => {
    panel("overview");
    await waitFor(() => expect(sw()).toBeChecked());
    expect(region()).not.toHaveTextContent("Start the MASS80 service when you log in");
  });

  it("off: the switch is off; flipping it sends set_login_item {enabled: true} and the knob shows it at once", async () => {
    const { lifecycle } = panel("device", "running", { enabled: false, health: "off" });
    await waitFor(() => expect(lifecycle.calls.map((c) => c.method)).toContain("loginItem"));
    await waitFor(() => expect(sw()).not.toBeChecked());
    const release = lifecycle.hold("setLoginItem");
    await userEvent.click(sw());
    expect(sw()).toBeChecked();
    expect(lifecycle.calls.find((c) => c.method === "setLoginItem")?.args).toEqual([true]);
    await act(async () => release());
    await waitFor(() => expect(sw()).toBeChecked());
  });

  it("a refused change: the toast, and the switch returns", async () => {
    const { lifecycle } = panel("device");
    await waitFor(() => expect(sw()).toBeChecked());
    lifecycle.fail("setLoginItem", { kind: "internal", message: "Permission denied (os error 13)" });
    await userEvent.click(sw());
    expect(await screen.findByText("Could not change Start at login: Permission denied (os error 13)")).toBeInTheDocument();
    await waitFor(() => expect(sw()).toBeChecked());
  });

  it("other_program: the note names the program in mono, with 'Use this app’s copy'", async () => {
    panel("device", "running", { health: "other_program", program: "/Users/me/.cargo/bin/m80d" });
    expect(await within(region()).findByText("/Users/me/.cargo/bin/m80d")).toBeInTheDocument();
    expect(region()).toHaveTextContent("Starts /Users/me/.cargo/bin/m80d, not this app’s copy.");
    expect(within(region()).getByRole("button", { name: "Use this app’s copy" })).toBeInTheDocument();
    expect(sw()).toBeChecked();
  });

  it("'Use this app’s copy' runs use_this_copy, then restart_service when it is offered; not when it is not", async () => {
    const a = panel("device", "running", { health: "other_program", program: "/x/m80d" });
    await userEvent.click(await within(region()).findByRole("button", { name: "Use this app’s copy" }));
    await waitFor(() => expect(a.lifecycle.calls.map((c) => c.method)).toEqual(expect.arrayContaining(["useThisCopy", "restart"])));
    a.unmount();
    const b = panel("device", variant("running", (s) => (s.actions = ["open_logs", "copy_details"])), { health: "other_program", program: "/x/m80d" });
    await userEvent.click(await within(region()).findByRole("button", { name: "Use this app’s copy" }));
    await waitFor(() => expect(b.lifecycle.calls.map((c) => c.method)).toContain("useThisCopy"));
    expect(b.lifecycle.calls.map((c) => c.method)).not.toContain("restart");
  });

  it("'Use this app’s copy' failing toasts and does not restart; the link is disabled while it runs", async () => {
    const { lifecycle } = panel("device", "running", { health: "other_program", program: "/x/m80d" });
    const link = await within(region()).findByRole("button", { name: "Use this app’s copy" });
    const release = lifecycle.hold("useThisCopy");
    await userEvent.click(link);
    expect(within(region()).getByRole("button", { name: "Use this app’s copy" })).toBeDisabled();
    lifecycle.fail("useThisCopy", { kind: "internal", message: "no m80d" });
    await act(async () => release());
    expect(await screen.findByText("Could not change Start at login: no m80d")).toBeInTheDocument();
    expect(lifecycle.calls.map((c) => c.method)).not.toContain("restart");
  });

  it("missing_program: a warning with 'Use this app’s copy'", async () => {
    panel("device", "running", { health: "missing_program" });
    expect(await within(region()).findByText(/Starts a program that is no longer there\./)).toBeInTheDocument();
    expect(within(region()).getByText("Warning:", { exact: false })).toBeInTheDocument();
    expect(within(region()).getByRole("button", { name: "Use this app’s copy" })).toBeInTheDocument();
  });

  it("blocked: the switch is on and a warning names System Settings (Windows: Task Manager)", async () => {
    const a = panel("device", "running", { health: "blocked" });
    expect(await within(region()).findByText("Turned off in System Settings → General → Login Items.")).toBeInTheDocument();
    expect(sw()).toBeChecked();
    a.unmount();
    panel("device", variant("running", (s) => (s.app.platform = "windows")), { health: "blocked" });
    expect(await within(region()).findByText("Turned off in Task Manager → Startup apps.")).toBeInTheDocument();
  });

  it.each([
    ["unsupported", "Not available on this system"],
    ["unknown", "Not available: this app’s copy of the service is missing."],
  ] as const)("%s: off and disabled, the caption (Device) and the tooltip say why", async (health, why) => {
    panel("device", "running", { health, enabled: false, supported: false });
    await waitFor(() => expect(sw()).toHaveAttribute("aria-disabled", "true"));
    expect(sw()).not.toBeChecked();
    expect(region()).toHaveTextContent(why);
    expect(sw()).toHaveAccessibleDescription(why);
    await userEvent.click(sw());
    expect(sw()).not.toBeChecked();
  });

  it("unsupported on Overview: no caption, the tooltip only", async () => {
    panel("overview", "running", { health: "unsupported", enabled: false, supported: false });
    await waitFor(() => expect(sw()).toHaveAttribute("aria-disabled", "true"));
    expect(region()).not.toHaveTextContent("Not available on this system");
    expect(sw()).toHaveAccessibleDescription("Not available on this system");
  });
});
