import type { ReactNode } from "react";
import styles from "./Panel.module.css";

/**
 * The panel of design/components/desktop/panel.md: a flat `surface` block with a hairline rim, padding 20, a head with
 * the title and a right-hand group (notes, pills, small buttons, a caption), an optional one-line description and the
 * body. A `section` named by its title.
 */
export function Panel({
  title,
  id,
  right,
  description,
  keepTitle,
  children,
}: {
  title: string;
  /** The title's id; the section is named by it (`aria-labelledby`). */
  id: string;
  right?: ReactNode;
  description?: ReactNode;
  /** The title is never cut: a long caption in the right group wraps instead (a head whose group does not fit beside it). */
  keepTitle?: boolean;
  children?: ReactNode;
}) {
  return (
    <section className={styles.panel} aria-labelledby={id}>
      <div className={`${styles.head} ${keepTitle ? styles.keepTitle : ""}`}>
        <h2 id={id}>{title}</h2>
        {right ? <div className={styles.right}>{right}</div> : null}
      </div>
      {description ? <p className={styles.description}>{description}</p> : null}
      <div className={styles.body}>{children}</div>
    </section>
  );
}

/**
 * The setting row of list-and-table.md: a label (medium) with an optional caption under it, and the control at the right
 * edge, vertically centred; at least 48 high with a hairline above every row but the first. When label and control do
 * not fit side by side the control goes under the label. The row names its control: pass `labelId` and `captionId` as the
 * control's `aria-labelledby` and `aria-describedby`. `as="label"` makes the whole row toggle a switch. `disabled` mutes the
 * label (it stays readable). `captionError` turns the caption to the error colour (a rule the value broke).
 */
export function SettingRow({
  label,
  labelId,
  caption,
  captionId,
  captionError,
  disabled,
  as = "div",
  children,
}: {
  label: string;
  labelId: string;
  caption?: ReactNode;
  captionId?: string;
  captionError?: boolean;
  disabled?: boolean;
  as?: "div" | "label";
  children: ReactNode;
}) {
  const Tag = as;
  return (
    <Tag className={`${styles.row} ${disabled ? styles.disabled : ""}`}>
      <span className={styles.text}>
        <span id={labelId} className={styles.label}>
          {label}
        </span>
        {caption ? (
          <span id={captionId} className={`${styles.caption} ${captionError ? styles.captionError : ""}`}>
            {caption}
          </span>
        ) : null}
      </span>
      <span className={styles.control}>{children}</span>
    </Tag>
  );
}
