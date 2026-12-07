import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";
import { PageHeader } from "../components/PageHeader";
import { Overview } from "../features/overview/Overview";
import { ServiceError } from "../service/errors";
import type { Problem } from "../service/types";
import examples from "../../../../docs/contracts/lifecycle/fixtures/problems_examples.json";
import order from "../../../../docs/contracts/lifecycle/fixtures/problems_order.json";
import statusFixture from "../../../../docs/contracts/lifecycle/fixtures/ipc_status.json";
import notification from "../../../../docs/contracts/lifecycle/fixtures/ipc_problems_notification.json";
import notificationEmpty from "../../../../docs/contracts/lifecycle/fixtures/ipc_problems_notification_empty.json";
import { stateFixture } from "./demoData";
import { openRoute, showsOn, toastReason } from "./ProblemBanners";
import { renderLifecycle, variant } from "./testRender";
import type { ServiceLifecycle } from "./types";

const EX = examples as unknown as Record<string, Problem>;
const ALL = Object.values(EX);
const titles = () => within(screen.getByRole("list", { name: "Problems" })).getAllByRole("listitem").map((li) => li.getAttribute("aria-label"));
const idsToTitles = (ids: string[]) => ids.map((id) => EX[id]!.title);

/** A page with a header (the banners sit under it) on `route`. */
function page(route: string, problems: Problem[], state: string | ServiceLifecycle = "running", connected = true) {
  window.location.hash = `/${route}`;
  return renderLifecycle(<PageHeader title="Page" />, state, { problems, connected });
}

afterEach(() => {
  window.location.hash = "";
});

describe("problem banners (banner.md)", () => {
  it("Overview shows every problem: errors, warnings, then infos; within a severity newest first (problems_order.json)", async () => {
    const input = order.input as unknown as Problem[];
    window.location.hash = "/overview";
    renderLifecycle(<PageHeader title="Overview" />, "running", { problems: input });
    await screen.findByRole("list", { name: "Problems" });
    expect(titles()).toEqual(idsToTitles(order.sorted_ids));
  });

  it("each banner has the title, the detail , a severity word for screen readers and no dismiss button", async () => {
    const p = EX["link.port_busy"]!;
    page("overview", [p]);
    const li = await screen.findByRole("listitem", { name: p.title });
    expect(li).toHaveTextContent(p.title);
    expect(li).toHaveTextContent(p.detail);
    // a detail that is not cut needs no tooltip; the full text is in the banner either way
    expect(within(li).getByText("Error:")).toBeInTheDocument();
    expect(within(li).queryByRole("button", { name: /dismiss/i })).toBeNull();
    expect(within(li).queryAllByRole("button")).toHaveLength(0);
  });

  it("shows nothing above a service body (no service, no problems)", async () => {
    page("overview", ALL, "stopped_by_user", false);
    await new Promise((r) => setTimeout(r, 30));
    expect(screen.queryByRole("list", { name: "Problems" })).toBeNull();
  });

  it("follows the `problems` notification: the whole list each time; empty clears the stack", async () => {
    const { service } = page("overview", []);
    await new Promise((r) => setTimeout(r, 20));
    expect(screen.queryByRole("list", { name: "Problems" })).toBeNull();
    await act(async () => service.notify("problems", notification));
    expect(titles()).toEqual((notification.problems as Problem[]).map((p) => p.title));
    await act(async () => service.notify("problems", notificationEmpty));
    expect(screen.queryByRole("list", { name: "Problems" })).toBeNull();
  });

  it("starts from status.problems (ipc_status.json)", async () => {
    const fromStatus = statusFixture.result.problems as unknown as Problem[];
    page("overview", fromStatus);
    await screen.findByRole("list", { name: "Problems" });
    expect(titles()).toEqual(fromStatus.map((p) => p.title));
  });

  it("announces a newly set error once, in a polite live region (not the first list, not infos)", async () => {
    const { service } = page("overview", [EX["stats.disabled"]!]);
    await screen.findByRole("list", { name: "Problems" });
    const live = () => screen.getAllByRole("status").find((s) => s.getAttribute("aria-live") === "polite" && s.className.includes("sr"))!;
    expect(live()).toHaveTextContent("");
    await act(async () => service.notify("problems", { problems: [EX["stats.disabled"]!, EX["link.port_busy"]!] }));
    expect(live()).toHaveTextContent(`Error: ${EX["link.port_busy"]!.title}`);
  });

  describe("which page shows which problem", () => {
    const shown = (route: string) => ALL.filter((p) => showsOn(p, route)).map((p) => p.id);
    const errors = ALL.filter((p) => p.severity === "error").map((p) => p.id);
    it("Overview shows all; every page shows the errors", () => {
      expect(shown("overview")).toHaveLength(ALL.length);
      for (const r of ["device", "files", "profiles", "stats", "appearance", "deck", "plugins", "sleep"]) {
        for (const e of errors) expect(shown(r), r).toContain(e);
      }
    });
    it("Device shows devices, time and service; Files files; Computers profile; Stats stats", () => {
      expect(shown("device").filter((i) => !errors.includes(i)).sort()).toEqual(["devices.safe_mode", "fw.unconfirmed", "service.log_file", "time.sync_refused"]);
      expect(shown("files").filter((i) => !errors.includes(i)).sort()).toEqual(["files.card_full", "files.no_card"]);
      expect(shown("profiles").filter((i) => !errors.includes(i))).toEqual([]);
      expect(shown("stats").filter((i) => !errors.includes(i))).toEqual(["stats.disabled"]);
      expect(shown("appearance").filter((i) => !errors.includes(i))).toEqual([]);
    });
    it("renders that on the page", async () => {
      page("files", [EX["files.no_card"]!, EX["stats.disabled"]!, EX["time.sync_refused"]!, EX["files.card_full"]!]);
      await screen.findByRole("list", { name: "Problems" });
      expect(titles().sort()).toEqual([EX["files.no_card"]!.title, EX["files.card_full"]!.title].sort());
    });
  });

  it("shows at most three on a page other than Overview, then '<n> more on Overview' (a link to Overview)", async () => {
    const many: Problem[] = [1, 2, 3, 4, 5].map((n) => ({ ...EX["link.port_busy"]!, id: `link.port_${n}`, title: `Problem ${n}`, since_ms: 1000 + n, action: undefined }));
    page("files", many);
    await screen.findByRole("list", { name: "Problems" });
    expect(titles()).toEqual(["Problem 5", "Problem 4", "Problem 3"]);
    await userEvent.click(screen.getByRole("button", { name: "2 more on Overview" }));
    expect(window.location.hash).toBe("#/overview");
  });

  it("Overview shows all of them, with no 'more' link", async () => {
    const many: Problem[] = [1, 2, 3, 4, 5].map((n) => ({ ...EX["link.port_busy"]!, id: `link.port_${n}`, title: `Problem ${n}`, since_ms: 1000 + n, action: undefined }));
    page("overview", many);
    await screen.findByRole("list", { name: "Problems" });
    expect(titles()).toHaveLength(5);
    expect(screen.queryByRole("button", { name: /more on Overview/ })).toBeNull();
  });
});

describe("problem actions", () => {
  it("open navigates to the page (the contract's names to this app's routes; an unknown one: Overview)", async () => {
    page("overview", [EX["files.card_full"]!]);
    await userEvent.click(await screen.findByRole("button", { name: "Open Files" }));
    expect(window.location.hash).toBe("#/files");
    expect(openRoute("device")).toBe("device");
    expect(openRoute("computers")).toBe("profiles");
    expect(openRoute("display_sleep")).toBe("sleep");
    expect(openRoute("quick_actions")).toBe("deck");
    expect(openRoute("nowhere")).toBe("overview");
  });

  it("the label is the service's own", async () => {
    const p = { ...EX["files.card_full"]!, action: { kind: "open" as const, target: "files", label: "Look at the card" } };
    page("overview", [p]);
    expect(await screen.findByRole("button", { name: "Look at the card" })).toBeInTheDocument();
  });

  it("call sends the method of the problem's area with its params, disabled while it runs, then the toast 'Done'", async () => {
    const { service } = page("overview", [EX["time.sync_refused"]!]);
    const release = service.hold("problemCall");
    await userEvent.click(await screen.findByRole("button", { name: "Try again" }));
    expect(screen.getByRole("button", { name: "Try again" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "Try again" })).toHaveAttribute("aria-busy", "true");
    await act(async () => release());
    expect(await screen.findByText("Done")).toBeInTheDocument();
    expect(service.callsOf("problemCall")).toEqual([["time.sync", {}]]);
    expect(screen.getByRole("button", { name: "Try again" })).toBeEnabled();
  });

  it("a failed call toasts '<label> failed: <reason>' with the reason as a lower-case fragment", async () => {
    const { service } = page("overview", [EX["time.sync_refused"]!]);
    service.fail("problemCall", ServiceError.rpc(-32002, "timeout"));
    await userEvent.click(await screen.findByRole("button", { name: "Try again" }));
    expect(await screen.findByText("Try again failed: the keyboard did not answer in time")).toBeInTheDocument();
    expect(toastReason(ServiceError.rpc(-32000, "x"))).toBe("the keyboard is not connected");
    // only the first letter of an ordinary first word is lowered, one final full stop dropped; names and paths stay
    expect(toastReason(ServiceError.rpc(-32004, "Studio Mac said no."))).toBe("local file problem: Studio Mac said no");
    expect(toastReason(new ServiceError("internal", "UTC offset is wrong."))).toBe("UTC offset is wrong");
    expect(toastReason(new ServiceError("internal", "Studio Mac refused."))).toBe("Studio Mac refused");
    expect(toastReason(new ServiceError("internal", "/dev/cu.usbmodem1101 is busy.."))).toBe("/dev/cu.usbmodem1101 is busy.");
  });

  it("a call outside the problem's own area is not shown and never sent", async () => {
    const bad = { ...EX["time.sync_refused"]!, action: { kind: "call" as const, target: "files.delete", params: {}, label: "Try again" } };
    const { service } = page("overview", [bad]);
    await screen.findByRole("listitem", { name: bad.title });
    expect(screen.queryByRole("button", { name: "Try again" })).toBeNull();
    expect(service.callsOf("problemCall")).toEqual([]);
  });

  it("app runs restart_service or reveals the log", async () => {
    const restart = { ...EX["service.log_file"]!, id: "service.a", title: "A", action: { kind: "app" as const, target: "restart_service", label: "Restart" } };
    const logs = { ...EX["service.log_file"]!, id: "service.b", title: "B", action: { kind: "app" as const, target: "open_logs", label: "Show log" } };
    const { lifecycle } = page("overview", [restart, logs]);
    await userEvent.click(await screen.findByRole("button", { name: "Restart" }));
    await userEvent.click(screen.getByRole("button", { name: "Show log" }));
    const calls = lifecycle.calls.map((c) => [c.method, ...c.args]);
    expect(calls).toContainEqual(["restart"]);
    expect(calls).toContainEqual(["reveal", "log"]);
  });
});

describe("notices (Overview only, while the service runs)", () => {
  const overview = (state: string | ServiceLifecycle) => {
    window.location.hash = "/overview";
    return renderLifecycle(<Overview />, state);
  };

  it("first run: 'Keep it on' acknowledges", async () => {
    const { lifecycle } = overview("running_first_run");
    const li = await screen.findByRole("listitem", { name: "The MASS80 service now starts when you log in" });
    expect(li).toHaveTextContent("So the keyboard keeps its clock, stats and Quick Actions even when this app is closed. You can change this under Start at login.");
    expect(within(li).getByRole("button", { name: "Keep it on" })).toHaveClass("primary");
    await userEvent.click(within(li).getByRole("button", { name: "Keep it on" }));
    expect(lifecycle.calls.map((c) => c.method)).toContain("ackNotice");
    await waitFor(() => expect(screen.queryByRole("listitem", { name: /now starts when you log in/ })).toBeNull());
    expect(lifecycle.calls.some((c) => c.method === "setLoginItem")).toBe(false);
  });

  it("first run: 'Turn off' sends set_login_item {enabled: false}, then acknowledges", async () => {
    const { lifecycle } = overview("running_first_run");
    await userEvent.click(await screen.findByRole("button", { name: "Turn off" }));
    await waitFor(() => expect(lifecycle.calls.map((c) => c.method).filter((m) => m === "setLoginItem" || m === "ackNotice")).toEqual(["setLoginItem", "ackNotice"]));
    expect(lifecycle.calls.find((c) => c.method === "setLoginItem")?.args).toEqual([false]);
  });

  it("first run: 'Turn off' failing toasts and the notice stays", async () => {
    const { lifecycle } = overview("running_first_run");
    lifecycle.fail("setLoginItem", { kind: "internal", message: "Permission denied (os error 13)" });
    await userEvent.click(await screen.findByRole("button", { name: "Turn off" }));
    expect(await screen.findByText("Could not change Start at login: Permission denied (os error 13)")).toBeInTheDocument();
    expect(screen.getByRole("listitem", { name: /now starts when you log in/ })).toBeInTheDocument();
    expect(lifecycle.calls.some((c) => c.method === "ackNotice")).toBe(false);
  });

  it("repaired: 'Dismiss' acknowledges", async () => {
    const lc = variant("running", (s) => (s.notice = "login_item_repaired"));
    const { lifecycle } = overview(lc);
    const li = await screen.findByRole("listitem", { name: "Start at login was updated" });
    expect(li).toHaveTextContent("This app was moved, so Start at login now starts the service from its new place.");
    await userEvent.click(within(li).getByRole("button", { name: "Dismiss" }));
    expect(lifecycle.calls.map((c) => c.method)).toContain("ackNotice");
    await waitFor(() => expect(screen.queryByRole("listitem", { name: "Start at login was updated" })).toBeNull());
  });

  it("incident: the reason, the time, 'Show details' opens the details view for it, 'Dismiss' dismisses", async () => {
    const lc = stateFixture("running_after_crash");
    const { lifecycle } = overview(lc);
    const li = await screen.findByRole("listitem", { name: "The MASS80 service quit unexpectedly and was restarted" });
    expect(li).toHaveTextContent(lc.incident!.reason.text);
    const d = new Date(lc.incident!.at_ms!);
    expect(li).toHaveTextContent(`${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`);
    await userEvent.click(within(li).getByRole("button", { name: "Show details" }));
    const dlg = await screen.findByRole("dialog", { name: "What happened" });
    expect(within(dlg).getByText(lc.incident!.reason.text)).toBeInTheDocument();
    expect(within(dlg).getByText("signal 11 (SIGSEGV)")).toBeInTheDocument();
    await userEvent.click(within(dlg).getByRole("button", { name: "Close" }));
    await userEvent.click(within(li).getByRole("button", { name: "Dismiss" }));
    expect(lifecycle.calls.map((c) => c.method)).toContain("dismissIncident");
    await waitFor(() => expect(screen.queryByRole("listitem", { name: /quit unexpectedly and was restarted/ })).toBeNull());
  });

  it("incident found at start (at_ms null): says it happened while the app was closed, no time; details say so", async () => {
    const lc = variant("running_after_crash", (s) => (s.incident = { ...s.incident!, at_ms: null }));
    overview(lc);
    const li = await screen.findByRole("listitem", { name: /quit unexpectedly and was restarted/ });
    expect(li).toHaveTextContent(`${lc.incident!.reason.text} It happened while this app was closed.`);
    await userEvent.click(within(li).getByRole("button", { name: "Show details" }));
    expect(within(await screen.findByRole("dialog")).getByText("While this app was closed")).toBeInTheDocument();
  });

  it("notices come after the warnings and before the infos", async () => {
    window.location.hash = "/overview";
    renderLifecycle(<Overview />, "running_first_run", { problems: [EX["stats.disabled"]!, EX["files.card_full"]!] });
    await screen.findByRole("list", { name: "Problems" });
    expect(titles()).toEqual([EX["files.card_full"]!.title, "The MASS80 service now starts when you log in", EX["stats.disabled"]!.title]);
  });

  it("not on other pages", async () => {
    window.location.hash = "/files";
    renderLifecycle(<PageHeader title="Files" />, "running_first_run");
    await new Promise((r) => setTimeout(r, 30));
    expect(screen.queryByRole("list", { name: "Problems" })).toBeNull();
  });
});
