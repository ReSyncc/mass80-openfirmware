import type { ButtonHTMLAttributes, Ref } from "react";
import { Icon } from "./Icon";
import styles from "./Switch.module.css";

type Common = Omit<ButtonHTMLAttributes<HTMLButtonElement>, "onChange" | "type" | "role" | "children"> & {
  /** Refused for now: the control keeps its tab stop and `aria-disabled` (a Tooltip says why) but does not change. */
  refused?: boolean;
  ref?: Ref<HTMLButtonElement>;
};

/**
 * The switch of design/components/desktop/switch.md: a setting that takes effect at once. A `role="switch"` button with
 * `aria-checked`; Space and Enter toggle it, one tab stop, a 44 x 32 hit area around the 36 x 20 track. The page keeps
 * the value: `checked` shows the requested state at once and goes back when the service refuses.
 */
export function Switch({ checked, onChange, disabled, refused, ref, onClick, ...rest }: Common & { checked: boolean; onChange: (on: boolean) => void }) {
  return (
    <button
      {...rest}
      ref={ref}
      type="button"
      role="switch"
      className={styles.switch}
      aria-checked={checked}
      disabled={refused ? undefined : disabled}
      aria-disabled={refused ? true : undefined}
      onClick={(e) => {
        onClick?.(e);
        if (!refused && !disabled) onChange(!checked);
      }}
    >
      <span className={styles.knob} aria-hidden="true" />
    </button>
  );
}

/**
 * The checkbox of switch.md: an option attached to an action that has not run yet. A native checkbox, so it is
 * "checkbox, checked" to assistive technology; the label is the box's own text (box and label are one hit area).
 */
export function Checkbox({
  checked,
  onChange,
  disabled,
  children,
  id,
  ...aria
}: Pick<Common, "aria-describedby" | "id" | "disabled"> & { checked: boolean; onChange: (on: boolean) => void; children: string }) {
  return (
    <label className={`${styles.check} ${disabled ? styles.checkOff : ""}`}>
      <input {...aria} id={id} type="checkbox" className={styles.box} checked={checked} disabled={disabled} onChange={(e) => onChange(e.target.checked)} />
      <span className={styles.glyph} aria-hidden="true">
        <Icon name="check" size={12} />
      </span>
      <span>{children}</span>
    </label>
  );
}
