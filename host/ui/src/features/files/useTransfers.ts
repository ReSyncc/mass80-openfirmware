import { useCallback, useEffect, useRef, useState } from "react";
import { useService } from "../../state/ServiceProvider";
import type { Transfer } from "./types";

export interface TrackedTransfer extends Transfer {
  /** Smoothed bytes/s while running, from successive notifications. */
  rate?: number;
}

const isTransfer = (v: unknown): v is Transfer => {
  const t = v as Partial<Transfer> | null;
  return !!t && typeof t === "object" && typeof t.xfer_id === "number" && typeof t.state === "string";
};

/** The `transfers` topic's notification method (params: one `Transfer`). */
const isTransfersMethod = (m: string) => m === "transfers";

/**
 * The service's transfers: loaded with `files.transfers`, kept current by `transfers`
 * notifications. `onChange` is called for every notification (to refresh the listing).
 */
export function useTransfers(onChange?: (t: Transfer, previous?: Transfer) => void) {
  const { client, availability } = useService();
  const [items, setItems] = useState<Map<number, TrackedTransfer>>(new Map());
  const seen = useRef(new Map<number, { bytes: number; at: number; rate?: number }>());
  const latest = useRef(onChange);
  useEffect(() => {
    latest.current = onChange;
  });
  const itemsRef = useRef(items);
  useEffect(() => {
    itemsRef.current = items;
  }, [items]);

  const apply = useCallback((t: Transfer) => {
    const now = Date.now();
    const prev = seen.current.get(t.xfer_id);
    let rate = prev?.rate;
    if (t.state === "running" && prev && t.bytes > prev.bytes && now > prev.at) {
      const inst = ((t.bytes - prev.bytes) / (now - prev.at)) * 1000;
      rate = rate === undefined ? inst : rate * 0.5 + inst * 0.5;
    }
    if (t.state !== "running") rate = undefined;
    seen.current.set(t.xfer_id, { bytes: t.bytes, at: now, rate });
    const before = itemsRef.current.get(t.xfer_id);
    setItems((m) => new Map(m).set(t.xfer_id, { ...t, rate }));
    latest.current?.(t, before);
  }, []);

  const load = useCallback(async () => {
    try {
      const r = await client.filesTransfers();
      setItems((m) => {
        const next = new Map(m);
        for (const t of r.transfers) {
          const cur = next.get(t.xfer_id);
          next.set(t.xfer_id, { ...t, rate: cur?.rate });
          if (!seen.current.has(t.xfer_id)) seen.current.set(t.xfer_id, { bytes: t.bytes, at: Date.now() });
        }
        return next;
      });
    } catch {
      // A transfer list is a convenience; notifications still arrive.
    }
  }, [client]);

  useEffect(() => {
    if (availability !== "linked") return;
    void load();
  }, [availability, load]);

  useEffect(
    () =>
      client.subscribe((e) => {
        if (e.type === "notification" && isTransfersMethod(e.method) && isTransfer(e.params)) apply(e.params);
      }),
    [client, apply],
  );

  const dismiss = useCallback((ids: number[]) => {
    setItems((m) => {
      const next = new Map(m);
      for (const id of ids) next.delete(id);
      return next;
    });
  }, []);

  return { transfers: [...items.values()].sort((a, b) => b.xfer_id - a.xfer_id), reload: load, dismiss };
}
