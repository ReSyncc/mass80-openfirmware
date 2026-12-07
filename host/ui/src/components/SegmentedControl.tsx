import { useRef, type KeyboardEvent } from "react";
import { Icon } from "./Icon";
import { Tooltip } from "./Tooltip";
import styles from "./SegmentedControl.module.css";

export interface SegmentOption<T extends string | number> {
  value: T;
  label: string;
  /** A 14 px glyph before the label (the theme editor's Dark and Light); decorative, the label names the option. */
  glyph?: string;
}

/**
 * The segmented control of design/components/desktop/segmented-control.md: two to four short options that apply at
 * once; the selected one is a raised segment, never the accent. A `radiogroup` named by its visible label
 * (`aria-labelledby`, or `aria-label`); one tab stop, on the selected segment; Left, Right, Up and Down move the
 * selection and apply it, Home and End jump to the ends. `refused` keeps the tab stop and `aria-disabled` and says
 * why in a tooltip (`reason`); `disabled` is the native state. A null `value` selects nothing (a setting that is not known
 * or not available: the tab stop is then on the first segment).
 */
export function SegmentedControl<T extends string | number>({
  options,
  value,
  onChange,
  disabled,
  refused,
  reason,
  wide,
  ...aria
}: {
  options: readonly SegmentOption<T>[];
  value: T | null;
  onChange: (v: T) => void;
  disabled?: boolean;
  refused?: boolean;
  reason?: string;
  /** The track fills its container and the segments share it equally. */
  wide?: boolean;
  "aria-label"?: string;
  "aria-labelledby"?: string;
  id?: string;
}) {
  const refs = useRef<(HTMLButtonElement | null)[]>([]);
  const idle = disabled || refused;
  const at = value === null ? -1 : Math.max(0, options.findIndex((o) => o.value === value));
  const choose = (i: number, focus: boolean) => {
    const o = options[i];
    if (!o || idle) return;
    if (focus) refs.current[i]?.focus();
    if (o.value !== value) onChange(o.value);
  };
  const onKey = (e: KeyboardEvent, i: number) => {
    if (idle) return;
    const n = options.length;
    const to =
      e.key === "ArrowRight" || e.key === "ArrowDown" ? (i + 1) % n
      : e.key === "ArrowLeft" || e.key === "ArrowUp" ? (i - 1 + n) % n
      : e.key === "Home" ? 0
      : e.key === "End" ? n - 1
      : null;
    if (to === null) return;
    e.preventDefault();
    choose(to, true);
  };
  return (
    <div {...aria} role="radiogroup" className={`${styles.track} ${wide ? styles.wide : ""} ${disabled ? styles.disabled : ""}`} aria-disabled={idle ? true : undefined}>
      {options.map((o, i) => {
        const on = i === at;
        const seg = (
          <button
            key={String(o.value)}
            ref={(el) => {
              refs.current[i] = el;
            }}
            type="button"
            role="radio"
            className={styles.segment}
            aria-checked={on}
            aria-disabled={refused ? true : undefined}
            disabled={disabled}
            tabIndex={on || (at < 0 && i === 0) ? 0 : -1}
            onClick={() => choose(i, false)}
            onKeyDown={(e) => onKey(e, i)}
          >
            {o.glyph ? <Icon name={o.glyph} size={14} /> : null}
            {o.label}
          </button>
        );
        return refused && reason ? <Tooltip key={String(o.value)} text={reason}>{seg}</Tooltip> : seg;
      })}
    </div>
  );
}
