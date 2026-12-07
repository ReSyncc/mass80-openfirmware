import {
  cloneElement,
  useCallback,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type FocusEvent,
  type MouseEvent,
  type ReactElement,
} from "react";
import { createPortal } from "react-dom";
import styles from "./Tooltip.module.css";

/** Pointer rest before a tooltip shows, and the grace after leaving (tooltip.md "Behaviour"). */
export const TOOLTIP_DELAY_MS = 500;
export const TOOLTIP_LEAVE_MS = 100;

// One tooltip at a time; while one shows, moving to another anchor shows the next at once.
let current: { id: string; hide: () => void } | null = null;

type Props = { onMouseEnter?: (e: MouseEvent) => void; onMouseLeave?: (e: MouseEvent) => void; onFocus?: (e: FocusEvent) => void; onBlur?: (e: FocusEvent) => void; onClick?: (e: MouseEvent) => void; "aria-describedby"?: string };

/**
 * A short explanation next to an element (design/components/desktop/tooltip.md): shows after the pointer rests 500 ms
 * or at once on keyboard focus; hides when the pointer leaves, on blur, Escape, scroll and when the anchor is activated.
 * `children` is the one anchor element; it must be focusable for keyboard users (a disabled control with a reason keeps
 * `aria-disabled` and its tab stop, not `disabled`). The text is the anchor's `aria-describedby` description, kept in
 * the document (hidden) while the tooltip is not showing. Without `text` the child is returned as it is.
 */
export function Tooltip({ text, children }: { text: string | null | undefined; children: ReactElement<Props> }) {
  const id = useId();
  const [open, setOpen] = useState(false);
  const [pos, setPos] = useState<{ left: number; top: number } | null>(null);
  const anchor = useRef<HTMLElement | null>(null);
  const tip = useRef<HTMLDivElement>(null);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);

  const clear = () => {
    if (timer.current) clearTimeout(timer.current);
    timer.current = null;
  };
  const hide = useCallback(() => {
    clear();
    setOpen(false);
    setPos(null);
    if (current?.id === id) current = null;
  }, [id]);
  const show = useCallback(() => {
    clear();
    if (current && current.id !== id) current.hide();
    current = { id, hide };
    setOpen(true);
  }, [id, hide]);

  useEffect(() => hide, [hide]);

  // Placement: 8 below the anchor, left edges together; above when there is no room below; 8 px inside the window.
  useLayoutEffect(() => {
    if (!open || !anchor.current || !tip.current) return;
    const a = anchor.current.getBoundingClientRect();
    const t = tip.current.getBoundingClientRect();
    const left = Math.max(8, Math.min(a.left, window.innerWidth - t.width - 8));
    const below = a.bottom + 8;
    const top = below + t.height + 8 > window.innerHeight && a.top - 8 - t.height >= 8 ? a.top - 8 - t.height : below;
    setPos({ left, top });
  }, [open, text]);

  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") hide();
    };
    document.addEventListener("keydown", onKey);
    window.addEventListener("scroll", hide, true);
    return () => {
      document.removeEventListener("keydown", onKey);
      window.removeEventListener("scroll", hide, true);
    };
  }, [open, hide]);

  if (!text) return children;
  const child = children;
  const p = child.props;
  const focusVisible = (el: Element) => {
    try {
      return el.matches(":focus-visible");
    } catch {
      return true;
    }
  };
  const anchored = cloneElement(child, {
    ref: (el: HTMLElement | null) => {
      anchor.current = el;
    },
    "aria-describedby": [p["aria-describedby"], id].filter(Boolean).join(" "),
    onMouseEnter: (e: MouseEvent) => {
      p.onMouseEnter?.(e);
      clear();
      if (current) show();
      else timer.current = setTimeout(show, TOOLTIP_DELAY_MS);
    },
    onMouseLeave: (e: MouseEvent) => {
      p.onMouseLeave?.(e);
      clear();
      timer.current = setTimeout(hide, TOOLTIP_LEAVE_MS);
    },
    onFocus: (e: FocusEvent) => {
      p.onFocus?.(e);
      if (focusVisible(e.currentTarget)) show();
    },
    onBlur: (e: FocusEvent) => {
      p.onBlur?.(e);
      hide();
    },
    onClick: (e: MouseEvent) => {
      hide();
      p.onClick?.(e);
    },
  } as Partial<Props> & { ref: (el: HTMLElement | null) => void });

  return (
    <>
      {anchored}
      {createPortal(
        <div
          ref={tip}
          id={id}
          role="tooltip"
          className={styles.tip}
          hidden={!open}
          style={open ? { left: pos?.left ?? 0, top: pos?.top ?? 0, visibility: pos ? "visible" : "hidden" } : undefined}
        >
          {text}
        </div>,
        document.body,
      )}
    </>
  );
}
