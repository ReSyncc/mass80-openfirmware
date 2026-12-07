import { useEffect, useId, useRef } from "react";
import { Icon } from "../../components/Icon";
import { SegmentedControl, type SegmentOption } from "../../components/SegmentedControl";
import { ActionEditor, TrustNote, type FormError } from "./ActionForm";
import { HuePicker } from "./HuePicker";
import { IconPicker } from "./IconPicker";
import { MiniTile } from "./Tile";
import { formatMs, resultWords } from "./format";
import { S } from "./strings";
import type { DeckEditor } from "./useDeckEditor";
import type { Kind } from "./types";
import styles from "./Inspector.module.css";

export const INSPECTOR_ID = "deck-inspector";
const KINDS: Kind[] = ["push", "toggle", "folder"];

const KIND_OPTIONS: readonly SegmentOption<Kind>[] = KINDS.map((k) => ({ value: k, label: S.kinds[k] }));

/** The button inspector (design/screens/desktop/quick-actions.md "Inspector order"). */
export function Inspector({ ed }: { ed: DeckEditor }) {
  const id = useId();
  const label = useRef<HTMLInputElement>(null);
  const sel = ed.selected;
  const b = sel?.button ?? null;

  useEffect(() => {
    if (ed.focusLabel > 0) label.current?.focus();
  }, [ed.focusLabel]);

  // A Save that found an invalid field selected its button: focus the first invalid field.
  useEffect(() => {
    if (ed.focusInvalid === 0) return;
    const panel = document.getElementById(INSPECTOR_ID);
    const el =
      panel?.querySelector<HTMLElement>('[aria-invalid="true"]') ??
      panel?.querySelector<HTMLElement>('[role="alert"]')?.closest(".field")?.querySelector<HTMLElement>("input, select, textarea, button");
    el?.focus();
  }, [ed.focusInvalid, sel?.button.id]);

  const errors: FormError[] = b ? ed.errorsFor(b.id) : [];
  const err = (f: string) => errors.find((e) => e.field === f && e.step === undefined)?.message;
  const actionErrors = errors.filter((e) => !["cell", "label", "icon", "hue", "kind", "target"].includes(e.field));

  const actions = (
    <div className={styles.actions}>
      <button
        type="button"
        className="btn primary"
        disabled={!ed.canSave || ed.save === "saving"}
        onClick={() => void ed.doSave()}
      >
        {ed.save === "saving" ? S.saving : S.save}
      </button>
      <button type="button" className="btn" disabled={!b} onClick={ed.duplicate}>
        {S.duplicate}
      </button>
      <span className={styles.spacer} />
      <button type="button" className="btn quiet danger" disabled={!b} onClick={() => b && ed.remove(b.id)}>
        {S.remove}
      </button>
    </div>
  );

  if (!b || !sel) {
    return (
      <div className={`card ${styles.panel}`} id={INSPECTOR_ID}>
        <div className={styles.empty}>
          <p className="muted">{S.nothingSelected}</p>
        </div>
        {actions}
      </div>
    );
  }

  const isFolder = b.kind === "folder";
  const own = b.bg !== null || b.fg !== null;
  const result = ed.testResult && ed.testResult.buttonId === b.id ? ed.testResult.result : null;
  const folderTargets = ed.draft.filter((p, i) => i > 0 && p.id !== sel.page.id);
  const canTest = !!b.action && !actionErrors.length && !ed.testing;

  return (
    <div className={`card ${styles.panel}`} id={INSPECTOR_ID} aria-label={S.title}>
      <div className={styles.body}>
        <div className={styles.head}>
          <MiniTile button={b} />
          <div className={styles.headText}>
            <div className={styles.name}>{b.label || S.noLabel}</div>
            <div className={styles.caption}>{S.rowColumn(b.y + 1, b.x + 1, sel.page.name)}</div>
          </div>
          {b.imported ? (
            <span className="badge warn">{S.imported}</span>
          ) : !isFolder && b.action && !ed.isTested(b) ? (
            <span className="badge warn">{S.notTested}</span>
          ) : null}
          {!isFolder ? (
            <button type="button" className="btn small" disabled={!canTest} onClick={() => void ed.runTest(b.id)}>
              <Icon name="playo" size={14} />
              {ed.testing ? S.testing : S.test}
            </button>
          ) : null}
        </div>
        {b.imported ? <p className={styles.importedCaption}>{S.importedCaption}</p> : null}
        {err("cell") ? <p className="error-text" role="alert">{err("cell")}</p> : null}

        <div className="field">
          <label htmlFor={`${id}-label`}>{S.label}</label>
          <input
            id={`${id}-label`}
            ref={label}
            className="input"
            type="text"
            value={b.label}
            aria-invalid={err("label") ? true : undefined}
            aria-describedby={err("label") ? `${id}-label-err` : undefined}
            onChange={(e) => ed.setLabel(b.id, e.target.value)}
          />
          {err("label") ? <p id={`${id}-label-err`} className="error-text" role="alert">{err("label")}</p> : null}
        </div>

        <div className="field" role="group" aria-labelledby={`${id}-icon`}>
          <span id={`${id}-icon`} className={styles.fieldLabel}>{S.icon}</span>
          <IconPicker current={b.icon_src} hue={b.hue} onPick={(src) => ed.patchButton(b.id, { icon_src: src, icon_fill: src.startsWith("lib:") ? false : b.icon_fill })} error={err("icon")} />
        </div>

        <div className="field" role="group" aria-labelledby={`${id}-colour`}>
          <span id={`${id}-colour`} className={styles.fieldLabel}>{S.colour}</span>
          <HuePicker
            value={b.hue}
            own={own}
            label={S.colour}
            error={err("hue")}
            onChange={(hue) => ed.patchButton(b.id, { hue, bg: null, fg: null })}
            onUseTheme={() => ed.patchButton(b.id, { bg: null, fg: null })}
          />
        </div>

        <div className="field" role="group" aria-labelledby={`${id}-kind`}>
          <span id={`${id}-kind`} className={styles.fieldLabel}>{S.kind}</span>
          <SegmentedControl
            wide
            aria-labelledby={`${id}-kind`}
            options={KIND_OPTIONS}
            value={b.kind}
            onChange={(kind) => ed.patchButton(b.id, kind === "folder" ? { kind, action: null } : { kind, target: null })}
          />
          {b.kind === "toggle" ? <span className="hint">{S.toggleCaption}</span> : null}
        </div>

        {isFolder ? (
          <div className="field">
            <label htmlFor={`${id}-opens`}>{S.opens}</label>
            <select
              id={`${id}-opens`}
              className="input"
              value={b.target ?? ""}
              aria-invalid={err("target") ? true : undefined}
              onChange={(e) => {
                if (e.target.value === "__new") {
                  const pid = ed.addPage();
                  if (pid) ed.patchButton(b.id, { target: pid });
                } else ed.patchButton(b.id, { target: e.target.value || null });
              }}
            >
              <option value="">{S.vNoPage.replace(/\.$/, "")}</option>
              {folderTargets.map((p) => (
                <option key={p.id} value={p.id}>{p.name}</option>
              ))}
              {ed.draft.length < 16 ? <option value="__new">{S.newPage}</option> : null}
            </select>
            {err("target") ? <p className="error-text" role="alert">{err("target")}</p> : null}
          </div>
        ) : (
          <ActionEditor
            action={b.action}
            types={ed.types}
            pages={ed.draft.map((p) => ({ id: p.id, name: p.name }))}
            errors={actionErrors}
            onChange={(a) => ed.setAction(b.id, a)}
          />
        )}

        {!isFolder ? <TrustNote action={b.action} types={ed.types} computer={ed.computer} /> : null}

        {result ? (
          <div className={styles.result} data-testid="test-result" data-result={result.result}>
            <div className={styles.resultLine}>
              <ResultGlyph result={result.result} still={result.detail === "still running"} />
              <span>{result.detail === "still running" ? S.stillRunning : resultWords(result.result, result.detail, result.ms)}</span>
            </div>
            {result.log ? (
              <pre className={styles.log}>{result.log}</pre>
            ) : null}
          </div>
        ) : null}
      </div>
      {actions}
    </div>
  );
}

export function ResultGlyph({ result, still }: { result: "ok" | "failed" | "refused"; still?: boolean }) {
  const name = still ? "clock" : result === "ok" ? "check" : result === "failed" ? "x" : "refused";
  const cls = still ? styles.glyphMuted : result === "ok" ? styles.glyphOk : result === "failed" ? styles.glyphError : styles.glyphOff;
  return <span className={cls}><Icon name={name} size={16} /></span>;
}

export { formatMs };
