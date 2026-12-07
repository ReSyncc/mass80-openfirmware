import { useEffect, useId, useRef, useState } from "react";
import type { Scope } from "./types";
import styles from "./Theme.module.css";

interface Props {
  value: Scope;
  /** This computer's name, or null when `profile.get` has none. */
  computer: string | null;
  disabled?: boolean;
  onChange: (next: Scope) => void;
}

export const scopeLabel = (scope: Scope, computer: string | null) =>
  scope === "global" ? "All computers" : `${computer ?? "This computer"} only`;

/** The scope control (design/components/desktop/scope-control.md): a header pill that opens a two-item menu. */
export function ScopePill({ value, computer, disabled, onChange }: Props) {
  const [open, setOpen] = useState(false);
  const menuId = useId();
  const pill = useRef<HTMLButtonElement>(null);
  const root = useRef<HTMLDivElement>(null);
  const items = useRef<(HTMLButtonElement | null)[]>([]);
  const order: Scope[] = ["global", "this_computer"];

  useEffect(() => {
    if (!open) return;
    items.current[order.indexOf(value)]?.focus();
    const away = (e: MouseEvent) => {
      if (root.current && !root.current.contains(e.target as Node)) setOpen(false);
    };
    document.addEventListener("mousedown", away);
    return () => document.removeEventListener("mousedown", away);
    // eslint-disable-next-line react-hooks/exhaustive-deps -- focus the current item when the menu opens
  }, [open]);

  const close = () => {
    setOpen(false);
    pill.current?.focus();
  };
  const choose = (s: Scope) => {
    close();
    if (s !== value) onChange(s);
  };
  const captions: Record<Scope, string> = {
    global: "The shared value, for every computer without its own",
    this_computer: `Only while the keyboard is connected to ${computer ?? "this computer"}`,
  };

  return (
    <div className={styles.scope} ref={root}>
      <button
        ref={pill}
        type="button"
        className={styles.pill}
        aria-haspopup="menu"
        aria-expanded={open}
        aria-controls={open ? menuId : undefined}
        aria-label={`View: ${scopeLabel(value, computer)}`}
        disabled={disabled}
        onClick={() => setOpen((o) => !o)}
        onKeyDown={(e) => {
          if (e.key === "ArrowDown") {
            e.preventDefault();
            setOpen(true);
          }
        }}
      >
        <span aria-hidden="true">▭</span>
        <span className={styles.pillLabel}>{scopeLabel(value, computer)}</span>
        <span aria-hidden="true">▾</span>
      </button>
      {open ? (
        <div
          id={menuId}
          role="menu"
          aria-label="View"
          className={styles.menu}
          onKeyDown={(e) => {
            const at = items.current.findIndex((el) => el === document.activeElement);
            if (e.key === "Escape" || e.key === "Tab") {
              e.preventDefault();
              close();
            } else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
              e.preventDefault();
              const step = e.key === "ArrowDown" ? 1 : -1;
              items.current[(at + step + order.length) % order.length]?.focus();
            }
          }}
        >
          {order.map((s, i) => (
            <button
              key={s}
              ref={(el) => {
                items.current[i] = el;
              }}
              type="button"
              role="menuitemradio"
              aria-checked={s === value}
              className={styles.item}
              onClick={() => choose(s)}
            >
              <span className={styles.check} aria-hidden="true">{s === value ? "✓" : ""}</span>
              <span>
                <span className={styles.itemTitle}>{scopeLabel(s, computer)}</span>
                <span className={styles.itemCaption}>{captions[s]}</span>
              </span>
            </button>
          ))}
        </div>
      ) : null}
    </div>
  );
}
