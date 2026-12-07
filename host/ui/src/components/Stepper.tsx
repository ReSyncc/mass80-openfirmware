import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { DURATION_LADDER, durationWords, formatSeconds, nextRung, parseDuration, prevRung, stepRungs, unitOf } from "./duration";
import { Icon } from "./Icon";
import styles from "./Stepper.module.css";

/** Holding minus or plus repeats after this long, then at this rate (stepper.md "Behaviour"). */
export const HOLD_DELAY_MS = 400;
export const HOLD_REPEAT_MS = 100;

export type InvalidReason = "format" | "range";

/**
 * The stepper of design/components/desktop/stepper.md: a duration chosen in steps (minus, value, plus) that can also be
 * typed. The value is the one tab stop, a `role="spinbutton"` (`aria-valuenow` in seconds, `aria-valuetext` in words);
 * Up and Down step to the next and previous rung of the ladder, Page Up and Page Down three, Home and End go to the
 * limits; a digit starts typing ("7 min", "90 s", "1 h 30 min", a bare number of the current unit): Enter or leaving
 * commits, Escape cancels. Minus and plus ("Shorter", "Longer") are not tab stops; holding repeats. `onChange` gets only
 * valid whole-second values within `min` to `max`; a typed value outside them is not sent: `onInvalid` says why (and
 * null once the value is valid again) so the page can write the message. `lowest` is the effective lower limit for the
 * buttons and keys (Turn off after cannot go below Dim after); the typed range check still uses `min`.
 */
export function Stepper({
  value,
  onChange,
  onInvalid,
  min,
  max,
  lowest = min,
  rungs = DURATION_LADDER,
  format = formatSeconds,
  words = durationWords,
  invalid,
  disabled,
  id,
  ...aria
}: {
  /** Seconds; null shows a blank (not read yet). */
  value: number | null;
  onChange: (seconds: number) => void;
  onInvalid?: (reason: InvalidReason | null, text: string) => void;
  min: number;
  max: number;
  lowest?: number;
  rungs?: readonly number[];
  format?: (seconds: number) => string;
  /** The value in words for `aria-valuetext` (a page with a value that is not a duration, "Never", says it here). */
  words?: (seconds: number) => string;
  /** The page's error for this value (the rim turns to the error colour). */
  invalid?: boolean;
  disabled?: boolean;
  id?: string;
  "aria-label"?: string;
  "aria-labelledby"?: string;
  "aria-describedby"?: string;
}) {
  const [text, setText] = useState<string | null>(null); // the typed text while editing
  const [bad, setBad] = useState(false);
  const input = useRef<HTMLInputElement>(null);
  const cur = useRef(value);
  cur.current = value;
  const timers = useRef<{ delay?: ReturnType<typeof setTimeout>; repeat?: ReturnType<typeof setInterval>; held: boolean }>({ held: false });
  const low = Math.min(lowest, max);
  const atMin = value !== null && value <= low;
  const atMax = value !== null && value >= max;
  const editing = text !== null;
  const shown = editing ? text : value === null ? "" : format(value);

  const apply = (v: number) => {
    cur.current = v;
    onChange(v);
  };
  const step = (dir: 1 | -1) => {
    if (disabled || cur.current === null) return;
    const v = dir > 0 ? nextRung(cur.current, low, max, rungs) : prevRung(cur.current, low, max, rungs);
    if (v !== cur.current) apply(v);
  };
  const stop = () => {
    clearTimeout(timers.current.delay);
    clearInterval(timers.current.repeat);
  };
  useEffect(() => stop, []);
  const press = (dir: 1 | -1) => {
    timers.current.held = true;
    step(dir);
    stop();
    timers.current.delay = setTimeout(() => {
      timers.current.repeat = setInterval(() => step(dir), HOLD_REPEAT_MS);
    }, HOLD_DELAY_MS);
  };

  const cancel = () => {
    setText(null);
    setBad(false);
    onInvalid?.(null, "");
  };
  const commit = () => {
    if (text === null) return;
    const unit = cur.current === null ? 60 : unitOf(cur.current);
    const secs = parseDuration(text, unit);
    const reason: InvalidReason | null = secs === null ? "format" : secs < min || secs > max ? "range" : null;
    if (reason) {
      setBad(true);
      onInvalid?.(reason, text);
      return;
    }
    setText(null);
    setBad(false);
    onInvalid?.(null, text);
    if (secs !== cur.current) apply(secs!);
  };

  const onKeyDown = (e: KeyboardEvent<HTMLInputElement>) => {
    if (disabled) return;
    if (editing) {
      if (e.key === "Enter") {
        e.preventDefault();
        commit();
      } else if (e.key === "Escape") {
        e.preventDefault();
        cancel();
      }
      return;
    }
    const v = cur.current;
    if (/^[0-9.]$/.test(e.key) && !e.metaKey && !e.ctrlKey && !e.altKey) {
      e.preventDefault();
      setText(e.key);
      return;
    }
    if (v === null) return;
    const to =
      e.key === "ArrowUp" ? nextRung(v, low, max, rungs)
      : e.key === "ArrowDown" ? prevRung(v, low, max, rungs)
      : e.key === "PageUp" ? stepRungs(v, 3, low, max, rungs)
      : e.key === "PageDown" ? stepRungs(v, -3, low, max, rungs)
      : e.key === "Home" ? low
      : e.key === "End" ? max
      : null;
    if (to === null) return;
    e.preventDefault();
    if (to !== v) apply(to);
  };

  const err = invalid || bad;
  return (
    <div className={`${styles.box} ${editing ? styles.editing : ""} ${err ? styles.error : ""} ${disabled ? styles.disabled : ""}`}>
      <button
        type="button"
        className={styles.part}
        tabIndex={-1}
        aria-label="Shorter"
        aria-disabled={atMin || disabled ? true : undefined}
        disabled={disabled}
        onMouseDown={(e) => e.preventDefault()}
        onPointerDown={() => press(-1)}
        onPointerUp={stop}
        onPointerLeave={stop}
        onPointerCancel={stop}
        onClick={() => {
          if (timers.current.held) timers.current.held = false;
          else step(-1);
        }}
      >
        <Icon name="minus" size={14} />
      </button>
      <input
        {...aria}
        ref={input}
        id={id}
        className={styles.value}
        type="text"
        role="spinbutton"
        autoComplete="off"
        spellCheck={false}
        aria-valuenow={value ?? undefined}
        aria-valuetext={value === null ? undefined : words(value)}
        aria-valuemin={min}
        aria-valuemax={max}
        aria-invalid={err ? true : undefined}
        disabled={disabled}
        value={shown}
        // 76 px holds seven characters of mono; a longer value ("1 h 30 min") widens the box rather than being cut
        style={shown.length > 7 ? { width: `${shown.length + 2}ch` } : undefined}
        onChange={(e) => setText(e.target.value)}
        onKeyDown={onKeyDown}
        onDoubleClick={() => {
          if (disabled || editing || value === null) return;
          setText(format(value));
          requestAnimationFrame(() => input.current?.select());
        }}
        onBlur={commit}
      />
      <button
        type="button"
        className={styles.part}
        tabIndex={-1}
        aria-label="Longer"
        aria-disabled={atMax || disabled ? true : undefined}
        disabled={disabled}
        onMouseDown={(e) => e.preventDefault()}
        onPointerDown={() => press(1)}
        onPointerUp={stop}
        onPointerLeave={stop}
        onPointerCancel={stop}
        onClick={() => {
          if (timers.current.held) timers.current.held = false;
          else step(1);
        }}
      >
        <Icon name="plus" size={14} />
      </button>
    </div>
  );
}
