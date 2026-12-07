import { useId, useRef } from "react";
import { HUE_VARS } from "./model";
import { S } from "./strings";
import styles from "./Pickers.module.css";

interface Props {
  value: number;
  /** The button has its own `bg`/`fg`: no ring, "Own colours" and a link to remove them. */
  own: boolean;
  label: string;
  onChange: (hue: number) => void;
  onUseTheme: () => void;
  error?: string;
}

/** The hue picker (design/components/desktop/hue-picker.md): nine swatches, a radio group, selection on arrow. */
export function HuePicker({ value, own, label, onChange, onUseTheme, error }: Props) {
  const refs = useRef<(HTMLButtonElement | null)[]>([]);
  const errId = useId();
  const move = (to: number) => {
    const n = (to + 9) % 9;
    onChange(n);
    refs.current[n]?.focus();
  };
  return (
    <div>
      <div className={styles.hueRow}>
        <div role="radiogroup" aria-label={label} aria-describedby={error ? errId : undefined} className={styles.swatches}>
          {HUE_VARS.map((name, i) => (
            <button
              key={name}
              ref={(el) => {
                refs.current[i] = el;
              }}
              type="button"
              role="radio"
              aria-checked={!own && value === i}
              aria-label={S.hueNames[i]}
              tabIndex={(own ? i === 0 : value === i) ? 0 : -1}
              className={`${styles.swatchHit} ${!own && value === i ? styles.swatchOn : ""}`}
              onClick={() => onChange(i)}
              onKeyDown={(e) => {
                if (e.key === "ArrowRight" || e.key === "ArrowDown") {
                  e.preventDefault();
                  move((own ? 0 : value) + 1);
                }
                else if (e.key === "ArrowLeft" || e.key === "ArrowUp") {
                  e.preventDefault();
                  move((own ? 0 : value) - 1);
                }
                else if (e.key === "Home") {
                  e.preventDefault();
                  move(0);
                }
                else if (e.key === "End") {
                  e.preventDefault();
                  move(8);
                }
              }}
            >
              <span className={styles.swatch} style={{ background: `var(--m80-hue-${name})` }} />
            </button>
          ))}
        </div>
        <span className={styles.hueName}>{own ? S.ownColours : S.hueNames[value]}</span>
        {own ? (
          <button type="button" className="btn quiet small" onClick={onUseTheme}>
            {S.useThemeColours}
          </button>
        ) : null}
      </div>
      {error ? (
        <p id={errId} className="error-text" role="alert">
          {error}
        </p>
      ) : null}
    </div>
  );
}
