// Wire types of firmware update from the app (docs/contracts/fw-update/ipc.md §1 and §3): the bridge's `fw_*` app
// commands and the event `m80:fw` carry the service's `fw.*` types unchanged. Pre-commit FU-U1; fw-ui owns the folder.

export type FwSourceKind = "bundled" | "file" | "recovery" | "previous";

/** Where the image comes from (`file`: an absolute path; its manifest is `path + ".json"`). */
export type FwSource =
  | { kind: "bundled" }
  | { kind: "file"; path: string }
  | { kind: "recovery" }
  | { kind: "previous" };

/** What the person confirmed in the review: the image's SHA-256 (64 lowercase hex) and the keyboard's id (12). */
export interface FwConfirm {
  sha256: string;
  device_id: string;
  allow_older?: boolean;
}

export type FwRoute = "command" | "console" | "catch";

export type FwStage =
  | "preparing"
  | "entering"
  | "catch"
  | "connecting"
  | "checking"
  | "writing"
  | "verifying"
  | "restarting"
  | "confirming"
  | "finished";

export type FwWaitingFor = "unplug" | "plug_in" | "retry" | "replug";

export type FwOutcome = "updated" | "rehearsed" | "stopped" | "refused" | "write_interrupted" | "not_flashed";

export type FwWritten = "no" | "partly" | "yes";

export type FwOffer = "update" | "up_to_date" | "same_version" | "older" | "none";

export type FwVerdict = "update" | "same_version" | "older" | "reinstall" | "refused";

/** Why: a kind of ipc.md "Reason kinds" with its text and next step (`next` empty for `updated`, `rehearsed`). */
export interface FwReason {
  kind: string;
  text: string;
  next: string;
  /** The technical part, for "Copy details"; informative only. */
  detail: string | null;
}

export interface FwImageInfo {
  source: FwSourceKind;
  project: string;
  version: string;
  build: string;
  sha256: string;
  size: number;
  idf: string | null;
  built: string | null;
  /** Only for `file`. */
  path: string | null;
}

export interface FwKeyboard {
  device_id: string;
  linked: boolean;
  fw: string | null;
  fw_ver: string | null;
  build: string | null;
  /** A `303a:1001` console is on the bus. */
  console: boolean;
  /** A keyboard record exists. */
  recorded: boolean;
}

export interface FwInstalled {
  fw_ver: string | null;
  build: string | null;
}

export interface FwProgress {
  done: number;
  total: number;
}

export interface FwResult {
  outcome: FwOutcome;
  code: 0 | 1 | 2 | 3 | 4;
  written: FwWritten;
  reason: FwReason;
  /** Every refusal when `outcome` is `refused` (the first is `reason`), else empty. */
  refusals: FwReason[];
  ended_ms: number;
}

export interface FwJob {
  job_id: number;
  dry_run: boolean;
  source: FwSourceKind;
  target: FwImageInfo;
  device_id: string;
  from: FwInstalled | null;
  route: FwRoute | null;
  stage: FwStage;
  since_ms: number;
  started_ms: number;
  progress: FwProgress | null;
  waiting_for: FwWaitingFor | null;
  attempt: number;
  cancellable: boolean;
  /** While `waiting_for` is `retry`: why the last try did not catch the keyboard. */
  retry_reason: FwReason | null;
  result: FwResult | null;
}

export interface FwRecovery {
  device_id: string;
  job_id: number;
  since_ms: number;
  stage: "writing" | "verifying";
  image: FwImageInfo;
}

/** `fw_status`, and the payload of every `m80:fw` event. */
export interface FwStatus {
  v: number;
  job: FwJob | null;
  recovery: FwRecovery | null;
  bundled: FwImageInfo | null;
  previous: FwImageInfo | null;
  keyboard: FwKeyboard | null;
  offer: FwOffer;
}

export type FwNote = "file_source" | "older" | "same_version" | "catch_route" | "settings_may_reset";

/** `fw_check`. */
export interface FwCheck {
  source: FwSource;
  image: FwImageInfo | null;
  keyboard: FwKeyboard | null;
  verdict: FwVerdict;
  route: FwRoute | null;
  refusals: FwReason[];
  notes: FwNote[];
}

/** The bridge's `fw_*` commands and the `m80:fw` event (ipc.md §3). */
export interface FwClient {
  status(): Promise<FwStatus>;
  check(source: FwSource): Promise<FwCheck>;
  start(source: FwSource, confirm: FwConfirm): Promise<{ job_id: number }>;
  cancel(jobId: number): Promise<FwStatus>;
  retry(jobId: number): Promise<FwStatus>;
  dismiss(jobId: number): Promise<FwStatus>;
  /** Every `m80:fw` event; returns the unsubscribe function. */
  subscribe(handler: (s: FwStatus) => void): () => void;
}
