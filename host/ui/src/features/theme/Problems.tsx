import { useEffect, useRef } from "react";
import type { Problem } from "./types";
import styles from "./Theme.module.css";

/** Every problem with the service's own `message` and the colours (`keys`) it names. */
export function ProblemList({ problems }: { problems: Problem[] }) {
  return (
    <div>
      <p className={styles.problemHead} role="status">
        <span className={styles.errorMark} aria-hidden="true">✕</span>
        <strong>{problems.length === 1 ? "1 problem" : `${problems.length} problems`}</strong>
      </p>
      <ul className={styles.problems} aria-label="Problems">
        {problems.map((p, i) => (
          <li key={`${p.rule}-${p.keys.join("+")}-${i}`}>
            <span className={styles.problemMsg}>{p.message}</span>
            {p.keys.length > 0 ? <span className={styles.problemKeys}>Colours: {p.keys.join(", ")}</span> : null}
          </li>
        ))}
      </ul>
    </div>
  );
}

/** The Problems dialog: a list and Close. Escape closes; focus starts on Close and returns afterwards. */
export function ProblemsDialog({
  title,
  lead,
  problems,
  onClose,
}: {
  title: string;
  lead?: string;
  problems: Problem[];
  onClose: () => void;
}) {
  const close = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    const prev = document.activeElement as HTMLElement | null;
    close.current?.focus();
    return () => prev?.focus?.();
  }, []);
  return (
    <div className={styles.backdrop}>
      <div
        className={styles.dialog}
        role="dialog"
        aria-modal="true"
        aria-labelledby="problems-title"
        onKeyDown={(e) => {
          if (e.key === "Escape") {
            e.stopPropagation();
            onClose();
          } else if (e.key === "Tab") {
            e.preventDefault(); // Close is the only control
            close.current?.focus();
          }
        }}
      >
        <h2 id="problems-title">{title}</h2>
        {lead ? <p>{lead}</p> : null}
        <ProblemList problems={problems} />
        <div className={styles.dialogFoot}>
          <button ref={close} type="button" className="btn" onClick={onClose}>
            Close
          </button>
        </div>
      </div>
    </div>
  );
}
