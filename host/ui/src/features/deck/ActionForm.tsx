import { useId, useState, type ReactNode } from "react";
import { Icon } from "../../components/Icon";
import { Switch } from "../../components/Switch";
import { useService } from "../../state/ServiceProvider";
import { HotkeyField, KeyCaps } from "./KeyCaps";
import { commandLine, defaultAction, hotkeyCaps, MEDIA_KEYS, type Platform, schemaProps, type FieldKey } from "./model";
import { usePlatform } from "./platform";
import { S } from "./strings";
import type { Action, ActionType, JsonSchema } from "./types";
import styles from "./ActionForm.module.css";

export interface FormError {
  field: FieldKey;
  message: string;
  step?: number;
}

interface Props {
  action: Action | null;
  types: ActionType[];
  pages: { id: string; name: string }[];
  errors: FormError[];
  onChange: (a: Action | null) => void;
  /** `multi` steps cannot hold another `multi`. */
  nested?: boolean;
  label?: string;
}

const errorOf = (errors: FormError[], field: FieldKey) => errors.find((e) => e.field === field && e.step === undefined)?.message;

function Field({ label, optional, error, htmlFor, children, actions }: { label: ReactNode; optional?: boolean; error?: string; htmlFor?: string; children: ReactNode; actions?: ReactNode }) {
  return (
    <div className={`field ${styles.field}`}>
      <label htmlFor={htmlFor}>
        {label}
        {optional ? <> <span className={styles.optional}>{S.optional}</span></> : null}
      </label>
      {actions ? <div className={styles.withAction}>{children}{actions}</div> : children}
      {error ? <p className="error-text" role="alert" id={htmlFor ? `${htmlFor}-err` : undefined}>{error}</p> : null}
    </div>
  );
}

function TextInput({ id, value, onChange, error, mono, placeholder, label }: { id: string; value: string; onChange: (v: string) => void; error?: string; mono?: boolean; placeholder?: string; label?: string }) {
  return (
    <input
      id={id}
      type="text"
      className={`input ${mono ? "mono" : ""}`}
      value={value}
      placeholder={placeholder}
      aria-label={label}
      aria-invalid={error ? true : undefined}
      aria-describedby={error ? `${id}-err` : undefined}
      onChange={(e) => onChange(e.target.value)}
    />
  );
}

const setParam = (a: Action, name: string, value: unknown): Action => {
  const params = { ...a.params };
  if (value === undefined || value === "" || (Array.isArray(value) && value.length === 0) || (value && typeof value === "object" && !Array.isArray(value) && Object.keys(value).length === 0)) {
    delete params[name];
  } else params[name] = value;
  return { ...a, params };
};

/** The action select and the fields of the chosen type (design/screens/desktop/quick-actions.md "Built-in action forms"). */
export function ActionEditor({ action, types, pages, errors, onChange, nested, label }: Props) {
  const id = useId();
  const selectable = types.filter((t) => !(nested && t.id === "multi"));
  const type = action ? types.find((t) => t.id === action.type) : undefined;
  const select = (
    <Field label={label ?? S.action} htmlFor={`${id}-type`} error={errorOf(errors, "action")}>
      <select
        id={`${id}-type`}
        className="input"
        value={action?.type ?? ""}
        onChange={(e) => onChange(e.target.value ? defaultAction(e.target.value, types) : null)}
      >
        {action === null ? <option value="">{S.chooseAction}</option> : null}
        {action && !type ? <option value={action.type}>{action.type}</option> : null}
        {selectable.map((t) => (
          <option key={t.id} value={t.id}>
            {t.name}
          </option>
        ))}
      </select>
      {type?.plugin ? <span className="hint">{S.fromPlugin(type.plugin)}</span> : null}
    </Field>
  );
  return (
    <>
      {select}
      {action ? <Fields action={action} type={type} types={types} pages={pages} errors={errors} onChange={onChange} nested={nested} /> : null}
    </>
  );
}

function Fields({ action, type, types, pages, errors, onChange, nested }: Omit<Props, "label"> & { action: Action; type?: ActionType }) {
  const id = useId();
  const { client } = useService();
  const platform = usePlatform();
  const p = action.params;
  const str = (k: string) => (typeof p[k] === "string" ? (p[k] as string) : "");
  const set = (name: string, value: unknown) => onChange(setParam(action, name, value));

  switch (action.type) {
    case "command": {
      const args = Array.isArray(p.args) ? (p.args as string[]) : [];
      return (
        <>
          <Field
            label={S.program}
            htmlFor={`${id}-program`}
            error={errorOf(errors, "program")}
            actions={
              <button type="button" className="btn small" onClick={() => void client.pickFile().then((v) => v && set("program", v))}>
                {S.choose}
              </button>
            }
          >
            <TextInput id={`${id}-program`} mono value={str("program")} onChange={(v) => onChange({ ...action, params: { ...p, program: v } })} error={errorOf(errors, "program")} />
          </Field>
          <div className={`field ${styles.field}`} role="group" aria-label={S.arguments}>
            <span className={styles.groupLabel}>{S.arguments}</span>
            {args.map((a, i) => (
              <div key={i} className={styles.withAction}>
                <TextInput id={`${id}-arg-${i}`} mono value={a} label={`${S.arguments.slice(0, -1)} ${i + 1}`} onChange={(v) => set("args", args.map((x, j) => (j === i ? v : x)))} />
                <button type="button" className="btn quiet small" aria-label={S.removeArgument(i + 1)} onClick={() => set("args", args.filter((_, j) => j !== i))}>
                  <Icon name="x" size={14} />
                </button>
              </div>
            ))}
            <div><button type="button" className="btn quiet small" onClick={() => onChange({ ...action, params: { ...p, args: [...args, ""] } })}>{S.addArgument}</button></div>
            {errorOf(errors, "args") ? <p className="error-text" role="alert">{errorOf(errors, "args")}</p> : null}
          </div>
          <Field
            label={S.workingFolder}
            optional
            htmlFor={`${id}-cwd`}
            error={errorOf(errors, "cwd")}
            actions={
              <button type="button" className="btn small" onClick={() => void client.pickFolder().then((v) => v && set("cwd", v))}>
                {S.choose}
              </button>
            }
          >
            <TextInput id={`${id}-cwd`} mono value={str("cwd")} onChange={(v) => set("cwd", v)} error={errorOf(errors, "cwd")} />
          </Field>
          <EnvRows env={(p.env && typeof p.env === "object" ? p.env : {}) as Record<string, string>} onChange={(env) => set("env", env)} error={errorOf(errors, "env")} />
        </>
      );
    }
    case "open":
      return (
        <Field
          label={S.target}
          htmlFor={`${id}-target`}
          error={errorOf(errors, "open")}
          actions={
            <>
              <button type="button" className="btn small" onClick={() => void client.pickFile().then((v) => v && set("target", v))}>{S.chooseFile}</button>
              <button type="button" className="btn small" onClick={() => void (platform === "macos" ? client.pickFolder("/Applications") : client.pickFile()).then((v) => v && set("target", v))}>{S.chooseApp}</button>
            </>
          }
        >
          <TextInput id={`${id}-target`} mono value={str("target")} onChange={(v) => onChange({ ...action, params: { ...p, target: v } })} error={errorOf(errors, "open")} />
        </Field>
      );
    case "hotkey":
      return (
        <div className={`field ${styles.field}`}>
          <HotkeyField keys={Array.isArray(p.keys) ? (p.keys as string[]) : []} onChange={(keys) => onChange({ ...action, params: { ...p, keys } })} error={errorOf(errors, "keys")} />
        </div>
      );
    case "media": {
      const enumKeys = (type?.params.properties?.key?.enum as string[] | undefined) ?? MEDIA_KEYS;
      return (
        <Field label={S.key} htmlFor={`${id}-key`}>
          <select id={`${id}-key`} className="input" value={str("key")} onChange={(e) => onChange({ ...action, params: { ...p, key: e.target.value } })}>
            {enumKeys.map((k) => (
              <option key={k} value={k}>{S.mediaKeys[k] ?? k}</option>
            ))}
          </select>
        </Field>
      );
    }
    case "text": {
      const lines = str("text").split("\n").length;
      return (
        <Field label={S.text} htmlFor={`${id}-text`} error={errorOf(errors, "text")}>
          <textarea
            id={`${id}-text`}
            className={`input ${styles.textarea}`}
            rows={Math.min(8, Math.max(3, lines))}
            value={str("text")}
            aria-invalid={errorOf(errors, "text") ? true : undefined}
            onChange={(e) => onChange({ ...action, params: { ...p, text: e.target.value } })}
          />
        </Field>
      );
    }
    case "page":
      return (
        <Field label={S.page} htmlFor={`${id}-page`} error={errorOf(errors, "page")}>
          <select id={`${id}-page`} className="input" aria-invalid={errorOf(errors, "page") ? true : undefined} value={str("page")} onChange={(e) => onChange({ ...action, params: { ...p, page: e.target.value } })}>
            <option value="">{S.vNoPage.replace(/\.$/, "")}</option>
            {pages.map((pg) => (
              <option key={pg.id} value={pg.id}>{pg.name}</option>
            ))}
          </select>
        </Field>
      );
    case "multi":
      if (nested) return null;
      return <Steps action={action} types={types} pages={pages} errors={errors} onChange={onChange} />;
    default:
      return type ? <PluginForm action={action} schema={type.params} errors={errors} onChange={onChange} /> : null;
  }
}

function EnvRows({ env, onChange, error }: { env: Record<string, string>; onChange: (env: Record<string, string>) => void; error?: string }) {
  const [rows, setRows] = useState<string[]>(() => Object.entries(env).map(([k, v]) => `${k}=${v}`));
  const commit = (next: string[]) => {
    setRows(next);
    const out: Record<string, string> = {};
    for (const r of next) {
      const at = r.indexOf("=");
      if (at > 0) out[r.slice(0, at)] = r.slice(at + 1);
    }
    onChange(out);
  };
  return (
    <div className={`field ${styles.field}`} role="group" aria-label={S.environment}>
      <span className={styles.groupLabel}>{S.environment} <span className={styles.optional}>{S.optional}</span></span>
      {rows.map((r, i) => (
        <div key={i} className={styles.withAction}>
          <input type="text" className="input mono" aria-label={`${S.environment} ${i + 1}`} placeholder="NAME=value" value={r} onChange={(e) => commit(rows.map((x, j) => (j === i ? e.target.value : x)))} />
          <button type="button" className="btn quiet small" aria-label={S.removeVariable(i + 1)} onClick={() => commit(rows.filter((_, j) => j !== i))}>
            <Icon name="x" size={14} />
          </button>
        </div>
      ))}
      <div><button type="button" className="btn quiet small" onClick={() => setRows([...rows, ""])}>{S.addVariable}</button></div>
      {error ? <p className="error-text" role="alert">{error}</p> : null}
    </div>
  );
}

function Steps({ action, types, pages, errors, onChange }: Omit<Props, "label" | "nested" | "action"> & { action: Action }) {
  const id = useId();
  const steps = (Array.isArray(action.params.steps) ? action.params.steps : []) as Action[];
  const [dragging, setDragging] = useState<number | null>(null);
  const delay = typeof action.params.delay_ms === "number" ? action.params.delay_ms : undefined;
  const write = (next: Action[]) => onChange({ ...action, params: { ...action.params, steps: next } });
  const move = (from: number, to: number) => {
    if (to < 0 || to >= steps.length || from === to) return;
    const next = [...steps];
    const [s] = next.splice(from, 1);
    next.splice(to, 0, s!);
    write(next);
  };
  return (
    <div className={`field ${styles.field}`} role="group" aria-label={S.steps}>
      <span className={styles.groupLabel}>{S.steps}</span>
      <ol className={styles.steps}>
        {steps.map((s, i) => (
          <li
            key={i}
            className={styles.step}
            onDragOver={(e) => dragging !== null && e.preventDefault()}
            onDrop={(e) => {
              e.preventDefault();
              if (dragging !== null) move(dragging, i);
              setDragging(null);
            }}
          >
            <div className={styles.stepHead}>
              <span
                className={styles.handle}
                draggable
                role="img"
                aria-label={S.stepHandle(i + 1)}
                onDragStart={() => setDragging(i)}
                onDragEnd={() => setDragging(null)}
              >
                <Icon name="grip" size={14} />
              </span>
              <strong>{S.step(i + 1)}</strong>
              <span className={styles.spacer} />
              <button type="button" className="btn quiet small" aria-label={S.moveStepUp(i + 1)} disabled={i === 0} onClick={() => move(i, i - 1)}><Icon name="arrup" size={14} /></button>
              <button type="button" className="btn quiet small" aria-label={S.moveStepDown(i + 1)} disabled={i === steps.length - 1} onClick={() => move(i, i + 1)}><Icon name="arrdn" size={14} /></button>
              <button type="button" className="btn quiet small" aria-label={S.removeStep(i + 1)} onClick={() => write(steps.filter((_, j) => j !== i))}><Icon name="x" size={14} /></button>
            </div>
            <ActionEditor
              action={s}
              types={types}
              pages={pages}
              nested
              label={`${S.action} (${S.step(i + 1).toLowerCase()})`}
              errors={errors.filter((e) => e.step === i).map((e) => ({ ...e, step: undefined }))}
              onChange={(a) => write(steps.map((x, j) => (j === i ? (a ?? x) : x)))}
            />
          </li>
        ))}
      </ol>
      <div>
        <button type="button" className="btn quiet small" onClick={() => write([...steps, defaultAction("command", types)])}>{S.addStep}</button>
      </div>
      {errorOf(errors, "steps") ? <p className="error-text" role="alert">{errorOf(errors, "steps")}</p> : null}
      <Field label={S.delayBetween} optional htmlFor={`${id}-delay`}>
        <input
          id={`${id}-delay`}
          type="number"
          min={0}
          step={50}
          className={`input mono ${styles.num}`}
          value={delay ?? ""}
          onChange={(e) => onChange(setParam(action, "delay_ms", e.target.value === "" ? undefined : Math.max(0, Math.round(Number(e.target.value)))))}
        />
      </Field>
    </div>
  );
}

/** A form generated from the form subset of JSON-Schema (ipc.md "ActionType"). */
function PluginForm({ action, schema, errors, onChange }: { action: Action; schema: JsonSchema; errors: FormError[]; onChange: (a: Action) => void }) {
  const id = useId();
  const set = (name: string, v: unknown) => onChange({ ...action, params: { ...action.params, [name]: v } });
  return (
    <>
      {schemaProps(schema).map((prop) => {
        const fid = `${id}-${prop.name}`;
        const title = prop.title ?? prop.name;
        const err = errors.find((e) => e.field === `param:${prop.name}`)?.message;
        const v = action.params[prop.name];
        if (prop.type === "boolean") {
          return (
            <div key={prop.name} className={`field ${styles.field}`}>
              <label className={styles.switch}>
                <Switch aria-labelledby={`${fid}-label`} checked={v === true} onChange={(on) => set(prop.name, on)} />
                <span id={`${fid}-label`}>{title}{!prop.required ? <> <span className={styles.optional}>{S.optional}</span></> : null}</span>
              </label>
              {prop.description ? <span className="hint">{prop.description}</span> : null}
            </div>
          );
        }
        return (
          <Field key={prop.name} label={title} optional={!prop.required} htmlFor={fid} error={err}>
            {prop.enum ? (
              <select id={fid} className="input" value={String(v ?? "")} onChange={(e) => set(prop.name, e.target.value)}>
                {prop.enum.map((o) => (
                  <option key={String(o)} value={String(o)}>{String(o)}</option>
                ))}
              </select>
            ) : prop.type === "integer" || prop.type === "number" ? (
              <input
                id={fid}
                type="number"
                className={`input mono ${styles.num}`}
                min={prop.minimum}
                max={prop.maximum}
                step={prop.type === "integer" ? 1 : "any"}
                value={typeof v === "number" ? v : ""}
                onChange={(e) => set(prop.name, e.target.value === "" ? undefined : prop.type === "integer" ? Math.round(Number(e.target.value)) : Number(e.target.value))}
              />
            ) : (
              <TextInput id={fid} value={typeof v === "string" ? v : ""} error={err} onChange={(t) => set(prop.name, t)} />
            )}
            {prop.description ? <span className="hint">{prop.description}</span> : null}
          </Field>
        );
      })}
    </>
  );
}

// ---- trust note ----

function noteLines(action: Action, types: ActionType[], computer: string, platform: Platform): string[] {
  const p = action.params;
  switch (action.type) {
    case "hotkey":
      return [S.trustHotkey(hotkeyCaps(Array.isArray(p.keys) ? (p.keys as string[]) : [], platform).joined || S.noShortcut.toLowerCase(), computer)];
    case "command":
      return [S.trustCommand];
    case "open":
      return [S.trustOpen(String(p.target ?? ""), computer)];
    case "media":
      return [S.trustMedia((S.mediaKeys[String(p.key)] ?? String(p.key)).toLowerCase(), computer)];
    case "text":
      return [S.trustText(computer)];
    case "page":
      return [];
    case "multi":
      return ((Array.isArray(p.steps) ? p.steps : []) as Action[]).flatMap((s) => noteLines(s, types, computer, platform));
    default: {
      const t = types.find((x) => x.id === action.type);
      return [S.trustPlugin(t?.name ?? action.type, t?.plugin ?? "plugin", computer)];
    }
  }
}

/** The trust note under the action (design/patterns/trust.md): the exact command line, then what the action can touch. */
export function TrustNote({ action, types, computer }: { action: Action | null; types: ActionType[]; computer: string }) {
  const platform = usePlatform();
  if (!action) return null;
  const lines = noteLines(action, types, computer, platform);
  const commands =
    action.type === "command"
      ? [action]
      : action.type === "multi"
        ? ((Array.isArray(action.params.steps) ? action.params.steps : []) as Action[]).filter((s) => s.type === "command")
        : [];
  if (lines.length === 0 && commands.length === 0) return null;
  return (
    <div className={styles.trust} data-testid="trust-note">
      <span className={styles.shield}><Icon name="shield" size={16} /></span>
      <div className={styles.trustBody}>
        {commands.map((c, i) => (
          <div key={i}>
            <code className={styles.commandLine} data-testid="command-line">{commandLine(c.params)}</code>
            {typeof c.params.cwd === "string" && c.params.cwd ? <div className="hint">{S.trustCommandIn(c.params.cwd)}</div> : null}
          </div>
        ))}
        {action.type === "multi" ? (
          <ol className={styles.noteList}>
            {lines.map((l, i) => (
              <li key={i}>{l}</li>
            ))}
          </ol>
        ) : (
          lines.map((l, i) => <p key={i}>{l}</p>)
        )}
      </div>
    </div>
  );
}

export { KeyCaps };
