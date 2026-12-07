import type { ButtonHTMLAttributes, ReactNode } from "react";
import { Icon } from "../components/Icon";
import { Switch as SwitchControl } from "../components/Switch";
import { Tooltip } from "../components/Tooltip";
import styles from "./Lifecycle.module.css";

/** A status pill, plain or with a dot (status-pill.md); the word carries the state, the dot is decorative. */
export function Pill({ dot, tip, children }: { dot?: "ok" | "warn" | "off"; tip?: string; children: ReactNode }) {
  const pill = (
    <span className={styles.pill} tabIndex={tip ? 0 : undefined}>
      {dot ? <span className={`${styles.dot} ${dot === "ok" ? "" : styles[dot]}`} aria-hidden="true" /> : null}
      {children}
    </span>
  );
  // A pill that carries a tooltip is a tab stop so the tooltip can be read by keyboard (status-pill.md "Behaviour").
  return tip ? <Tooltip text={tip}>{pill}</Tooltip> : pill;
}

/** The link button of button.md ("Show details", "Turn off"). */
export function LinkButton({ small, className, ...rest }: ButtonHTMLAttributes<HTMLButtonElement> & { small?: boolean }) {
  return <button type="button" {...rest} className={`${styles.link} ${small ? styles.small : ""} ${className ?? ""}`} />;
}

/**
 * A button with an optional 16 px glyph before its label (the app's `.btn`). With `reason` it is disabled the way
 * tooltip.md asks: `aria-disabled` (it stays a tab stop and does nothing) and the reason as its tooltip.
 */
export function Btn(
  props: ButtonHTMLAttributes<HTMLButtonElement> & { primary?: boolean; small?: boolean; quiet?: boolean; glyph?: string; reason?: string },
) {
  const { primary, small, quiet, glyph, children, className, reason, onClick, disabled, ...rest } = props;
  const cls = ["btn", primary ? "primary" : "", small ? "small" : "", quiet ? "quiet" : "", reason ? styles.reasoned : "", className ?? ""].filter(Boolean).join(" ");
  const btn = (
    <button
      type="button"
      {...rest}
      className={cls}
      disabled={reason ? undefined : disabled}
      aria-disabled={reason ? true : undefined}
      onClick={reason ? undefined : onClick}
    >
      {glyph ? <Icon name={glyph} size={16} /> : null}
      {children}
    </button>
  );
  return reason ? <Tooltip text={reason}>{btn}</Tooltip> : btn;
}

/** The shared switch (components/Switch) with the reason it cannot change and a tooltip. */
export function Switch({
  checked,
  disabled,
  onChange,
  label,
  reason,
  tip,
  describedBy,
}: {
  checked: boolean;
  disabled?: boolean;
  onChange: (on: boolean) => void;
  label: string;
  /** Why it cannot be changed: it stays focusable (`aria-disabled`) and the reason is its tooltip (with `tip`, the tooltip when it can be). */
  reason?: string;
  tip?: string;
  describedBy?: string;
}) {
  const sw = (
    <SwitchControl
      checked={checked}
      disabled={disabled}
      refused={Boolean(reason)}
      aria-label={label}
      aria-describedby={describedBy}
      onChange={onChange}
    />
  );
  return <Tooltip text={reason ?? tip}>{sw}</Tooltip>;
}

/** An inline note (a hint with a 16 px glyph) or, with `warn`, an inline warning under a setting row; `boxed` puts it in a surface-2 box (banner.md). */
export function Note({ glyph = "about", warn, boxed, children, end }: { glyph?: string; warn?: boolean; boxed?: boolean; children: ReactNode; end?: ReactNode }) {
  return (
    <div className={`${styles.note} ${warn ? styles.warn : ""} ${boxed ? styles.boxed : ""}`}>
      <Icon name={warn ? "warn" : glyph} size={16} />
      <span className={styles.noteText}>
        {warn ? <span className={styles.sr}>Warning: </span> : null}
        {children}
      </span>
      {end}
    </div>
  );
}

/** A path, a version or a command inside a sentence, in Geist Mono. */
export function Mono({ children }: { children: ReactNode }) {
  return <span className={styles.mono}>{children}</span>;
}
