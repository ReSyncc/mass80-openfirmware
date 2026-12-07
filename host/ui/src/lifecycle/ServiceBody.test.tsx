import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import { Overview } from "../features/overview/Overview";
import { ServiceError } from "../service/errors";
import { stateFixture } from "./demoData";
import { renderLifecycle, variant } from "./testRender";
import type { LoginItem, ServiceLifecycle } from "./types";

// A page whose service is not running shows the service body of the state: renders on Overview with the connection down.
const body = (state: string | ServiceLifecycle, login: Partial<LoginItem> = {}) =>
  renderLifecycle(<Overview />, state, { connected: false }, login);
// The buttons of the body (`.btn`), and its links (the other buttons of the section: Show details, Copy details, Turn off).
const buttonNames = () => [...document.querySelectorAll("section button.btn")].map((b) => b.textContent!.trim());
const linkNames = () => [...document.querySelectorAll("section button:not(.btn)")].map((b) => b.textContent!.trim());
const para = (text: string) => screen.getByText((_, el) => el?.tagName === "P" && el.textContent!.includes(text));

const FOOT_TEXT = "Or start it from a terminal with m80d run. This window reconnects by itself.";
const MEANS = "The keyboard keeps working, but stats, Quick Actions, time sync and file transfers need the service.";

describe("the service body, state by state (states.md)", () => {
  it("starting: title and sentence, nothing else", async () => {
    body("starting");
    expect(await screen.findByRole("heading", { name: "Starting the MASS80 service…" })).toBeInTheDocument();
    expect(screen.getByText("This takes a few seconds.")).toBeInTheDocument();
    expect(buttonNames()).toEqual([]);
    expect(screen.queryByText(/Start at login is/)).toBeNull();
  });

  it("restarting after an unexpected end: the incident's sentence, then 'The app is starting it again.'", async () => {
    const lc = stateFixture("restarting");
    body(lc);
    expect(await screen.findByRole("heading", { name: "Restarting the MASS80 service…" })).toBeInTheDocument();
    expect(screen.getByText(`${lc.incident!.reason.text} The app is starting it again.`)).toBeInTheDocument();
    expect(buttonNames()).toEqual([]);
  });

  it("restarting after Restart (no unrecovered incident): 'This takes a few seconds.'", async () => {
    body(variant("restarting", (s) => (s.incident = null)));
    await screen.findByRole("heading", { name: "Restarting the MASS80 service…" });
    expect(screen.getByText("This takes a few seconds.")).toBeInTheDocument();
  });

  it("stopped: the reason, what it means, Start (primary) and Open logs, the links, the foot line", async () => {
    const lc = stateFixture("stopped_by_user");
    body(lc);
    expect(await screen.findByRole("heading", { name: "The MASS80 service is stopped." })).toBeInTheDocument();
    expect(para(`${lc.reason!.text} ${MEANS}`)).toBeInTheDocument();
    expect(buttonNames()).toEqual(["Start the service", "Open logs"]);
    expect(linkNames()).toEqual(["Show details", "Copy details", "Turn off"]);
    expect(screen.getByRole("button", { name: "Start the service" })).toHaveClass("primary");
    expect(para(FOOT_TEXT)).toBeInTheDocument();
    expect(screen.getByText("m80d run")).toHaveClass(/mono/);
  });

  it("did not start (a bad configuration): the reason, the service's message in a mono block, Try again, Show the configuration file, Open logs", async () => {
    const lc = stateFixture("failed_to_start_config");
    body(lc);
    expect(await screen.findByRole("heading", { name: "The MASS80 service did not start." })).toBeInTheDocument();
    expect(screen.getByText(lc.reason!.text)).toBeInTheDocument();
    expect(screen.getByText(lc.reason!.detail!, { normalizer: (s) => s })).toBeInTheDocument();
    expect(buttonNames()).toEqual(["Try again", "Show the configuration file", "Open logs"]);
    expect(linkNames()).toEqual(["Show details", "Copy details", "Turn off"]);
    expect(screen.getByRole("button", { name: "Try again" })).toHaveClass("primary");
    expect(para(FOOT_TEXT)).toBeInTheDocument();
  });

  it("did not start (not_found): only Try again and Copy details, no Show details, no Open logs", async () => {
    const lc = stateFixture("failed_to_start_not_found");
    body(lc);
    expect(await screen.findByRole("heading", { name: "The MASS80 service did not start." })).toBeInTheDocument();
    expect(screen.getByText(lc.reason!.text)).toBeInTheDocument();
    expect(buttonNames()).toEqual(["Try again"]);
    expect(linkNames()).toEqual(["Copy details", "Turn off"]);
  });

  it("quit unexpectedly, the app gave up: the sentence about the crash loop and Try again", async () => {
    const lc = stateFixture("crashed_gave_up");
    body(lc);
    expect(await screen.findByRole("heading", { name: "The MASS80 service quit unexpectedly." })).toBeInTheDocument();
    expect(
      screen.getByText(`${lc.reason!.text} It stopped 3 times within a minute, so the app stopped restarting it.`),
    ).toBeInTheDocument();
    expect(buttonNames()).toEqual(["Try again", "Open logs"]);
    expect(linkNames()).toEqual(["Show details", "Copy details", "Turn off"]);
  });

  it("quit unexpectedly, a service started outside the app: 'Start the service' and the sentence about outside", async () => {
    const lc = variant("crashed_gave_up", (s) => (s.restarts = { ...s.restarts, gave_up: false }));
    body(lc);
    await screen.findByRole("heading", { name: "The MASS80 service quit unexpectedly." });
    expect(screen.getByText(`${lc.reason!.text} It was started outside this app, so the app did not restart it.`)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Start the service" })).toHaveClass("primary");
  });

  it("not responding (own): Restart primary, Stop and Open logs, the foot line, no Start at login line", async () => {
    const lc = stateFixture("not_responding");
    body(lc);
    expect(await screen.findByRole("heading", { name: "The MASS80 service is not responding." })).toBeInTheDocument();
    expect(screen.getByText(lc.reason!.text)).toBeInTheDocument();
    expect(buttonNames()).toEqual(["Restart the service", "Stop the service", "Open logs"]);
    expect(linkNames()).toEqual(["Show details", "Copy details"]);
    expect(screen.getByText("This window reconnects when the service answers again.")).toBeInTheDocument();
    expect(screen.queryByText(/Start at login is/)).toBeNull();
  });

  it("not responding, started outside the app: 'the app leaves it alone' and Open logs only", async () => {
    const lc = variant("not_responding", (s) => {
      s.managed = "elsewhere";
      s.actions = ["open_logs", "copy_details"];
    });
    body(lc);
    await screen.findByRole("heading", { name: "The MASS80 service is not responding." });
    expect(screen.getByText(`${lc.reason!.text} It was started outside this app, so the app leaves it alone.`)).toBeInTheDocument();
    expect(buttonNames()).toEqual(["Open logs"]);
    expect(linkNames()).toEqual(["Show details", "Copy details"]);
  });

  it("cannot be used (own): Restart it to use this app's version, with that version", async () => {
    const lc = stateFixture("wrong_version_own");
    body(lc);
    expect(await screen.findByRole("heading", { name: "This app cannot use the running MASS80 service." })).toBeInTheDocument();
    expect(para(`${lc.reason!.text} Restart it to use this app’s version, ${lc.app.m80d_version}.`)).toBeInTheDocument();
    expect(buttonNames()).toEqual(["Restart the service", "Open logs"]);
    expect(linkNames()).toEqual(["Show details", "Copy details", "Turn off"]);
    expect(screen.queryByText(/Or start it from a terminal/)).toBeNull();
    expect(screen.getByText(/Start at login is on\./)).toBeInTheDocument();
  });

  it("cannot be used (own): the running service's version inside the reason sentence is Geist Mono, the sentence unchanged", async () => {
    const lc = stateFixture("wrong_version_own");
    body(lc);
    await screen.findByRole("heading", { name: "This app cannot use the running MASS80 service." });
    const running = screen.getByText(lc.service!.version);
    expect(running.className).toMatch(/mono/);
    const app = screen.getByText(lc.app.m80d_version!);
    expect(app.className).toBe(running.className); // the same face as the app's own version beside it
    expect(para(lc.reason!.text)).toBeInTheDocument(); // the words are not changed
  });

  it("cannot be used (elsewhere): it runs from the service's program, Stop it and the app starts its own", async () => {
    const lc = stateFixture("wrong_version_elsewhere");
    body(lc);
    await screen.findByRole("heading", { name: "This app cannot use the running MASS80 service." });
    expect(para(`It runs from ${lc.service!.exe}, outside this app. Stop it, and this app starts its own.`)).toBeInTheDocument();
    expect(buttonNames()).toEqual(["Open logs"]);
    expect(linkNames()).toEqual(["Show details", "Copy details", "Turn off"]);
  });

  it("a service message from the app (source 'app') follows the sentence instead of a mono block", async () => {
    const lc = variant("failed_to_start_config", (s) => {
      s.reason = { ...s.reason!, kind: "no_answer", source: "app", detail: "It runs as process 4242 but does not answer." };
    });
    body(lc);
    await screen.findByRole("heading", { name: "The MASS80 service did not start." });
    expect(screen.getByText(`${lc.reason!.text} It runs as process 4242 but does not answer.`)).toBeInTheDocument();
    expect(document.querySelector("pre")).toBeNull();
  });

  it("checking: one line 'Connecting to the MASS80 service' after 300 ms, no buttons", async () => {
    body("checking");
    expect(screen.queryByText("Connecting to the MASS80 service")).toBeNull();
    expect(await screen.findByText("Connecting to the MASS80 service")).toBeInTheDocument();
    expect(document.querySelectorAll("button")).toHaveLength(0);
  });

  it("`running` without a confirmed connection: the body stays empty for 300 ms, then the same line", async () => {
    body("running");
    await new Promise((r) => setTimeout(r, 100));
    expect(screen.queryByText("Connecting to the MASS80 service")).toBeNull();
    expect(await screen.findByText("Connecting to the MASS80 service")).toBeInTheDocument();
  });

  it("offers nothing the bridge did not offer: no actions, no buttons", async () => {
    body(variant("stopped_by_user", (s) => (s.actions = [])));
    await screen.findByRole("heading", { name: "The MASS80 service is stopped." });
    expect(buttonNames()).toEqual([]);
    expect(linkNames()).toEqual(["Turn off"]);
  });
});

describe("the buttons call their commands", () => {
  it("Start the service → start_service, and the body follows the state it reports", async () => {
    const { lifecycle } = body("stopped_by_user");
    lifecycle.after.start = stateFixture("starting");
    await userEvent.click(await screen.findByRole("button", { name: "Start the service" }));
    expect(lifecycle.calls.map((c) => c.method)).toContain("start");
    expect(await screen.findByRole("heading", { name: "Starting the MASS80 service…" })).toBeInTheDocument();
  });

  it("Try again → start_service; Restart the service → restart_service; Stop the service → stop_service", async () => {
    const a = body("failed_to_start_config");
    await userEvent.click(await screen.findByRole("button", { name: "Try again" }));
    expect(a.lifecycle.calls.filter((c) => c.method === "start")).toHaveLength(1);
    a.unmount();
    const b = body("not_responding");
    await userEvent.click(await screen.findByRole("button", { name: "Restart the service" }));
    expect(b.lifecycle.calls.map((c) => c.method)).toContain("restart");
    b.unmount();
    const c = body("not_responding");
    await userEvent.click(await screen.findByRole("button", { name: "Stop the service" }));
    expect(c.lifecycle.calls.map((x) => x.method)).toContain("stop");
  });

  it("Open logs and Show the configuration file → reveal; a failed reveal toasts the message", async () => {
    const { lifecycle } = body("failed_to_start_config");
    await userEvent.click(await screen.findByRole("button", { name: "Open logs" }));
    await userEvent.click(screen.getByRole("button", { name: "Show the configuration file" }));
    expect(lifecycle.calls.filter((c) => c.method === "reveal").map((c) => c.args[0])).toEqual(["log", "config"]);
    lifecycle.fail("reveal", { kind: "internal", message: "the service writes no log file" });
    await userEvent.click(screen.getByRole("button", { name: "Open logs" }));
    expect(await screen.findByText("Could not open the logs: the service writes no log file")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Show the configuration file" }));
    expect(await screen.findByText("Could not show the configuration file: the service writes no log file")).toBeInTheDocument();
  });

  it("Copy details → service_details' text through the copy function, and the toast 'Details copied'", async () => {
    const { lifecycle, copied } = body("crashed_gave_up");
    await userEvent.click(await screen.findByRole("button", { name: "Copy details" }));
    await waitFor(() => expect(copied).toEqual([lifecycle.detailsText]));
    expect(lifecycle.detailsText).not.toBe("");
    expect(await screen.findByText("Details copied")).toBeInTheDocument();
  });

  it("buttons are disabled while a command runs", async () => {
    const { lifecycle } = body("stopped_by_user");
    const release = lifecycle.hold("start");
    await userEvent.click(await screen.findByRole("button", { name: "Start the service" }));
    expect(screen.getByRole("button", { name: "Open logs" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "Start the service" })).toBeDisabled();
    await act(async () => release());
  });
});

describe("Show details (the details view)", () => {
  it("opens 'What happened' with the reason, WHEN, EXIT, the service's message and the last 50 log lines", async () => {
    const lc = stateFixture("failed_to_start_config");
    const { lifecycle } = body(lc);
    await userEvent.click(await screen.findByRole("button", { name: "Show details" }));
    const dlg = await screen.findByRole("dialog", { name: "What happened" });
    expect(lifecycle.calls.find((c) => c.method === "log")?.args).toEqual([50]);
    expect(within(dlg).getByText(lc.reason!.text)).toBeInTheDocument();
    expect(within(dlg).getByText("When")).toBeInTheDocument();
    expect(within(dlg).getByText("code 4")).toBeInTheDocument();
    expect(within(dlg).getByRole("region", { name: "Service message" })).toHaveTextContent("TOML parse error at line 3");
    const log = await within(dlg).findByRole("log", { name: "Last lines of the log" });
    expect(log).toHaveTextContent(lifecycle.logTail.lines[0]!.replace(/\s+/g, " "));
    expect(within(dlg).getByText(/~\/Library\/Logs\/m80d\.log/)).toBeInTheDocument();
    expect(within(dlg).getByRole("button", { name: "Close" })).toHaveFocus();
  });

  it("shows the exit in the Windows form and PROTOCOL for a wrong version; leaves EXIT out without an exit", async () => {
    const lc = variant("crashed_gave_up", (s) => {
      s.app.platform = "windows";
      s.reason = { ...s.reason!, exit: { code: 0xc0000005, name: "access violation" } };
    });
    const a = body(lc);
    await userEvent.click(await screen.findByRole("button", { name: "Show details" }));
    expect(within(await screen.findByRole("dialog")).getByText("code 0xC0000005 (access violation)")).toBeInTheDocument();
    a.unmount();
    const w = stateFixture("wrong_version_own");
    body(w);
    await userEvent.click(await screen.findByRole("button", { name: "Show details" }));
    const dlg = await screen.findByRole("dialog");
    expect(within(dlg).getByText(`service ${w.service!.api_major} · this app ${w.app.api_major}`)).toBeInTheDocument();
    expect(within(dlg).queryByText("Exit")).toBeNull();
  });

  it("with no log file: one muted line and no Open logs; Copy details keeps the dialog open; Escape and Close close it", async () => {
    const { lifecycle, copied } = body("stopped_by_user");
    lifecycle.logTail = { path: "", exists: false, lines: [], truncated: false };
    await userEvent.click(await screen.findByRole("button", { name: "Show details" }));
    const dlg = await screen.findByRole("dialog", { name: "What happened" });
    expect(await within(dlg).findByText("The service writes no log file.")).toBeInTheDocument();
    expect(within(dlg).queryByRole("button", { name: "Open logs" })).toBeNull();
    await userEvent.click(within(dlg).getByRole("button", { name: "Copy details" }));
    await waitFor(() => expect(copied).toHaveLength(1));
    expect(screen.getByRole("dialog")).toBeInTheDocument();
    await userEvent.keyboard("{Escape}");
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    await userEvent.click(screen.getByRole("button", { name: "Show details" }));
    await userEvent.click(within(await screen.findByRole("dialog")).getByRole("button", { name: "Close" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  });

  it("Escape closes it while Copy details is still running (its button is disabled then)", async () => {
    const { lifecycle } = body("stopped_by_user");
    lifecycle.details = () => new Promise<string>(() => {});
    await userEvent.click(await screen.findByRole("button", { name: "Show details" }));
    const dlg = await screen.findByRole("dialog");
    await userEvent.click(within(dlg).getByRole("button", { name: "Copy details" }));
    await waitFor(() => expect(within(dlg).getByRole("button", { name: "Copy details" })).toBeDisabled());
    await userEvent.keyboard("{Escape}");
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  });

  it("does not change while open, even when the state does", async () => {
    const { lifecycle } = body("failed_to_start_config");
    await userEvent.click(await screen.findByRole("button", { name: "Show details" }));
    const dlg = await screen.findByRole("dialog");
    const before = dlg.textContent;
    await act(async () => lifecycle.set(stateFixture("starting")));
    expect(screen.getByRole("dialog").textContent).toBe(before);
  });
});

// The Start at login line closes the body in stopped, failed_to_start, crashed and wrong_version (both forms).
describe("the Start at login line", () => {
  const LINE_STATES = ["stopped_by_user", "failed_to_start_config", "crashed_gave_up", "wrong_version_own", "wrong_version_elsewhere"];
  const NO_LINE_STATES = ["starting", "restarting", "not_responding"];

  it.each(LINE_STATES)("%s has it", async (name) => {
    body(name);
    expect(await screen.findByText(/Start at login is on\./)).toBeInTheDocument();
  });

  it.each(NO_LINE_STATES)("%s has none", async (name) => {
    body(name);
    await screen.findByRole("heading");
    expect(screen.queryByText(/Start at login is/)).toBeNull();
  });

  it("on: 'Turn off' calls set_login_item {enabled: false}, then the line shows the new state", async () => {
    const { lifecycle } = body("stopped_by_user");
    await userEvent.click(await screen.findByRole("button", { name: "Turn off" }));
    expect(lifecycle.calls.find((c) => c.method === "setLoginItem")?.args).toEqual([false]);
    expect(await screen.findByText(/Start at login is off\./)).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Turn on" }));
    expect(lifecycle.calls.filter((c) => c.method === "setLoginItem").map((c) => c.args[0])).toEqual([false, true]);
    expect(await screen.findByText(/Start at login is on\./)).toBeInTheDocument();
  });

  it("the link is disabled while the change runs; an error toasts and the line stays", async () => {
    const { lifecycle } = body("stopped_by_user");
    await screen.findByText(/Start at login is on\./);
    const release = lifecycle.hold("setLoginItem");
    await userEvent.click(screen.getByRole("button", { name: "Turn off" }));
    expect(screen.getByRole("button", { name: "Turn off" })).toBeDisabled();
    lifecycle.fail("setLoginItem", { kind: "internal", message: "Permission denied (os error 13)" });
    await act(async () => release());
    expect(await screen.findByText("Could not change Start at login: Permission denied (os error 13)")).toBeInTheDocument();
    expect(screen.getByText(/Start at login is on\./)).toBeInTheDocument();
  });

  it("off: 'Start at login is off.' with 'Turn on'", async () => {
    body("stopped_by_user", { enabled: false, health: "off" });
    expect(await screen.findByText(/Start at login is off\./)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Turn on" })).toBeInTheDocument();
  });

  it.each([
    ["other_program", /Start at login is on\./],
    ["missing_program", /Start at login is on\./],
  ] as const)("%s counts as on", async (health, line) => {
    body("stopped_by_user", { health });
    expect(await screen.findByText(line)).toBeInTheDocument();
  });

  it("blocked: 'turned off in System Settings' (Windows: Task Manager), no link", async () => {
    const mac = body("stopped_by_user", { health: "blocked" });
    expect(await screen.findByText("Start at login is turned off in System Settings.")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /Turn o/ })).toBeNull();
    mac.unmount();
    body(variant("stopped_by_user", (s) => (s.app.platform = "windows")), { health: "blocked" });
    expect(await screen.findByText("Start at login is turned off in Task Manager.")).toBeInTheDocument();
  });

  it.each(["unsupported", "unknown"] as const)("%s: no line", async (health) => {
    body("stopped_by_user", { health });
    await screen.findByRole("heading", { name: "The MASS80 service is stopped." });
    await new Promise((r) => setTimeout(r, 20));
    expect(screen.queryByText(/Start at login is/)).toBeNull();
  });
});

describe("the page comes back by itself", () => {
  it("recovers when the service is confirmed again", async () => {
    const { service, lifecycle } = body("stopped_by_user");
    await screen.findByRole("heading", { name: "The MASS80 service is stopped." });
    await act(async () => {
      lifecycle.set(stateFixture("running"));
      service.setConnected(true);
    });
    expect(await screen.findByRole("heading", { name: "Keyboard" })).toBeInTheDocument();
    expect(screen.queryByText("The MASS80 service is stopped.")).toBeNull();
  });

  it("an error from `state()` leaves the page on the connecting line instead of crashing", async () => {
    const lifecycle = renderLifecycle(<Overview />, "running", { connected: false });
    lifecycle.lifecycle.fail("state", new ServiceError("internal", "x"));
    expect(await screen.findByText("Connecting to the MASS80 service")).toBeInTheDocument();
  });
});
