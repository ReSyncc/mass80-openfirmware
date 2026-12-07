// Wire types of the m80d IPC API (host/docs/IPC.md) used by the shared shell. Stats are in PROTOCOL
// units. Types used by one feature only live in src/features/<name>/types.ts.

export type LinkState = "connecting" | "handshaking" | "linked" | "waiting" | "stopped";

export interface DeviceStatus {
  uptime_ms: number;
  heap_free: number;
  psram_free: number;
  sd_total: number;
  sd_free: number;
  brightness: number;
  /** Consecutive starts that were not confirmed healthy, this one included until it is; 2 or more: the last start has not finished (host/docs/ipc/status.md). Absent from an older service. */
  boot_count?: number;
  /** Why the keyboard last reset: `poweron`, `sw`, `panic`, `task_wdt`, `int_wdt`, `wdt`, `brownout`, `usb`, or another word (host/docs/ipc/status.md). Absent from an older service. */
  reset_reason?: string | null;
  /** The keyboard's INFO keys the service does not model, passed through (clock contract `ipc.md`). */
  extra?: { clock?: DeviceClock | null; [key: string]: unknown } | null;
}

/** The keyboard's INFO `clock` (docs/contracts/clock/channel.md): its state, the last sync and the drift measured at it. */
export interface DeviceClock {
  state: "none" | "synced" | "kept";
  /** When the last TIME_SET was applied, Unix ms; null when none was. */
  set_ms?: number | null;
  /** Signed drift in ms measured at that sync; positive: the keyboard was ahead. */
  skew_ms?: number | null;
  /** The seconds the keyboard kept time alone before it. */
  span_s?: number | null;
}

export interface DeviceInfo {
  fw: string;
  fw_ver: string;
  device_id: string;
  proto: number;
  max_frame: number;
  caps: string[];
  linked_at_ms: number;
  status?: DeviceStatus | null;
  /** The pager page the keyboard shows now (`home`, `stats`, ...); omitted while unknown (gaps1 "Row 3"). */
  page?: string;
}

export interface LinkStatus {
  state: LinkState;
  endpoint: string;
  generation: number;
  attempt?: number | null;
  retry_in_ms?: number | null;
  last_error?: string | null;
  device?: DeviceInfo | null;
}

export interface ServiceInfo {
  version: string;
  pid: number;
  uptime_ms: number;
  ipc_path: string;
  config_path: string;
  /** The service's log file; null when none (gaps1 S5; rule: docs/contracts/lifecycle/ "The log"). */
  log_path?: string | null;
  /** When a TIME_SET was last answered by the device, Unix ms; null before the first in this run. */
  last_time_sync_ms?: number | null;
  /** The app protocol major this service speaks; absent from an older service = 1 (docs/contracts/lifecycle/ipc.md §1). */
  api_major?: number;
  /** The running executable's canonical path; null when unknown. */
  exe?: string | null;
  /** Who started this service run; absent = "other". */
  started_by?: "login_item" | "app" | "other";
}

export interface StatsStream {
  active: boolean;
  interval_ms: number;
  keys: string[] | null;
}

/** Percent and temperature values are x10; memory in MiB (2^20 bytes); network in bytes/s. All optional. */
export interface StatsSnapshot {
  cpu?: number | null;
  cpu_cores?: number[] | null;
  cpu_mhz?: number | null;
  cpu_temp?: number | null;
  gpu?: number | null;
  gpu_temp?: number | null;
  gpu_mem_used?: number | null;
  gpu_mem_total?: number | null;
  mem_used?: number | null;
  mem_total?: number | null;
  net_up?: number | null;
  net_down?: number | null;
  ts?: number | null;
}

export interface Status {
  service: ServiceInfo;
  link: LinkStatus;
  stats_stream: StatsStream;
  last_stats: StatsSnapshot | null;
  /** The service's problems, in their order; absent from an older service = none (docs/contracts/lifecycle/). */
  problems?: Problem[];
}

export type ProblemSeverity = "error" | "warning" | "info";

/** What a problem's button does (docs/contracts/lifecycle/ipc.md §1 `Action`). */
export interface ProblemAction {
  kind: "open" | "call" | "app";
  /** open: a page; call: a service method of the problem's own area; app: `restart_service` | `open_logs`. */
  target: string;
  params?: Record<string, unknown>;
  label: string;
}

/** Something about the service that needs the user's attention, set while it holds (`status.problems`, topic `problems`). */
export interface Problem {
  id: string;
  severity: ProblemSeverity;
  title: string;
  detail: string;
  since_ms: number;
  feature: string;
  action?: ProblemAction;
}

export interface SerialPortEntry {
  path: string;
  vid: number | null;
  pid: number | null;
  manufacturer: string | null;
  product: string | null;
  serial_number: string | null;
  /** VID/PID and product string match the service's filter. */
  matches: boolean;
  /** For a matching m80fw port: the device id in its serial number (`M80-<mac>`), as HELLO reports it. */
  device_id?: string | null;
  /** keyboard: `matches`; chip_port: the chip's USB-Serial-JTAG (safe or flash mode); other (gaps1 "Row 32"). */
  role?: "keyboard" | "chip_port" | "other";
}

export interface DevicesList {
  endpoint: string;
  usb_filter: string;
  /** USB product string the service also requires (null: VID/PID only). */
  usb_product?: string | null;
  ports: SerialPortEntry[];
  /** The chosen keyboard's device id; null when any matching keyboard will do (gaps1 "Row 36"). */
  selected?: string | null;
}

/** Whether the UI process can reach the m80d socket. */
export interface ConnectionState {
  connected: boolean;
  endpoint: string;
}

export type ServiceEvent =
  | { type: "connection"; state: ConnectionState }
  | { type: "link"; link: LinkStatus }
  | { type: "stats"; stats: StatsSnapshot }
  /**
   * Any other notification from a topic a feature declared (`Feature.topics`), unchanged from the
   * wire: `method` is the JSON-RPC notification method (e.g. `"power"`). See `useNotification`.
   */
  | { type: "notification"; method: string; params: unknown };
