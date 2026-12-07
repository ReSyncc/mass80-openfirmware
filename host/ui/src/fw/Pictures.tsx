import styles from "./Flow.module.css";

// The two pictures of the catch: design/assets/illustrations/usb-unplug.svg and usb-plug-in.svg, drawn through the
// three classes (body fill, line stroke, accent stroke) so the tokens colour them (fw.test.tsx keeps them equal).
export const PICTURE_PATHS = {
  unplug: {
    body: "M-8 32H172A12 12 0 0 1 184 44V76A12 12 0 0 1 172 88H-8Z",
    port: { x: 154, y: 53, width: 24, height: 14, rx: 7 },
    tip: "M262 55H245A5 5 0 0 0 245 65H262",
    plug: { x: 262, y: 45, width: 56, height: 30, rx: 8 },
    cable: "M318 60H480",
    arrow: "M196 60H228M221 53L228 60L221 67",
  },
  plug_in: {
    body: "M-8 32H172A12 12 0 0 1 184 44V76A12 12 0 0 1 172 88H-8Z",
    port: { x: 154, y: 53, width: 24, height: 14, rx: 7 },
    tip: "M226 55H209A5 5 0 0 0 209 65H226",
    plug: { x: 226, y: 45, width: 56, height: 30, rx: 8 },
    cable: "M282 60H480",
    arrow: "M264 27H204M211 20L204 27L211 34",
  },
} as const;

/** The unplug or the plug-in picture: 472 x 120 on `surface-2`, decorative (the title and the paragraph say it all). */
export function Picture({ kind }: { kind: "unplug" | "plug_in" }) {
  const p = PICTURE_PATHS[kind];
  return (
    <svg
      className={styles.picture}
      width={472}
      height={120}
      viewBox="0 0 472 120"
      fill="none"
      strokeWidth={2}
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
      focusable="false"
      data-picture={kind}
    >
      <path className={`${styles.illBody} ${styles.illLine}`} d={p.body} />
      <rect className={styles.illLine} {...p.port} />
      <path className={styles.illLine} d={p.tip} />
      <rect className={styles.illLine} {...p.plug} />
      <path className={styles.illLine} d={p.cable} />
      <path className={styles.illAccent} d={p.arrow} />
    </svg>
  );
}
