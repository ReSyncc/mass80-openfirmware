import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";
import type { ServiceClient } from "../service/client";
import { toServiceError } from "../service/errors";
import type { LinkStatus, StatsSnapshot, Status } from "../service/types";

export type Connection = "connecting" | "up" | "down";

/** What the UI should show for the service/device pair. */
export type Availability = "connecting" | "service-down" | "no-device" | "linked";

export interface ServiceState {
  client: ServiceClient;
  connection: Connection;
  /** Last `status` result (service info, stream settings). Null while down / loading. */
  status: Status | null;
  link: LinkStatus | null;
  /** Latest stats sample (protocol units). */
  stats: StatsSnapshot | null;
  availability: Availability;
  /**
   * The link is down and the chip's own USB port is listed with no keyboard port: the keyboard is in safe mode or
   * flash mode (gaps1 "Row 32"; an inference from `devices.list`, no contract reports it). Re-read every 5 s while
   * the link is down, like the service's own check.
   */
  safeMode: boolean;
  /** Re-reads connection state and status. */
  refresh: () => Promise<void>;
}

const Ctx = createContext<ServiceState | null>(null);

/** Background refresh of `status` (device uptime / storage change slowly; the service refreshes every 10 s). */
export const STATUS_POLL_MS = 5000;

export function ServiceProvider({ client, children }: { client: ServiceClient; children: ReactNode }) {
  const [connection, setConnection] = useState<Connection>("connecting");
  const [status, setStatus] = useState<Status | null>(null);
  const [link, setLink] = useState<LinkStatus | null>(null);
  const [stats, setStats] = useState<StatsSnapshot | null>(null);
  const alive = useRef(true);

  const loadStatus = useCallback(async () => {
    try {
      const s = await client.status();
      if (!alive.current) return;
      setStatus(s);
      setLink(s.link);
      // Keep a newer pushed sample if we already have one.
      setStats((cur) => cur ?? s.last_stats);
      setConnection("up");
    } catch (e) {
      if (!alive.current) return;
      if (toServiceError(e).kind === "service_down") setConnection("down");
    }
  }, [client]);

  const refresh = useCallback(async () => {
    try {
      const c = await client.connectionState();
      if (!alive.current) return;
      if (c.connected) await loadStatus();
      else setConnection("down");
    } catch {
      if (alive.current) setConnection("down");
    }
  }, [client, loadStatus]);

  useEffect(() => {
    alive.current = true;
    const unsub = client.subscribe((e) => {
      switch (e.type) {
        case "connection":
          if (e.state.connected) {
            setConnection("up");
            void loadStatus();
          } else {
            setConnection("down");
            setStatus(null);
            setLink(null);
          }
          break;
        case "link":
          setLink(e.link);
          break;
        case "stats":
          setStats(e.stats);
          break;
      }
    });
    void refresh();
    return () => {
      alive.current = false;
      unsub();
    };
  }, [client, loadStatus, refresh]);

  useEffect(() => {
    if (connection !== "up") return;
    const t = setInterval(() => void loadStatus(), STATUS_POLL_MS);
    return () => clearInterval(t);
  }, [connection, loadStatus]);

  const [safeMode, setSafeMode] = useState(false);
  const noDevice = connection === "up" && !(link?.state === "linked" && link.device);
  useEffect(() => {
    if (!noDevice) {
      setSafeMode(false);
      return;
    }
    let cancelled = false;
    const read = () =>
      client.devicesList().then(
        (d) => {
          if (cancelled) return;
          setSafeMode(d.ports.some((p) => p.role === "chip_port") && !d.ports.some((p) => p.role === "keyboard"));
        },
        () => {},
      );
    void read();
    const t = setInterval(() => void read(), STATUS_POLL_MS);
    return () => {
      cancelled = true;
      clearInterval(t);
    };
  }, [client, noDevice]);

  const availability: Availability =
    connection === "connecting"
      ? "connecting"
      : connection === "down"
        ? "service-down"
        : link?.state === "linked" && link.device
          ? "linked"
          : "no-device";

  const value = useMemo<ServiceState>(
    () => ({ client, connection, status, link, stats, availability, safeMode, refresh }),
    [client, connection, status, link, stats, availability, safeMode, refresh],
  );
  return <Ctx.Provider value={value}>{children}</Ctx.Provider>;
}

export function useService(): ServiceState {
  const v = useContext(Ctx);
  if (!v) throw new Error("useService must be used inside <ServiceProvider>");
  return v;
}
