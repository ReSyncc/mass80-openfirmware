import type { ReactNode } from "react";
import { Tooltip } from "../../components/Tooltip";
import { Pill, } from "../../lifecycle/Parts";
import type { DeviceInfo } from "../../service/types";
import { formatDuration, formatStorage, ratio } from "../../service/units";
import styles from "./Overview.module.css";

/** The keyboard's name: the product name; no contract carries a keyboard name (overview.md "Open points"). */
export const KEYBOARD_NAME = "MASS 80";

const NOT_REPORTED = "The keyboard did not report this.";

/** The last four hex digits, upper case ("7F3A"). */
export const shortId = (id: string): string => id.slice(-4).toUpperCase();

function Fact({ label, children, absent, mono, tip, note }: { label: string; children: ReactNode; absent?: boolean; mono?: boolean; tip?: string; note?: string | null }) {
  const value = <span className={`${mono ? styles.mono : ""} ${styles.tip}`}>{children}</span>;
  return (
    <div className={styles.fact}>
      <dt>{label}</dt>
      <dd className={absent ? styles.absent : undefined}>
        {tip ? (
          <Tooltip text={tip}>
            <span className={styles.tip} tabIndex={0}>
              {value}
            </span>
          </Tooltip>
        ) : (
          value
        )}
      </dd>
      {note ? <dd className={styles.factNote}>{note}</dd> : null}
    </div>
  );
}

function Storage({ info }: { info: DeviceInfo }) {
  const ds = info.status;
  const head = (value: ReactNode) => (
    <div className={styles.storageHead}>
      <span className={styles.label}>Storage</span>
      <span className={styles.storageValue}>{value}</span>
    </div>
  );
  if (!ds) {
    return (
      <div className={styles.storage}>
        {head(
          <Tooltip text={NOT_REPORTED}>
            <span tabIndex={0}>—</span>
          </Tooltip>,
        )}
        <meter className={styles.bar} aria-label="SD card used" min={0} max={1} value={0} aria-hidden="true" />
      </div>
    );
  }
  if (ds.sd_total === 0) {
    return (
      <div className={styles.storage}>
        {head("No card")}
        <meter className={styles.bar} aria-label="SD card used" min={0} max={1} value={0} aria-hidden="true" />
      </div>
    );
  }
  const used = ds.sd_total - ds.sd_free;
  const fraction = ratio(used, ds.sd_total) ?? 0;
  const almostFull = ds.sd_free / ds.sd_total < 0.05;
  // "12.4 of 29.7 GB": the number alone for what is used while both are in one unit (decimal, formatStorage).
  const [usedNum, usedUnit] = formatStorage(used).split(" ") as [string, string];
  const totalText = formatStorage(ds.sd_total);
  const sameUnit = totalText.endsWith(` ${usedUnit}`);
  const usedText = sameUnit ? usedNum : `${usedNum} ${usedUnit}`;
  return (
    <div className={styles.storage}>
      {head(
        <>
          {almostFull ? <span className={styles.dotWarn} aria-hidden="true" /> : null}
          <span>
            <b>{usedText}</b> of {totalText}
            {almostFull ? " almost full" : ""}
          </span>
        </>,
      )}
      {/* The segmented bar quantises: round(fraction x 24) segments; the readout keeps the exact value. */}
      <meter
        className={styles.bar}
        aria-label="SD card used"
        aria-valuetext={`${formatStorage(used)} of ${totalText} used`}
        min={0}
        max={1}
        value={Math.round(fraction * 24) / 24}
      />
    </div>
  );
}

/** The Keyboard panel (overview.md): name, id, firmware, uptime, brightness, computer, storage. The firmware status and the Clock fact are on the Device page. */
export function KeyboardPanel({ info, computer, restarting }: { info: DeviceInfo; computer: string | null; restarting?: boolean }) {
  const ds = info.status;
  const dash = <>—</>;
  return (
    <section className={styles.panel} aria-labelledby="ov-kbd">
      <div className={styles.head}>
        <h2 id="ov-kbd">Keyboard</h2>
        <span className={styles.headRight}>
          <span aria-live="polite">{restarting ? <Pill dot="off">Restarting</Pill> : <Pill dot="ok">Connected</Pill>}</span>
        </span>
      </div>
      <dl className={styles.facts}>
        <Fact label="Name">{KEYBOARD_NAME}</Fact>
        <Fact label="ID" mono tip={info.device_id}>
          {shortId(info.device_id)}
        </Fact>
        <Fact label="Firmware" mono>
          {info.fw} {info.fw_ver}
        </Fact>
        <Fact label="Uptime" mono={!!ds} absent={!ds} tip={ds ? undefined : NOT_REPORTED}>
          {ds ? formatDuration(ds.uptime_ms) : dash}
        </Fact>
        <Fact label="Brightness" mono={!!ds} absent={!ds} tip={ds ? undefined : NOT_REPORTED}>
          {ds ? `${ds.brightness}%` : dash}
        </Fact>
        <Fact label="Computer" absent={!computer}>
          {computer ?? dash}
        </Fact>
      </dl>
      <Storage info={info} />
    </section>
  );
}
