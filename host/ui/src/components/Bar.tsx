import styles from "./Bar.module.css";

/** The number of lit segments for a fraction: round(fraction x segments), clamped. */
export const litSegments = (fraction: number, segments: number): number => Math.min(segments, Math.max(0, Math.round(fraction * segments)));

/**
 * The desktop bar (design/components/desktop/storage-bar.md): the keyboard's segmented bar, or one solid bar when the
 * theme's `bar-style` is `solid` (the `data-bar` attribute on <html>). Decorative: the numbers beside it say the value.
 * Colours come from `--bar-lit` (default the accent) and `--bar-track` (default `color.track`) set by the owner.
 * `fraction` null draws the track only. `vertical` fills from the bottom (the core strip).
 */
export function Bar({
  fraction,
  segments = 24,
  size = "normal",
  vertical,
  className,
}: {
  fraction: number | null;
  segments?: number;
  size?: "normal" | "stat" | "thin";
  vertical?: boolean;
  className?: string;
}) {
  const lit = fraction === null ? 0 : litSegments(fraction, segments);
  const exact = fraction === null ? 0 : Math.min(1, Math.max(0, fraction));
  return (
    <div className={`${styles.bar} ${styles[size]} ${vertical ? styles.vertical : ""} ${className ?? ""}`} aria-hidden="true">
      <div className={styles.segments}>
        {Array.from({ length: segments }, (_, i) => (
          <span key={i} className={`${styles.seg} ${i < lit ? styles.lit : ""}`} />
        ))}
      </div>
      <div className={styles.solid}>
        <span className={styles.fill} style={vertical ? { height: `${exact * 100}%` } : { width: `${exact * 100}%` }} />
      </div>
    </div>
  );
}
