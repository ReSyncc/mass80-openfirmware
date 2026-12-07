import { Icon } from "../../components/Icon";
import { useFwOptional } from "../../fw/context";
import { T as FW } from "../../fw/strings";
import { Btn } from "../../lifecycle/Parts";
import styles from "./Overview.module.css";

/** The reason sentence and way 1 caption for a safe-mode start the service cannot explain (banner.md "Unknown"): the
 *  service does not report the reason yet, so this is the one the banner shows. */
export const SAFE_REASON = "It started with only the basics.";
export const SAFE_WAY1 = "Tap Start normally on the keyboard screen.";
export const SAFE_WAY2 = "Tap Flash mode on the keyboard, then use a flashing tool. See Restore the original firmware on the Device page.";

/**
 * The safe-mode banner (banner.md): replaces the Keyboard panel while the link is down and the chip's own USB port is
 * listed. The ways are steps on the keyboard, not buttons: the app cannot restart a keyboard in safe mode.
 */
export function SafeModeBanner() {
  const fw = useFwOptional();
  const status = fw?.status;
  // While this computer knows the keyboard (its flashing port is on the bus and a record exists), and no recovery is
  // pending (then the banner is not shown at all): the firmware button. It reads "Write the firmware again…" when the
  // keyboard already runs the build this app carries (FU-DC5).
  const kb = status?.keyboard;
  const offer = !!kb && kb.console && kb.recorded && !status?.recovery;
  const same = !!status?.bundled && !!kb && status.bundled.build === kb.build;
  return (
    <section className={styles.safe} aria-labelledby="ov-safe">
      <span className={styles.safeTile} aria-hidden="true">
        <Icon name="warn" size={20} />
      </span>
      <div className={styles.safeText}>
        <h2 id="ov-safe">The keyboard is in safe mode</h2>
        <p>{SAFE_REASON} Quick Actions, stats, files and plugins are paused, and this app cannot change anything until the keyboard starts normally.</p>
        <ol className={styles.ways}>
          <li className={styles.way}>
            <span className={styles.num} aria-hidden="true">
              1
            </span>
            <span>
              <span className={styles.wayTitle}>Start normally</span>
              <span className={styles.wayCaption}>{SAFE_WAY1}</span>
            </span>
          </li>
          <li className={styles.way}>
            <span className={styles.num} aria-hidden="true">
              2
            </span>
            <span>
              <span className={styles.wayTitle}>Write other firmware</span>
              <span className={styles.wayCaption}>{SAFE_WAY2}</span>
            </span>
          </li>
        </ol>
        {offer ? (
          <div className={styles.safeAction}>
            <Btn aria-busy={fw?.busy.has("bundled") || undefined} disabled={fw?.busy.has("bundled")} onClick={() => void fw?.openReview({ kind: "bundled" })}>
              {same ? FW.writeTheFirmwareAgain : FW.updateTheFirmware}
            </Btn>
          </div>
        ) : null}
      </div>
    </section>
  );
}
