import { useEffect, useId, useRef, type ReactNode } from "react";
import { S } from "./strings";
import styles from "./Pickers.module.css";

/** A modal (design/components/desktop/dialog.md): Escape closes, Tab stays inside, focus returns to the opener. */
export function Dialog({ title, children, onClose }: { title: string; children: ReactNode; onClose: () => void }) {
  const ref = useRef<HTMLDivElement>(null);
  const id = useId();
  useEffect(() => {
    const prev = document.activeElement as HTMLElement | null;
    ref.current?.querySelector<HTMLElement>("input, button")?.focus();
    return () => prev?.focus?.();
  }, []);
  const onKeyDown = (e: React.KeyboardEvent) => {
    if (e.key === "Escape") {
      e.stopPropagation();
      onClose();
    } else if (e.key === "Tab") {
      const els = ref.current?.querySelectorAll<HTMLElement>("input:not(:disabled), button:not(:disabled), [tabindex='0']");
      if (!els?.length) return;
      const first = els[0]!;
      const last = els[els.length - 1]!;
      if (e.shiftKey && document.activeElement === first) {
        e.preventDefault();
        last.focus();
      }
      else if (!e.shiftKey && document.activeElement === last) {
        e.preventDefault();
        first.focus();
      }
    }
  };
  return (
    <div className={styles.backdrop}>
      <div ref={ref} className={styles.dialog} role="dialog" aria-modal="true" aria-labelledby={id} onKeyDown={onKeyDown}>
        <div className={styles.dialogHead}>
          <h2 id={id}>{title}</h2>
          <button type="button" className="btn quiet small" onClick={onClose}>{S.close}</button>
        </div>
        {children}
      </div>
    </div>
  );
}
