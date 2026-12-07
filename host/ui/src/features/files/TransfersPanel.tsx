import { formatStorage, formatRate } from "../../service/units";
import styles from "./Files.module.css";
import { baseName, describeTransferError, isActive } from "./logic";
import type { TrackedTransfer } from "./useTransfers";

const STATE_LABEL = { queued: "Queued", running: "Running", done: "Done", failed: "Failed", cancelled: "Cancelled" } as const;

interface Props {
  transfers: TrackedTransfer[];
  onCancel: (id: number) => void;
  onClear: (ids: number[]) => void;
}

export function TransfersPanel({ transfers, onCancel, onClear }: Props) {
  const finished = transfers.filter((t) => !isActive(t)).map((t) => t.xfer_id);
  return (
    <section className="card" aria-labelledby="transfers-title">
      <div className={styles.head}>
        <h2 id="transfers-title">Transfers</h2>
        <button type="button" className="btn" disabled={finished.length === 0} onClick={() => onClear(finished)}>
          Clear finished
        </button>
      </div>
      {transfers.length === 0 ? (
        <p className="muted">No transfers yet. Uploads and downloads appear here.</p>
      ) : (
        <ul className={styles.transfers} aria-label="Transfers">
          {transfers.map((t) => {
            const name = baseName(t.remote);
            return (
              <li key={t.xfer_id} className={styles.transfer}>
                <div className={styles.transferTop}>
                  <span className={styles.transferName}>
                    {t.dir === "push" ? "Upload" : "Download"}: <strong>{name}</strong>
                  </span>
                  <span className={`badge ${t.state === "done" ? "ok" : t.state === "failed" ? "warn" : "off"}`}>{STATE_LABEL[t.state]}</span>
                  {isActive(t) ? (
                    <button type="button" className="btn quiet" onClick={() => onCancel(t.xfer_id)} aria-label={`Cancel ${t.dir === "push" ? "upload" : "download"} of ${name}`}>
                      Cancel
                    </button>
                  ) : null}
                </div>
                <progress aria-label={`Progress of ${name}`} max={t.total > 0 ? t.total : 1} value={t.total > 0 ? t.bytes : t.state === "done" ? 1 : 0} />
                <div className="hint">
                  {formatStorage(t.bytes)} of {formatStorage(t.total)}
                  {t.state === "running" && t.rate ? ` · ${formatRate(t.rate)}` : ""}
                </div>
                {t.state === "failed" ? <p className="error-text">{describeTransferError(t)}</p> : null}
              </li>
            );
          })}
        </ul>
      )}
    </section>
  );
}
