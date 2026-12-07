import commandUpdate from "../../../../docs/contracts/fw-update/fixtures/fw_notification_sequence_command_update.json";
import catchLostRace from "../../../../docs/contracts/fw-update/fixtures/fw_notification_sequence_catch_lost_race.json";
import writeInterrupted from "../../../../docs/contracts/fw-update/fixtures/fw_notification_sequence_write_interrupted.json";
import { emptyFwStatus } from "./client";
import type { FwCheck, FwClient, FwConfirm, FwSource, FwStatus } from "./types";

/** The contract's notification sequences, by the name in `fw_notification_sequence_<name>.json`. */
const SEQUENCES = {
  command_update: commandUpdate,
  catch_lost_race: catchLostRace,
  write_interrupted: writeInterrupted,
} as const;

export type FwSequence = keyof typeof SEQUENCES;

/**
 * The fw client for tests and the browser demo. Default status: nothing known (`offer` `none`). Test controls:
 * `set(status)` (subscribers are told), `calls` (every method called, in order), `fail(method, error)` (that method
 * rejects with `error` from now on), `play(name)` (every `fw` notification of `fw_notification_sequence_<name>.json`,
 * in order, to the subscribers; the last stays), `setCheck(kind, check)` (what `fw.check` answers for that source
 * kind) and `startJobId` (what `fw.start` answers). Without a set check, `check` answers a refusal-free `update` for
 * the bundled image and the keyboard of the status. `cancel` / `retry` / `dismiss` answer the status as it is; a test
 * moves the job with `set`. `demoOpen` is the browser demo's wish to open the flow at start (`?fwopen=`).
 */
export class MockFwClient implements FwClient {
  current: FwStatus;
  readonly calls: { method: string; args: unknown[] }[] = [];
  startJobId = 1;
  demoOpen?: string;
  private failures = new Map<string, unknown>();
  private checks = new Map<string, FwCheck>();
  private handlers = new Set<(s: FwStatus) => void>();

  constructor(initial: FwStatus = emptyFwStatus()) {
    this.current = initial;
  }

  set(status: FwStatus) {
    this.current = status;
    for (const h of this.handlers) h(this.current);
  }

  fail(method: string, error: unknown) {
    this.failures.set(method, error);
  }

  clearFailure(method: string) {
    this.failures.delete(method);
  }

  setCheck(kind: FwSource["kind"], check: FwCheck) {
    this.checks.set(kind, check);
  }

  play(name: FwSequence) {
    const seq = SEQUENCES[name] as unknown as { notifications: { params: FwStatus }[] };
    for (const n of seq.notifications) this.set(n.params);
  }

  private async enter(method: string, args: unknown[] = []) {
    this.calls.push({ method, args });
    if (this.failures.has(method)) throw this.failures.get(method);
  }

  async status() {
    await this.enter("status");
    return this.current;
  }
  async check(source: FwSource): Promise<FwCheck> {
    await this.enter("check", [source]);
    const set = this.checks.get(source.kind);
    if (set) return set;
    return {
      source,
      image: this.current.bundled,
      keyboard: this.current.keyboard,
      verdict: "update",
      route: null,
      refusals: [],
      notes: [],
    };
  }
  async start(source: FwSource, confirm: FwConfirm) {
    await this.enter("start", [source, confirm]);
    return { job_id: this.startJobId };
  }
  async cancel(jobId: number) {
    await this.enter("cancel", [jobId]);
    return this.current;
  }
  async retry(jobId: number) {
    await this.enter("retry", [jobId]);
    return this.current;
  }
  async dismiss(jobId: number) {
    await this.enter("dismiss", [jobId]);
    return this.current;
  }
  subscribe(handler: (s: FwStatus) => void) {
    this.handlers.add(handler);
    return () => {
      this.handlers.delete(handler);
    };
  }
}
