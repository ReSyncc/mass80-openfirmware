import type { CSSProperties } from "react";
import { themeAttrs, themeVars } from "./apply";
import type { ResolvedTheme } from "./types";
import styles from "./Theme.module.css";

/**
 * A small stand-in for the keyboard's Quick Actions screen in `theme`'s own colours. It sets the theme on
 * its own element (inline `--m80-*` and the switch attributes) so it does not depend on what is applied
 * to the app. Decorative: hidden from assistive technology.
 */
export function ThemePreview({ theme }: { theme: ResolvedTheme }) {
  const attrs = themeAttrs(theme);
  return (
    <div
      className={styles.preview}
      style={themeVars(theme) as CSSProperties}
      data-tile={attrs["data-tile"]}
      data-radius={attrs["data-radius"]}
      data-bar={attrs["data-bar"]}
      data-typeface={attrs["data-typeface"]}
      aria-hidden="true"
    >
      <div className={styles.pvBar}>
        <span>{theme.name}</span>
        <span>12:30</span>
      </div>
      <div className={styles.tiles}>
        {[0, 1, 2, 3].map((n) => (
          <span key={n} className={styles.tile}>
            <i />
          </span>
        ))}
      </div>
      <div className={styles.meter}>
        <b />
      </div>
    </div>
  );
}
