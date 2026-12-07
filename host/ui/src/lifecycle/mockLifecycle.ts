import type { LifecycleClient } from "./client";
import { detailsFixture, loginItemFixture, logFixture, stateFixture } from "./demoData";
import { EMPTY_LOG, lifecycleIn } from "./states";
import type { LifecycleState, LoginItem, LogTail, ServiceLifecycle } from "./types";

type Method = Exclude<keyof LifecycleClient, "subscribe">;

/**
 * The lifecycle client for tests and the browser demo. Default state `running`. Test controls: `set(state)` (a state
 * name or a whole lifecycle; subscribers are told), `calls` (every method called, in order), `fail(method, error)`
 * (that method rejects with `error` from now on), `hold(method)` (calls wait until the returned function is called),
 * `loginItemState`, `logTail`, `detailsText` (what those commands answer) and `after` (what Start, Stop and Restart
 * settle in; default: `running`, `stopped`, `running`).
 */
export class MockLifecycleClient implements LifecycleClient {
  current: ServiceLifecycle;
  loginItemState: LoginItem = {
    supported: true,
    enabled: true,
    path: "~/Library/LaunchAgents/dev.m80.m80d.plist",
    program: null,
    health: "ok",
    mechanism: "launch_agent",
  };
  logTail: LogTail = EMPTY_LOG;
  detailsText = "";
  /** The state each command settles in; null: `set(state)` on the current one, as before. */
  after: Partial<Record<"start" | "stop" | "restart", ServiceLifecycle | null>> = {};
  readonly calls: { method: string; args: unknown[] }[] = [];
  private failures = new Map<string, unknown>();
  private gates = new Map<string, Promise<void>>();
  private handlers = new Set<(s: ServiceLifecycle) => void>();

  constructor(initial: ServiceLifecycle = lifecycleIn("running")) {
    this.current = initial;
  }

  /** A mock in a fixture's state (`app_service_state_<name>.json`) with the fixtures' login item, log and details. */
  static fromFixture(name: string): MockLifecycleClient {
    const m = new MockLifecycleClient(stateFixture(name));
    m.loginItemState = loginItemFixture();
    m.logTail = logFixture();
    m.detailsText = detailsFixture();
    return m;
  }

  set(state: LifecycleState | ServiceLifecycle) {
    this.current = typeof state === "string" ? { ...this.current, state } : state;
    for (const h of this.handlers) h(this.current);
  }

  fail(method: string, error: unknown) {
    this.failures.set(method, error);
  }

  hold(method: Method): () => void {
    let release!: () => void;
    this.gates.set(method, new Promise<void>((r) => (release = r)));
    return () => {
      this.gates.delete(method);
      release();
    };
  }

  private async enter(method: Method, args: unknown[] = []) {
    this.calls.push({ method, args });
    const gate = this.gates.get(method);
    if (gate) await gate;
    if (this.failures.has(method)) throw this.failures.get(method);
  }

  private settle(which: "start" | "stop" | "restart", fallback: LifecycleState) {
    const next = this.after[which];
    this.set(next ?? fallback);
    return this.current;
  }

  async state() {
    await this.enter("state");
    return this.current;
  }
  async start() {
    await this.enter("start");
    return this.settle("start", "running");
  }
  async stop() {
    await this.enter("stop");
    return this.settle("stop", "stopped");
  }
  async restart() {
    await this.enter("restart");
    return this.settle("restart", "running");
  }
  async loginItem() {
    await this.enter("loginItem");
    return this.loginItemState;
  }
  async setLoginItem(enabled: boolean) {
    await this.enter("setLoginItem", [enabled]);
    this.loginItemState = { ...this.loginItemState, enabled, health: enabled ? "ok" : "off" };
    return this.loginItemState;
  }
  async useThisCopy() {
    await this.enter("useThisCopy");
    this.loginItemState = { ...this.loginItemState, health: "ok" };
    return this.loginItemState;
  }
  async log(lines?: number) {
    await this.enter("log", lines === undefined ? [] : [lines]);
    return this.logTail;
  }
  async reveal(what: "log" | "config") {
    await this.enter("reveal", [what]);
  }
  async details() {
    await this.enter("details");
    return this.detailsText;
  }
  async ackNotice() {
    await this.enter("ackNotice");
    this.current = { ...this.current, notice: null };
    return this.current;
  }
  async dismissIncident() {
    await this.enter("dismissIncident");
    this.current = { ...this.current, incident: null };
    return this.current;
  }
  subscribe(handler: (s: ServiceLifecycle) => void) {
    this.handlers.add(handler);
    return () => {
      this.handlers.delete(handler);
    };
  }
}
