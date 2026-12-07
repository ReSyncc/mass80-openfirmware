import { useCallback, useEffect, useRef, useState } from "react";
import { useNotification } from "../../state/useNotification";
import { useService } from "../../state/ServiceProvider";
import type { PowerNotification, PowerState } from "../power/types";

/** The current time, refreshed every `ms` (default a minute). */
export function useNow(ms = 60_000): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const t = setInterval(() => setNow(Date.now()), ms);
    return () => clearInterval(t);
  }, [ms]);
  return now;
}

/** This computer's name (`profile.get` `name`); null until known or when the call fails. */
export function useComputerName(enabled: boolean): string | null {
  const { client } = useService();
  const [name, setName] = useState<string | null>(null);
  useEffect(() => {
    if (!enabled) return;
    let cancelled = false;
    client.profileGet().then(
      (p) => {
        if (!cancelled) setName(p.name || null);
      },
      () => {},
    );
    return () => {
      cancelled = true;
    };
  }, [client, enabled]);
  return name;
}

export interface PowerView {
  state: PowerState | null;
  /** `power.get` failed or is not offered: the screen state is "not reported". */
  unavailable: boolean;
  reload: () => Promise<void>;
}

/** `power.get` and the `power` topic, kept merged; re-read when the link's generation changes. */
export function usePower(enabled: boolean): PowerView {
  const { client, link } = useService();
  const [state, setState] = useState<PowerState | null>(null);
  const [unavailable, setUnavailable] = useState(false);
  const live = useRef(true);
  useEffect(() => {
    live.current = true;
    return () => {
      live.current = false;
    };
  }, []);

  const reload = useCallback(async () => {
    try {
      const s = await client.powerGet();
      if (!live.current) return;
      setState(s);
      setUnavailable(false);
    } catch {
      if (live.current) setUnavailable(true);
    }
  }, [client]);

  const generation = link?.generation;
  useEffect(() => {
    if (enabled) void reload();
  }, [enabled, reload, generation]);

  useNotification<PowerNotification>("power", (p) => {
    setState((cur) => {
      if (!cur || !p || typeof p !== "object") return cur;
      const next = { ...cur };
      if ("display" in p) next.display = p.display ?? null;
      if (p.user) next.user = p.user;
      if ("override" in p) next.override = p.override ?? null;
      return next;
    });
  });
  return { state, unavailable, reload };
}
