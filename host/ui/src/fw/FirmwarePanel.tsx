import type { ReactNode } from "react";
import { Icon } from "../components/Icon";
import { Btn } from "../lifecycle/Parts";
import { FIRMWARE_CAPTION } from "./client";
import { useFwOptional } from "./context";
import { projectVersion } from "./format";
import { MenuButton, type MenuItem } from "./Menu";
import { needsAttention, resultTitle } from "./model";
import styles from "./Panel.module.css";
import { T } from "./strings";
import type { FwStatus } from "./types";

type Tone = "text-2" | "muted" | "text";

interface HeadModel {
  caption: ReactNode;
  tone: Tone;
  /** A 16 px glyph before the caption. */
  glyph?: { name: string; tone: "ok" | "error" };
  button?: { label: string; glyph?: string; primary?: boolean; action: "show_job" | "write_again" | "update" };
  more: boolean;
}

const mono = (s: string) => <span className={styles.mono}>{s}</span>;

/** The caption, button and More of the firmware status: the first row of device.md's table that applies. */
export function headModel(status: FwStatus): HeadModel | null {
  const job = status.job;
  if (job && !job.result) return { caption: T.updating, tone: "text-2", button: { label: T.showProgress, action: "show_job" }, more: false };
  if (status.recovery) {
    return {
      caption: T.needsWriting,
      tone: "text",
      glyph: { name: "alert", tone: "error" },
      button: { label: T.writeItAgain, primary: true, action: "write_again" },
      more: true,
    };
  }
  if (needsAttention(job)) {
    return { caption: resultTitle(job, { previous: status.previous, keyboard: status.keyboard }), tone: "text", button: { label: T.show, action: "show_job" }, more: true };
  }
  const b = status.bundled;
  const update = { label: T.updateAction, glyph: "download", action: "update" } as const;
  switch (status.offer) {
    case "update":
      return { caption: b ? <>{mono(projectVersion(b.project, b.version))} {T.isAvailable}</> : null, tone: "text-2", button: update, more: true };
    case "up_to_date":
      return { caption: T.upToDate, tone: "muted", glyph: { name: "check", tone: "ok" }, more: true };
    case "same_version":
      return { caption: <>{T.anotherBuildOf} {mono(b?.version ?? "")}</>, tone: "text-2", button: update, more: true };
    case "older":
      return { caption: <>{T.newerBefore} {mono(b?.version ?? "")} {T.newerAfter}</>, tone: "muted", more: true };
    default:
      return { caption: b ? null : T.noFirmware, tone: "muted", more: true };
  }
}

/**
 * The firmware status of the Keyboard panel's head: a caption, at most one small button and the "More" menu. It lives
 * in Overview's Keyboard panel until the Device page exists (docs/contracts/fw-update/README.md "Where it starts");
 * `variant` names the page that holds it. A service without `fw.*` shows only the old caption.
 */
export function FirmwarePanel(props: { variant: "overview" | "device" }) {
  const fw = useFwOptional();
  if (!fw) return null; // outside an FwProvider (a screen rendered on its own): nothing known
  const { status, available, busy } = fw;
  if (available === false) {
    return (
      <div className={styles.group} data-fw={props.variant}>
        <span className={`${styles.caption} ${styles.muted}`}>{FIRMWARE_CAPTION}</span>
      </div>
    );
  }
  if (!status) return null;
  const head = headModel(status);
  if (!head) return null;

  const items: MenuItem[] = [{ id: "file", label: T.installFromFile, onChoose: () => void fw.chooseFile() }];
  if (status.previous) items.push({ id: "previous", label: T.putBack(status.previous.version), onChoose: () => void fw.openReview({ kind: "previous" }) });

  const run = (a: NonNullable<HeadModel["button"]>["action"]) => {
    if (a === "show_job") fw.showJob();
    else if (a === "write_again") void fw.openReview({ kind: "recovery" });
    else void fw.openReview({ kind: "bundled" });
  };
  const key = head.button?.action === "write_again" ? "recovery" : head.button?.action === "update" ? "bundled" : "";
  const checking = key !== "" && busy.has(key);

  return (
    <div className={styles.group} data-fw={props.variant}>
      {head.caption ? (
        <span className={`${styles.caption} ${head.tone === "muted" ? styles.muted : head.tone === "text" ? styles.text : ""}`} aria-live="polite">
          {head.glyph ? (
            <span className={styles[head.glyph.tone]}>
              <Icon name={head.glyph.name} size={16} />
            </span>
          ) : null}
          <span>{head.caption}</span>
        </span>
      ) : null}
      {head.button ? (
        <Btn small primary={head.button.primary} glyph={head.button.glyph} aria-busy={checking || undefined} disabled={checking} onClick={() => run(head.button!.action)}>
          {head.button.label}
        </Btn>
      ) : null}
      {head.more ? <MenuButton label={T.more} items={items} busy={busy.has("file") || busy.has("previous")} /> : null}
    </div>
  );
}
