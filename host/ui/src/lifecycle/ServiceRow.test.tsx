import { act, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { Sidebar } from "../components/Sidebar";
import { ROUTES } from "../routes";
import { stateFixture } from "./demoData";
import { serviceState } from "./ServiceRow";
import { renderLifecycle, variant } from "./testRender";

// The words and dots of sidebar.md "States", for every fixture state.
const ROWS: [string, string, string][] = [
  ["checking", "off", "Connecting to the service"],
  ["starting", "off", "Starting the service"],
  ["running", "ok", "Service running"],
  ["not_responding", "warn", "Service not responding"],
  ["stopped_by_user", "off", "Service stopped"],
  ["failed_to_start_config", "error", "Service did not start"],
  ["failed_to_start_not_found", "error", "Service did not start"],
  ["crashed_gave_up", "error", "Service quit unexpectedly"],
  ["restarting", "off", "Restarting the service"],
  ["wrong_version_own", "warn", "Service needs a restart"],
  ["wrong_version_elsewhere", "warn", "Service cannot be used"],
];

describe("serviceState (the sidebar row)", () => {
  it.each(ROWS)("%s: %s dot, %s", (name, dot, word) => {
    const s = stateFixture(name);
    expect(serviceState(s.state, { managed: s.managed, stopping: s.stopping })).toMatchObject({ dot, word });
  });

  it("shows the version only while running, and 'Stopping the service' while a stop runs", () => {
    const s = stateFixture("running");
    expect(serviceState("running", { version: s.service!.version })).toEqual({ dot: "ok", word: "Service running", version: s.service!.version });
    expect(serviceState("running", { stopping: true, version: "0.4.1" })).toEqual({ dot: "off", word: "Stopping the service", version: null });
    expect(serviceState("stopped", { version: "0.4.1" }).version).toBeNull();
  });
});

describe("ServiceRow in the sidebar", () => {
  const row = () => screen.getByRole("status", { name: "Service" });
  const side = () => <Sidebar routes={ROUTES} current="overview" onOpen={() => {}} />;

  it.each(ROWS.filter(([n]) => n !== "running" && n !== "checking"))("%s shows %s's words while the connection is down", async (name, _dot, word) => {
    renderLifecycle(side(), name, { connected: false });
    expect(await screen.findByText(word)).toBeInTheDocument();
    expect(row()).toHaveTextContent(word);
  });

  it("running shows the service's version; a confirmed connection is needed for it", async () => {
    const lc = stateFixture("running");
    renderLifecycle(side(), "running");
    expect(await screen.findByText("Service running")).toBeInTheDocument();
    expect(row()).toHaveTextContent(lc.service!.version);
  });

  it("says 'Connecting to the service' while the Supervisor says running but the connection is not confirmed", async () => {
    renderLifecycle(side(), "running", { connected: false });
    expect(await screen.findByText("Connecting to the service")).toBeInTheDocument();
  });

  it("says 'Stopping the service' while a stop runs, and follows the events", async () => {
    const { lifecycle } = renderLifecycle(side(), "running");
    await screen.findByText("Service running");
    await act(async () => lifecycle.set({ ...stateFixture("running"), stopping: true, actions: [] }));
    expect(row()).toHaveTextContent("Stopping the service");
    await act(async () => lifecycle.set(variant("stopped_by_user", () => {})));
    expect(row()).toHaveTextContent("Service stopped");
  });
});
