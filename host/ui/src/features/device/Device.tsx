import { useState, type CSSProperties, type ReactNode } from "react";
import { ConfirmDialog } from "../../components/ConfirmDialog";
import { Icon } from "../../components/Icon";
import { PageHeader } from "../../components/PageHeader";
import { Panel, SettingRow } from "../../components/Panel";
import { ConnectingState, ServiceDownState } from "../../components/States";
import { Tooltip } from "../../components/Tooltip";
import { FirmwarePanel } from "../../fw/FirmwarePanel";
import { useEffectiveSafeMode } from "../../fw/context";
import { useLifecycle } from "../../lifecycle/LifecycleProvider";
import { toastReason } from "../../lifecycle/ProblemBanners";
import { Btn, Note, Pill } from "../../lifecycle/Parts";
import { ServicePanel } from "../../lifecycle/ServicePanel";
import { useServiceView } from "../../lifecycle/view";
import type { DeviceInfo } from "../../service/types";
import { useService } from "../../state/ServiceProvider";
import { useToast } from "../../state/Toasts";
import { SafeModeBanner } from "../overview/SafeModeBanner";
import { clockFact } from "./clockFact";
import { freeMemory, KEYBOARD_NAME, lastStart, shortId } from "./facts";
import styles from "./Device.module.css";
import { ServiceRows } from "./ServiceRows";
import { useKeyboardRestart, useRestartWatch } from "./restart";
import { T } from "./strings";
import type { RebootMode } from "./types";

/** One key-value fact: the label over the value; the value is cut with an ellipsis and carries its full text as a tooltip. */
function Fact({ label, children, text, absent, mono, note, onClick }: { label: string; children: ReactNode; text?: string; absent?: boolean; mono?: boolean; note?: string | null; onClick?: () => void }) {
  const cls = `${styles.tip} ${mono ? styles.mono : ""}`;
  const inner = onClick ? (
    <button type="button" className={cls} onClick={onClick}>
      {children}
    </button>
  ) : (
    <span className={cls} tabIndex={0}>
      {children}
    </span>
  );
  return (
    <div className={styles.fact}>
      <dt>{label}</dt>
      <dd className={absent ? styles.absent : undefined}>{text ? <Tooltip text={text}>{inner}</Tooltip> : inner}</dd>
      {note ? <dd className={styles.factNote}>{note}</dd> : null}
    </div>
  );
}

/** The Keyboard panel's facts (device.md "Data and actions"); `dev` null: no keyboard, every value "—". */
function Facts({ dev }: { dev: DeviceInfo | null }) {
  const { copy } = useLifecycle();
  const ds = dev?.status ?? null;
  const dash = <>—</>;
  // The Clock fact: drawn while there is no keyboard (as "—") and while the firmware reports a clock; not when it does not.
  const clock = ds?.extra?.clock ? clockFact(ds.extra.clock, Date.now()) : null;
  const showClock = !dev || !!clock;
  const unconfirmed = (ds?.boot_count ?? 0) >= 2;
  return (
    <dl className={styles.facts}>
      <Fact label="Firmware" mono absent={!dev} text={dev ? `${dev.fw} ${dev.fw_ver}` : undefined}>
        {dev ? `${dev.fw} ${dev.fw_ver}` : dash}
      </Fact>
      <Fact label="Features" mono absent={!dev} text={dev ? dev.caps.join(", ") : undefined}>
        {dev ? dev.caps.join(", ") : dash}
      </Fact>
      <Fact label="Name and ID" absent={!dev} text={dev?.device_id} onClick={dev ? () => void copy(dev.device_id).catch(() => {}) : undefined}>
        {dev ? `${KEYBOARD_NAME} · ${shortId(dev.device_id)}` : dash}
      </Fact>
      <Fact label="Protocol" mono absent={!dev} text={dev ? `v${dev.proto} · frames up to ${dev.max_frame} B` : undefined}>
        {dev ? `v${dev.proto} · frames up to ${dev.max_frame} B` : dash}
      </Fact>
      {showClock ? (
        <Fact label="Clock" absent={!clock || clock.muted} text={clock?.text} note={clock?.drift}>
          {clock ? clock.text : dash}
        </Fact>
      ) : null}
      <Fact label="Last start" absent={!ds} text={ds ? lastStart(ds) : undefined}>
        {ds ? lastStart(ds) : dash}
      </Fact>
      {unconfirmed ? (
        <div className={styles.factWarn}>
          <Note warn>{T.unconfirmed}</Note>
        </div>
      ) : null}
      <Fact label="Free memory" mono absent={!ds} text={ds ? freeMemory(ds) : undefined}>
        {ds ? freeMemory(ds) : dash}
      </Fact>
    </dl>
  );
}

function KeyboardPanel({ dev }: { dev: DeviceInfo | null }) {
  return (
    <Panel
      title="Keyboard"
      id="dev-kbd"
      right={
        <>
          <FirmwarePanel variant="device" />
          {dev ? null : <Pill dot="off">{T.notConnected}</Pill>}
        </>
      }
    >
      <Facts dev={dev} />
    </Panel>
  );
}

/** Restart, Restart in safe mode, Restart in flash mode (device.md "Restart"). */
function RestartPanel({ linked, safe }: { linked: boolean; safe: boolean }) {
  const { client } = useService();
  const toast = useToast();
  const { restarting, begin, cancel } = useKeyboardRestart();
  const [asking, setAsking] = useState(false);
  const [busy, setBusy] = useState(false);
  const off = !linked || restarting || busy;

  const go = async (mode: RebootMode) => {
    setBusy(true);
    try {
      await client.devicesReboot(mode);
      begin(mode);
    } catch (e) {
      cancel();
      toast.error(T.couldNotRestart(toastReason(e)));
    } finally {
      setBusy(false);
    }
  };

  const caption = restarting ? null : safe ? T.notInSafeMode : !linked ? T.connectToRestart : null;
  return (
    <>
      <Panel title="Restart" id="dev-restart" right={restarting ? <Pill>{T.restarting}</Pill> : caption ? <span>{caption}</span> : null}>
        <SettingRow label="Restart" labelId="dev-restart-l" caption={T.restartCaption} captionId="dev-restart-c" disabled={safe}>
          <Btn small glyph="restart" disabled={off} onClick={() => void go("normal")}>
            Restart
          </Btn>
        </SettingRow>
        <SettingRow label="Safe mode" labelId="dev-safe-l" caption={T.safeCaption} captionId="dev-safe-c" disabled={safe}>
          <Btn small disabled={off} onClick={() => void go("safe")}>
            {T.restartSafe}
          </Btn>
        </SettingRow>
        <SettingRow label="Flash mode" labelId="dev-flash-l" caption={T.flashCaption} captionId="dev-flash-c" disabled={safe}>
          <Btn small className="danger" disabled={off} onClick={() => setAsking(true)}>
            {T.restartFlash}
          </Btn>
        </SettingRow>
        <div className={styles.under}>
          <Note warn>{T.flashWarning}</Note>
        </div>
      </Panel>
      {asking ? (
        <ConfirmDialog
          title={T.flashTitle}
          confirmLabel={T.restartFlash}
          busy={busy}
          onCancel={() => setAsking(false)}
          onConfirm={() => {
            setAsking(false);
            void go("bootloader");
          }}
        >
          <p>{T.flashBody}</p>
        </ConfirmDialog>
      ) : null}
    </>
  );
}

const NEUTRAL_TILE = {
  "--hue": "var(--m80-hue-neutral)",
  "--hue-fill": "var(--m80-hue-neutral-fill)",
  "--hue-edge": "var(--m80-hue-neutral-edge)",
} as CSSProperties;

/** The address of the restore guide; not decided yet (device.md "Open points"), so the panel opens nothing until it is. */
export const RESTORE_GUIDE_URL: string | null = null;

/** The link panel "Restore the original firmware": opens the restore guide in the system browser. */
function RestorePanel() {
  return (
    <button
      type="button"
      className={styles.link}
      onClick={() => {
        if (RESTORE_GUIDE_URL) window.open(RESTORE_GUIDE_URL, "_blank", "noopener,noreferrer");
      }}
    >
      <span className={styles.tile} style={NEUTRAL_TILE} aria-hidden="true">
        <Icon name="book" size={16} />
      </span>
      <span className={styles.linkText}>
        <span className={styles.linkTitle}>{T.restoreTitle}</span>
        <span className={styles.linkCaption}>{T.restoreCaption}</span>
      </span>
      <span className={styles.ext} aria-hidden="true">
        <Icon name="ext" size={16} />
      </span>
    </button>
  );
}

/** The panels of a running service (device.md "Layout"). */
function Panels() {
  const { availability, link } = useService();
  const safeMode = useEffectiveSafeMode();
  const dev = availability === "linked" ? (link?.device ?? null) : null;
  const linked = dev !== null;
  const safe = !linked && safeMode;
  return (
    <div className={styles.page}>
      {safe ? <SafeModeBanner /> : <KeyboardPanel dev={dev} />}
      <div className={styles.columns}>
        <RestartPanel linked={linked} safe={safe} />
        <ServicePanel variant="device">
          <ServiceRows linked={linked} />
        </ServicePanel>
      </div>
      <RestorePanel />
    </div>
  );
}

/** The Device page: firmware facts and updates, restarts, the MASS80 service, the way back to the original firmware. */
export function Device() {
  const { availability } = useService();
  const view = useServiceView();
  useRestartWatch();
  const header = <PageHeader title="Device" />;
  if (availability === "connecting" || view.state === "checking") {
    return (
      <>
        {header}
        <ConnectingState />
      </>
    );
  }
  // Every state but running replaces the body with its service body (states.md).
  if (availability === "service-down" || view.state !== "running") {
    return (
      <>
        {header}
        <ServiceDownState />
      </>
    );
  }
  return (
    <>
      {header}
      <Panels />
    </>
  );
}
