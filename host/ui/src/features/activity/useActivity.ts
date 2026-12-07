import { useCallback, useEffect, useRef, useState } from "react";
import { describeError } from "../../service/errors";
import { useNotification } from "../../state/useNotification";
import { useService } from "../../state/ServiceProvider";
import type { ActivityEntry } from "./types";

export interface ActivityState {
  /** Newest first, at most `limit`; null until the first read answers. */
  entries: ActivityEntry[] | null;
  error: string | null;
  /** Reads again ("Try again"). */
  retry: () => void;
}

/** Newest first by `id`, one entry per `id`, at most `limit`. */
export function mergeEntries(current: readonly ActivityEntry[], incoming: readonly ActivityEntry[], limit: number): ActivityEntry[] {
  const byId = new Map<number, ActivityEntry>();
  for (const e of current) byId.set(e.id, e);
  for (const e of incoming) byId.set(e.id, e);
  return [...byId.values()].sort((a, b) => b.id - a.id).slice(0, limit);
}

/**
 * The newest `limit` activity entries: `activity.recent {"limit"}` first, then every `activity` notification merged
 * by `id` (nothing is sent on subscribe, so a notification that arrives before the read answers is kept). Reads
 * again when the service comes back (`link.generation` changes or the connection returns).
 */
export function useActivity(limit = 5, enabled = true): ActivityState {
  const { client, connection } = useService();
  const [entries, setEntries] = useState<ActivityEntry[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const live = useRef(true);
  const pending = useRef<ActivityEntry[]>([]);
  const [attempt, setAttempt] = useState(0);

  useEffect(() => {
    live.current = true;
    return () => {
      live.current = false;
    };
  }, []);

  useEffect(() => {
    if (!enabled || connection !== "up") return;
    let cancelled = false;
    client.activityRecent({ limit }).then(
      (r) => {
        if (cancelled || !live.current) return;
        setError(null);
        setEntries((cur) => mergeEntries(r.entries, [...(cur ?? []), ...pending.current], limit));
        pending.current = [];
      },
      (e) => {
        if (cancelled || !live.current) return;
        setError(describeError(e));
      },
    );
    return () => {
      cancelled = true;
    };
  }, [client, connection, enabled, limit, attempt]);

  useNotification<ActivityEntry>("activity", (entry) => {
    if (!entry || typeof entry.id !== "number") return;
    setEntries((cur) => {
      if (cur === null) {
        pending.current.push(entry);
        return cur;
      }
      return mergeEntries(cur, [entry], limit);
    });
  });

  const retry = useCallback(() => setAttempt((n) => n + 1), []);
  return { entries, error, retry };
}
