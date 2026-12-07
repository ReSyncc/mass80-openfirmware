import { useEffect, useRef, type CSSProperties, type KeyboardEvent, type ReactNode } from "react";
import { Icon } from "../../components/Icon";
import styles from "./Imaging.module.css";

const ITEMS = '[role="menuitem"]:not([aria-disabled="true"]), [role="option"]:not([aria-disabled="true"])';

/**
 * The floating list of design/components/desktop/menu.md: focus moves in on open (to the current choice, else the first
 * item), Up and Down wrap, Home and End, a letter jumps to the next title, Escape closes and Tab closes, a click outside
 * closes. `onClose(true)` asks the opener to take focus back. Items are `MenuItem`s (`role` "menuitem" or "option").
 */
export function Menu({
  role = "menu",
  label,
  className,
  style,
  onClose,
  children,
}: {
  role?: "menu" | "listbox";
  label: string;
  className?: string;
  style?: CSSProperties;
  onClose: (refocus: boolean) => void;
  children: ReactNode;
}) {
  const box = useRef<HTMLDivElement>(null);
  const close = useRef(onClose);
  useEffect(() => {
    close.current = onClose;
  });

  const items = () => [...(box.current?.querySelectorAll<HTMLElement>(ITEMS) ?? [])];

  useEffect(() => {
    const all = items();
    (all.find((el) => el.getAttribute("aria-selected") === "true") ?? all[0])?.focus();
    const away = (e: MouseEvent) => {
      if (box.current && !box.current.contains(e.target as Node)) close.current(false);
    };
    document.addEventListener("mousedown", away);
    return () => document.removeEventListener("mousedown", away);
  }, []);

  const onKeyDown = (e: KeyboardEvent) => {
    const all = items();
    const at = all.indexOf(document.activeElement as HTMLElement);
    const go = (i: number) => {
      e.preventDefault();
      all[(i + all.length) % all.length]?.focus();
    };
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      onClose(true);
    } else if (e.key === "Tab") {
      onClose(false);
    } else if (e.key === "ArrowDown") go(at + 1);
    else if (e.key === "ArrowUp") go(at < 0 ? -1 : at - 1);
    else if (e.key === "Home") go(0);
    else if (e.key === "End") go(all.length - 1);
    else if (e.key.length === 1 && !e.ctrlKey && !e.metaKey && !e.altKey && e.key !== " ") {
      const c = e.key.toLowerCase();
      const next = [...all.slice(at + 1), ...all.slice(0, at + 1)].find((el) => el.textContent?.trim().toLowerCase().startsWith(c));
      if (next) {
        e.preventDefault();
        next.focus();
      }
    }
  };

  return (
    <div ref={box} role={role} aria-label={label} className={`${styles.menu} ${className ?? ""}`} style={style} onKeyDown={onKeyDown}>
      {children}
    </div>
  );
}

/** One row: a leading slot (the check on the current choice, or a glyph), the title with an optional caption, an end slot. */
export function MenuItem({
  role = "menuitem",
  title,
  caption,
  lead,
  selected,
  disabled,
  danger,
  picture,
  end,
  onSelect,
}: {
  role?: "menuitem" | "option";
  title: string;
  caption?: string;
  /** A glyph name for the leading slot. */
  lead?: string;
  /** The current choice: the check, `aria-selected` for an option. */
  selected?: boolean;
  disabled?: boolean;
  danger?: boolean;
  /** A 32 px picture in place of the leading slot (the Add image starters). */
  picture?: string | null;
  end?: ReactNode;
  onSelect: () => void;
}) {
  return (
    <button
      type="button"
      role={role}
      className={`${styles.item} ${danger ? styles.itemDanger : ""} ${picture !== undefined ? styles.pictureItem : ""}`}
      aria-disabled={disabled ? true : undefined}
      aria-selected={role === "option" ? !!selected : undefined}
      onClick={() => {
        if (!disabled) onSelect();
      }}
    >
      {picture !== undefined ? (
        picture ? <img className={styles.menuThumbImg} src={picture} alt="" /> : <span className={styles.menuThumbImg} />
      ) : (
        <span className={`${styles.lead} ${selected || !lead ? "" : styles.leadGlyph}`} aria-hidden="true">
          {selected ? <Icon name="check" /> : lead ? <Icon name={lead} /> : null}
        </span>
      )}
      <span className={styles.itemText}>
        <span className={styles.itemTitle}>{title}</span>
        {caption ? <span className={styles.itemCaption}>{caption}</span> : null}
      </span>
      {end}
    </button>
  );
}
