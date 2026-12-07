// Wire types of `activity.recent` and the `activity` notification (docs/contracts/gaps1/README.md "Row 4").

/** One thing that happened, as the service recorded it. */
export interface ActivityEntry {
  /** Strictly increasing; clients merge notifications by it. */
  id: number;
  /** When it was recorded, the service's wall clock, Unix ms. */
  t_ms: number;
  /** An open set: unknown kinds are shown by `title` and `detail`. */
  kind: string;
  title: string;
  detail: string;
  /** The kind's facts, for clients that render their own wording; null when none. */
  data: Record<string, unknown> | null;
}

export interface ActivityRecentParams {
  /** 1 to 200, default 50. */
  limit?: number;
  kinds?: string[];
}
