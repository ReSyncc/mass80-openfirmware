import { useNow } from "./hooks";
import styles from "./Overview.module.css";

const two = (n: number) => String(n).padStart(2, "0");

/** "THURSDAY 12 NOVEMBER" (the large date of an idle Home). */
export function bigDate(d: Date): string {
  const day = d.toLocaleDateString("en-GB", { weekday: "long" });
  const month = d.toLocaleDateString("en-GB", { month: "long" });
  return `${day} ${d.getDate()} ${month}`.toUpperCase();
}

/**
 * The keyboard screen at 280 (device-preview.md): the 480 x 480 Home laid out at its true size and scaled once.
 * Live: the current time and date and this computer's name, in the active theme. The widgets (media, stats strips),
 * the wallpaper and the sound entry point are not drawn: no contract delivers the media widget, and the wallpaper
 * is the imaging feature's (the spec's open point); an idle Home is complete without them.
 */
export function DevicePreview({ computer, live = true }: { computer: string | null; live?: boolean }) {
  const now = new Date(useNow());
  // No link (no keyboard, safe mode): the placeholder, never a Home screen the app cannot know (overview.md).
  if (!live) return <div className={`${styles.frame} ${styles.framePlaceholder}`} role="img" aria-label="Keyboard screen preview: not available" />;
  return (
    <div className={styles.frame} role="img" aria-label="Keyboard screen preview: Home">
      <div className={styles.screen} aria-hidden="true">
        <div className={styles.chip}>{computer ?? ""}</div>
        <div className={styles.bigTime}>{`${two(now.getHours())}:${two(now.getMinutes())}`}</div>
        <div className={styles.bigDate}>{bigDate(now)}</div>
        <div className={styles.pager}>
          <i />
          <i />
          <i />
          <i />
          <i />
        </div>
      </div>
    </div>
  );
}
