import { useEffect, useState } from "react";
import { Tooltip } from "../../components/Tooltip";
import lifecycleStyles from "../../lifecycle/Lifecycle.module.css";
import { Btn } from "../../lifecycle/Parts";
import { Row } from "../../lifecycle/ServicePanel";
import { describeError } from "../../service/errors";
import { useService } from "../../state/ServiceProvider";
import { useToast } from "../../state/Toasts";
import { portPath } from "./facts";
import { T } from "./strings";

/**
 * The port the service has open: the path of `link.endpoint` (`serial://...`). A service that finds the keyboard by
 * itself (`auto (usb ...)`) or reaches it another way names no path there, so the keyboard's own port in `devices.list`
 * stands in; "—" while no keyboard is linked.
 */
function usePortInUse(linked: boolean): string {
  const { client, link } = useService();
  const id = link?.device?.device_id ?? null;
  const fromEndpoint = linked ? portPath(link?.endpoint) : null;
  const [listed, setListed] = useState<string | null>(null);
  useEffect(() => {
    setListed(null);
    if (!linked || fromEndpoint || !id) return;
    let alive = true;
    client.devicesList().then(
      (l) => {
        if (alive) setListed(l.ports.find((p) => p.device_id === id && (p.role ?? "keyboard") === "keyboard")?.path ?? null);
      },
      () => {},
    );
    return () => {
      alive = false;
    };
  }, [client, linked, fromEndpoint, id]);
  if (!linked) return "—";
  return fromEndpoint ?? listed ?? "—";
}

const hhmm = (ms: number) => {
  const d = new Date(ms);
  return `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
};

/** The Service panel rows only the Device page has: Port in use and Keyboard clock with "Sync time now". */
export function ServiceRows({ linked }: { linked: boolean }) {
  const { client, status } = useService();
  const toast = useToast();
  const port = usePortInUse(linked);
  const [syncing, setSyncing] = useState(false);
  const [sentAt, setSentAt] = useState(0);

  const syncTime = async () => {
    setSyncing(true);
    try {
      const r = await client.timeSync();
      setSentAt(r.unix_ms);
      toast.success(T.timeSent);
    } catch (e) {
      toast.error(T.couldNotSync(describeError(e)));
    } finally {
      setSyncing(false);
    }
  };

  // "set 10:12": the service's last clock sync, any sync (its hourly ones included); before one, "every hour".
  const last = Math.max(sentAt, status?.service.last_time_sync_ms ?? 0);
  const clockLine = last > 0 ? `set ${hhmm(last)}` : T.clockEvery;
  return (
    <>
      <Row label={T.portInUse}>
        <Tooltip text={port === "—" ? undefined : port}>
          <span className={lifecycleStyles.mono} tabIndex={port === "—" ? undefined : 0}>
            {port}
          </span>
        </Tooltip>
      </Row>
      <div className={lifecycleStyles.row}>
        <span className={lifecycleStyles.rowLabel}>
          <b>{T.keyboardClock}</b>
          <small>{T.clockCaption}</small>
        </span>
        <span className={lifecycleStyles.rowValue}>
          <span className={lifecycleStyles.mono} data-testid="clock-line">
            {clockLine}
          </span>
          <Btn small disabled={!linked || syncing} onClick={() => void syncTime()}>
            {syncing ? T.syncing : T.syncNow}
          </Btn>
        </span>
      </div>
    </>
  );
}
