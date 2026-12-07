import { useEffect, useId, useRef, useState } from "react";
import { Icon } from "../components/Icon";
import styles from "./Panel.module.css";

export interface MenuItem {
  id: string;
  label: string;
  onChoose: () => void;
}

/**
 * A small quiet button that opens a menu (design/components/desktop/menu.md): focus moves into the menu, Up and Down
 * move and wrap, Home and End, Enter or Space chooses, Escape closes and returns focus, a click outside closes.
 */
export function MenuButton({ label, items, busy }: { label: string; items: MenuItem[]; busy?: boolean }) {
  const [open, setOpen] = useState(false);
  const [active, setActive] = useState(0);
  const button = useRef<HTMLButtonElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const id = useId();

  useEffect(() => {
    if (!open) return;
    list.current?.querySelectorAll<HTMLElement>("[role=menuitem]")[active]?.focus();
  }, [open, active]);
  useEffect(() => {
    if (!open) return;
    const on = (e: MouseEvent) => {
      if (!list.current?.contains(e.target as Node) && !button.current?.contains(e.target as Node)) setOpen(false);
    };
    document.addEventListener("mousedown", on);
    return () => document.removeEventListener("mousedown", on);
  }, [open]);

  const close = (refocus: boolean) => {
    setOpen(false);
    if (refocus) button.current?.focus();
  };
  const onKey = (e: React.KeyboardEvent) => {
    const n = items.length;
    const go = (f: () => void) => {
      e.preventDefault();
      f();
    };
    if (e.key === "ArrowDown") go(() => setActive((a) => (a + 1) % n));
    else if (e.key === "ArrowUp") go(() => setActive((a) => (a + n - 1) % n));
    else if (e.key === "Home") go(() => setActive(0));
    else if (e.key === "End") go(() => setActive(n - 1));
    else if (e.key === "Escape") {
      e.stopPropagation();
      go(() => close(true));
    } else if (e.key === "Tab") setOpen(false);
  };
  const choose = (item: MenuItem) => {
    close(false);
    item.onChoose();
  };

  return (
    <span className={styles.menuWrap}>
      <button
        ref={button}
        type="button"
        className="btn small quiet"
        aria-haspopup="menu"
        aria-expanded={open}
        aria-controls={open ? id : undefined}
        aria-busy={busy || undefined}
        onClick={() => {
          setActive(0);
          setOpen((o) => !o);
        }}
        onKeyDown={(e) => {
          if (e.key === "ArrowDown" && !open) {
            e.preventDefault();
            setActive(0);
            setOpen(true);
          }
        }}
      >
        {label}
        <Icon name="chev" size={16} />
      </button>
      {open ? (
        <div ref={list} id={id} role="menu" aria-label={label} className={styles.menu} onKeyDown={onKey}>
          {items.map((item, i) => (
            <button
              key={item.id}
              type="button"
              role="menuitem"
              tabIndex={i === active ? 0 : -1}
              className={styles.item}
              onMouseEnter={() => setActive(i)}
              onClick={() => choose(item)}
            >
              <span className={styles.itemTitle}>{item.label}</span>
            </button>
          ))}
        </div>
      ) : null}
    </span>
  );
}
