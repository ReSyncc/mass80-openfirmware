import { GLYPHS } from "../assets/icons/glyphs";
import styles from "./Icon.module.css";

/** A Lucide glyph from the vendored subset (assets/icons/glyphs.ts), drawn in `currentColor`. Decorative. */
export function Icon({ name, size = 16 }: { name: string; size?: number }) {
  const body = GLYPHS[name];
  if (body === undefined) throw new Error(`No icon named "${name}"`);
  return (
    <svg
      className={styles.icon}
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth={2}
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
      focusable="false"
      // Static, vendored markup (paths and shapes of the Lucide icons), never user input.
      dangerouslySetInnerHTML={{ __html: body }}
    />
  );
}
