import type { KeyboardEvent } from "react";
import { Bar } from "./Bar";
import styles from "./Slider.module.css";

/**
 * The slider of design/components/desktop/slider.md: a level set by dragging, at desktop size. The track is the
 * keyboard's bar (24 segments, or 12 for Dim level) with a bar-shaped thumb and an exact readout. A native range input
 * (so `role="slider"`, `aria-valuemin`, `aria-valuemax`, `aria-valuenow`) lies invisibly over the 32 px row, which is
 * the pointer target and the one tab stop; the bar and thumb are drawn under it. Whole percent. Page Up and Page Down
 * move 10. `value` null: not read yet or not set; the thumb is hidden, the bar unlit and the readout "—" (the first
 * move sets it). The page decides when to send (`onChange` for every change, `onCommit` on release, key up and blur).
 */
export function Slider({
  value,
  onChange,
  onCommit,
  min = 0,
  max = 100,
  segments = 24,
  disabled,
  invalid,
  readout,
  id,
  width,
  ...aria
}: {
  value: number | null;
  onChange: (v: number) => void;
  onCommit?: () => void;
  min?: number;
  max?: number;
  segments?: number;
  disabled?: boolean;
  invalid?: boolean;
  /** Replaces the readout text (while the value is still loading). */
  readout?: string;
  id?: string;
  /** The row's width in px (Dim level: 180); by default it fills its container. */
  width?: number;
  "aria-label"?: string;
  "aria-labelledby"?: string;
  "aria-describedby"?: string;
}) {
  const fraction = value === null ? null : Math.min(1, Math.max(0, value / max));
  const text = readout ?? (value === null ? "—" : `${value}%`);
  const lit = fraction === null ? 0 : Math.round(fraction * segments) / segments;
  const clamp = (v: number) => Math.min(max, Math.max(min, v));
  const onKeyDown = (e: KeyboardEvent<HTMLInputElement>) => {
    if (e.key !== "PageUp" && e.key !== "PageDown") return;
    e.preventDefault();
    onChange(clamp((value ?? min) + (e.key === "PageUp" ? 10 : -10)));
  };
  return (
    <div className={`${styles.row} ${disabled ? styles.disabled : ""}`} style={width ? { width } : undefined}>
      <div className={styles.track}>
        <Bar fraction={fraction} segments={segments} />
        <span className={styles.thumb} style={{ left: `${lit * 100}%`, visibility: value === null ? "hidden" : undefined }} aria-hidden="true" />
        <input
          {...aria}
          id={id}
          className={styles.input}
          type="range"
          min={min}
          max={max}
          step={1}
          value={value ?? Math.round((min + max) / 2)}
          disabled={disabled}
          aria-valuetext={value === null ? "not set" : `${value} percent`}
          aria-invalid={invalid ? true : undefined}
          onChange={(e) => onChange(Number(e.target.value))}
          onKeyDown={onKeyDown}
          onPointerUp={onCommit}
          onKeyUp={onCommit}
          onBlur={onCommit}
        />
      </div>
      <span className={styles.readout} aria-hidden="true">
        {text}
      </span>
    </div>
  );
}
