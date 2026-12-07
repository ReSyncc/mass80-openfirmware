// Wire types of the `power.*` IPC methods (docs/contracts/power/ipc.md, channel.md).

export type OnLock = "off" | "dim" | "stay";
export type Scope = "global" | "this_computer";
export type DisplayStateName = "on" | "dim" | "off" | "ambient";
export type UserStateName = "active" | "idle" | "display_off" | "locked" | "suspending";
export type OverrideMode = "awake" | "sleep" | "none";

export interface Policy {
  dim_after_s: number;
  off_after_s: number;
  dim_level: number;
  on_lock: OnLock;
  wake_on_touch: boolean;
  touch_awake_s: number;
  always_on_clock: boolean;
  pixel_shift: boolean;
  static_limit_s: number;
  /**
   * The slot's backlight level 0 to 100, or null while the slot sets none (the keyboard keeps its own). Absent
   * altogether from a service before gaps1 row 6: then the brightness slider keeps using `settings.set`.
   */
  brightness?: number | null;
}
export type PartialPolicy = Partial<Policy>;

export interface DisplayInfo {
  state: DisplayStateName;
  /** One of the channel's `why` values (`timer`, `host_idle`, ...); unknown values are shown as is. */
  why: string;
  since_ms: number;
}
export interface UserInfo {
  state: UserStateName;
  idle_s: number;
}
export interface OverrideInfo {
  mode: Exclude<OverrideMode, "none">;
  until_ms: number | null;
}

/** Result of `power.get`. `display` is null when no device is linked. */
export interface PowerState {
  policy: Policy;
  display: DisplayInfo | null;
  user: UserInfo;
  override: OverrideInfo | null;
  /** The scope in effect on this computer. */
  scope: Scope;
  /** The slot `policy` belongs to (gaps1 row 7). Absent from a service before it: no `slot` parameter then. */
  slot?: Scope;
}

export interface HistoryEvent {
  state: DisplayStateName;
  why: string;
  t_ms: number;
}
export interface PowerHistory {
  events: HistoryEvent[];
}

/** Params of a `power` notification: each key is sent when that part changes. */
export interface PowerNotification {
  display?: DisplayInfo | null;
  user?: UserInfo;
  override?: OverrideInfo | null;
  /** The policy in effect and the scope in effect, sent together when either changes (gaps1 row 6). */
  policy?: Policy;
  scope?: Scope;
}
