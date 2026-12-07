import { forwardRef } from "react";
import { ThemePreview } from "./ThemePreview";
import type { ThemeInfo } from "./types";
import styles from "./Theme.module.css";

interface Props {
  info: ThemeInfo;
  current: boolean;
  disabled?: boolean;
  tabIndex: number;
  onApply: () => void;
  onFocus: () => void;
  onExport: () => void;
  onDelete: () => void;
}

/** One theme: a button drawn from the theme's own colours, plus Export (and Delete for a user theme). */
export const ThemeCard = forwardRef<HTMLButtonElement, Props>(function ThemeCard(
  { info, current, disabled, tabIndex, onApply, onFocus, onExport, onDelete },
  ref,
) {
  const fixing = info.theme === null;
  const scheme = info.scheme === "dark" ? "Dark" : "Light";
  const label = `${info.name}, ${info.scheme} theme${current ? ", in use" : ""}${fixing ? ", needs fixing" : ""}`;
  return (
    <li className={styles.cell}>
      <button
        ref={ref}
        type="button"
        className={styles.card}
        aria-pressed={current}
        aria-label={label}
        disabled={disabled}
        tabIndex={tabIndex}
        onFocus={onFocus}
        onClick={onApply}
      >
        {info.theme ? (
          <ThemePreview theme={info.theme} />
        ) : (
          <span className={styles.fixing} aria-hidden="true">
            <b>!</b>
            <span>Needs fixing</span>
          </span>
        )}
        <span className={styles.footer}>
          <span className={styles.name}>{info.name}</span>
          {current ? (
            <span className={styles.tick} aria-hidden="true">✓</span>
          ) : !info.builtin && !info.on_keyboard ? (
            <span className={styles.scheme}>Not on the keyboard</span>
          ) : (
            <span className={styles.scheme}>{scheme}</span>
          )}
        </span>
      </button>
      <div className={styles.actions}>
        <button type="button" className={styles.small} aria-label={`Export ${info.name}`} onClick={onExport}>
          Export
        </button>
        {info.builtin ? null : (
          <button type="button" className={styles.small} aria-label={`Delete ${info.name}`} onClick={onDelete}>
            Delete
          </button>
        )}
      </div>
    </li>
  );
});
