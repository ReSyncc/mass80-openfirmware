import { useCallback, useEffect, useRef, useState, type KeyboardEvent } from "react";
import { ConfirmDialog } from "../../components/ConfirmDialog";
import { PageHeader } from "../../components/PageHeader";
import { ConnectingState, ServiceDownState } from "../../components/States";
import { ServiceError, describeError } from "../../service/errors";
import { useService } from "../../state/ServiceProvider";
import { useToast } from "../../state/Toasts";
import { useNotification } from "../../state/useNotification";
import { PanelSlot } from "../PanelSlot";
import { ProblemsDialog } from "./Problems";
import { ScopePill } from "./ScopePill";
import { ThemeCard } from "./ThemeCard";
import type { Active, Problem, Scope, ThemeInfo, ThemeNotification, ThemeSlots } from "./types";
import styles from "./Theme.module.css";

export const SAVED_PILL_MS = 2000;

/** "Every page opens on All computers when the app starts; the choice is remembered per page while it runs." */
let viewMemory: Scope = "global";
/** For tests: the state of a fresh app start. */
export const resetAppearanceView = () => {
  viewMemory = "global";
};

const BUILTIN_NAMES: [string, string][] = [
  ["graphite", "Graphite"],
  ["slate", "Slate"],
  ["midnight", "Midnight"],
  ["ember", "Ember"],
  ["paper", "Paper"],
];

const baseName = (path: string) => path.split(/[\\/]/).pop() || path;
const joinPath = (dir: string, file: string) => {
  const sep = dir.includes("\\") && !dir.includes("/") ? "\\" : "/";
  return dir.endsWith(sep) ? dir + file : dir + sep + file;
};
/** What the service said, without the "Invalid input:" framing of `describeError` for a rejected request. */
const reasonOf = (e: unknown) => (e instanceof ServiceError && e.kind === "rpc" ? e.message : describeError(e));
const problemsOf = (e: unknown): Problem[] => {
  const errors = e instanceof ServiceError ? (e.data as { errors?: unknown } | undefined)?.errors : undefined;
  return Array.isArray(errors) ? (errors as Problem[]) : [];
};
const dataKey = (e: unknown): string | undefined =>
  e instanceof ServiceError ? (e.data as { key?: string } | undefined)?.key : undefined;

type Save = "idle" | "saving" | "saved" | "failed";
interface ProblemsView {
  title: string;
  lead?: string;
  problems: Problem[];
}

export function ThemeScreen() {
  const { client, availability, connection } = useService();
  const toast = useToast();

  const [themes, setThemes] = useState<ThemeInfo[] | null>(null);
  const [active, setActive] = useState<Active | null>(null);
  /** The id each slot holds, from a service that reports them (gaps1 row 7); null from an older one. */
  const [slots, setSlots] = useState<ThemeSlots | null>(null);
  const [computer, setComputer] = useState<string | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [view, setViewState] = useState<Scope>(viewMemory);
  const [save, setSave] = useState<Save>("idle");
  const [problems, setProblems] = useState<ProblemsView | null>(null);
  const [replacing, setReplacing] = useState<string | null>(null);
  const [deleting, setDeleting] = useState<ThemeInfo | null>(null);
  const [busy, setBusy] = useState(false);
  const [focusAt, setFocusAt] = useState(0);

  const alive = useRef(true);
  const pushed = useRef({ active: false, themes: false });
  const savedTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const cards = useRef<(HTMLButtonElement | null)[]>([]);
  const grid = useRef<HTMLUListElement>(null);

  const setView = (v: Scope) => {
    viewMemory = v;
    setViewState(v);
  };

  const differs = active !== null && view === "global" && active.scope === "this_computer";
  const sharedSlot = differs && slots !== null;
  /** The theme the ring marks: the shared slot's while the view shows it, otherwise the one in effect. */
  const ringId = sharedSlot ? slots!.global : active?.id;

  const load = useCallback(async () => {
    setLoadError(null);
    pushed.current = { active: false, themes: false };
    try {
      const [list, got, name] = await Promise.all([client.themeList(), client.themeGet(), client.themeProfileName()]);
      if (!alive.current) return;
      if (!pushed.current.themes) setThemes(list.themes);
      if (!pushed.current.active) setActive(got.active);
      setSlots(got.slots ?? null);
      setComputer(name);
    } catch (e) {
      if (alive.current) setLoadError(describeError(e));
    }
  }, [client]);

  useEffect(() => {
    alive.current = true;
    if (connection === "up") void load();
    return () => {
      alive.current = false;
      if (savedTimer.current) clearTimeout(savedTimer.current);
    };
  }, [load, connection]);

  // The service is the source of truth: the ring moves when it says so.
  useNotification<ThemeNotification | null>("theme", (p) => {
    if (!p || typeof p !== "object") return;
    if ("active" in p && p.active) {
      pushed.current.active = true;
      setActive(p.active);
      // The slot in effect holds the theme that was just announced.
      const slot = p.active.scope;
      setSlots((cur) => (cur ? { ...cur, [slot]: p.active.id } : cur));
    }
    if ("themes" in p && Array.isArray(p.themes)) {
      pushed.current.themes = true;
      setThemes(p.themes);
    }
  });

  /** Re-reads the list and the theme in effect (after an import or delete; notifications also cover it). */
  const reload = useCallback(async () => {
    try {
      const [list, got] = await Promise.all([client.themeList(), client.themeGet()]);
      if (!alive.current) return;
      setThemes(list.themes);
      setActive(got.active);
      setSlots(got.slots ?? null);
    } catch {
      /* the next notification corrects it */
    }
  }, [client]);

  const markSaved = () => {
    setSave("saved");
    if (savedTimer.current) clearTimeout(savedTimer.current);
    savedTimer.current = setTimeout(() => alive.current && setSave("idle"), SAVED_PILL_MS);
  };

  const apply = async (info: ThemeInfo) => {
    if (info.theme === null) {
      // Needs fixing: the editor is a later lane, so show what is wrong instead.
      setProblems({ title: `“${info.name}” needs fixing`, problems: info.errors });
      return;
    }
    // In the "<Computer> only" view an edit goes to this computer's own value; in "All computers" to the
    // slot in effect (which is the shared one, or the page shows the interim form instead of the cards).
    const own = view === "this_computer";
    // "All computers" while this computer uses its own theme: the shared slot (only a service that reports `slots`).
    const shared = sharedSlot;
    if (active && info.id === ringId && (!own || active.scope === "this_computer")) return;
    setSave("saving");
    try {
      const r = await client.themeSet(own ? { id: info.id, scope: "this_computer" } : shared ? { id: info.id, slot: "global" } : { id: info.id });
      if (!alive.current) return;
      setActive(r.active);
      // As the service reports it: editing the shared slot while this computer's own was never set stores that one
      // first, as the copy of the shared one it read as (host/docs/ipc/theme.md "The other slot"), so it is no longer null.
      if (shared) setSlots((cur) => (cur ? { ...cur, global: info.id, this_computer: cur.this_computer ?? cur.global } : cur));
      markSaved();
    } catch (e) {
      if (!alive.current) return;
      setSave("failed");
      toast.error(`Could not apply ${info.name}: ${reasonOf(e)}`);
    }
  };

  const switchToShared = async () => {
    setSave("saving");
    try {
      const r = await client.themeSet({ scope: "global" });
      if (!alive.current) return;
      setActive(r.active);
      markSaved();
    } catch (e) {
      if (!alive.current) return;
      setSave("failed");
      toast.error(`Could not switch: ${reasonOf(e)}`);
    }
  };

  const doExport = async (info: ThemeInfo) => {
    const dir = await client.pickFolder();
    if (!dir) return;
    try {
      await client.themeExport(info.id, joinPath(dir, `${info.id}.json`));
      toast.success(`Exported ${info.name}`);
    } catch (e) {
      toast.error(`Could not export ${info.name}: ${reasonOf(e)}`);
    }
  };

  const doImport = async (path: string, replace: boolean) => {
    const file = baseName(path);
    setBusy(true);
    try {
      const { id } = await client.themeImport(path, replace);
      const list = await client.themeList();
      if (alive.current) setThemes(list.themes);
      toast.success(`Imported ${list.themes.find((t) => t.id === id)?.name ?? id}`);
    } catch (e) {
      const found = problemsOf(e);
      const code = e instanceof ServiceError ? e.code : undefined;
      if (code === -32004) {
        toast.error(`Could not read “${file}”`);
      } else if (code === -32602 && found.length > 0) {
        setProblems({ title: `Cannot import “${file}”`, problems: found });
      } else if (code === -32602 && dataKey(e) === "id" && !replace) {
        // An existing user theme (or a built-in one, which the retry then refuses with the same key).
        setReplacing(path);
      } else if (code === -32602) {
        setProblems({
          title: `Cannot import “${file}”`,
          problems: [{ rule: "source", keys: dataKey(e) ? [dataKey(e)!] : [], message: reasonOf(e) }],
        });
      } else {
        toast.error(`Could not import “${file}”: ${reasonOf(e)}`);
      }
    } finally {
      if (alive.current) setBusy(false);
    }
  };

  const startImport = async () => {
    const path = await client.pickFile();
    if (path) await doImport(path, false);
  };

  const doDelete = async (info: ThemeInfo) => {
    setDeleting(null);
    setBusy(true);
    try {
      await client.themeDelete(info.id);
      await reload();
      toast.success(`Deleted ${info.name}`);
    } catch (e) {
      toast.error(`Could not delete ${info.name}: ${reasonOf(e)}`);
    } finally {
      if (alive.current) setBusy(false);
    }
  };

  // ---- roving focus over the grid: arrows by row and column, Home, End ----
  const onGridKey = (e: KeyboardEvent) => {
    if (!themes) return;
    const cols = Math.max(1, (grid.current ? getComputedStyle(grid.current).gridTemplateColumns : "").split(" ").filter(Boolean).length);
    const move: Record<string, number> = { ArrowRight: 1, ArrowLeft: -1, ArrowDown: cols, ArrowUp: -cols };
    let next: number;
    if (e.key in move) next = Math.min(themes.length - 1, Math.max(0, focusAt + move[e.key]!));
    else if (e.key === "Home") next = 0;
    else if (e.key === "End") next = themes.length - 1;
    else return;
    e.preventDefault();
    setFocusAt(next);
    cards.current[next]?.focus();
  };

  // ---- render ----
  const name = computer ?? "This computer";
  const savePill = save === "saving" ? "Saving…" : save === "saved" ? "Saved" : save === "failed" ? "Could not save" : "";
  const dialogs = (
    <>
      {problems ? <ProblemsDialog {...problems} onClose={() => setProblems(null)} /> : null}
      {replacing ? (
        <ConfirmDialog
          title={`Replace “${baseName(replacing).replace(/\.json$/i, "")}”?`}
          confirmLabel="Replace"
          busy={busy}
          onCancel={() => setReplacing(null)}
          onConfirm={() => {
            const path = replacing;
            setReplacing(null);
            void doImport(path, true);
          }}
        >
          <p>A theme with this id is already stored. Replacing it deletes the stored theme.</p>
        </ConfirmDialog>
      ) : null}
      {deleting ? (
        <ConfirmDialog
          title={`Delete “${deleting.name}”?`}
          confirmLabel="Delete"
          busy={busy}
          onCancel={() => setDeleting(null)}
          onConfirm={() => void doDelete(deleting)}
        >
          <p>This removes the theme from the app and the keyboard. If it is in use, Graphite takes its place.</p>
        </ConfirmDialog>
      ) : null}
    </>
  );

  if (availability === "service-down" || availability === "connecting") {
    return (
      <>
        <PageHeader title="Appearance" />
        {availability === "service-down" ? <ServiceDownState /> : <ConnectingState />}
      </>
    );
  }
  if (loadError) {
    return (
      <>
        <PageHeader title="Appearance" />
        <div className="card" role="alert">
          <p className="error-text">Could not load: {loadError}</p>
          <button type="button" className="btn" onClick={() => void load()}>
            Retry
          </button>
        </div>
      </>
    );
  }

  const overrides = active !== null && view === "this_computer" && active.scope === "this_computer";
  const sameAsShared = active !== null && view === "this_computer" && active.scope === "global";

  return (
    <>
    <PageHeader title="Appearance">
      <ScopePill value={view} computer={computer} disabled={save === "saving"} onChange={setView} />
    </PageHeader>
    <div className={styles.page}>
      <p className={styles.lead}>Theme for the keyboard screen. This app wears the same theme.</p>
      <section className={styles.panel} aria-labelledby="appearance-theme">
        <div className={styles.head}>
          <h2 id="appearance-theme">Theme</h2>
          {differs ? (
            <>
              <span className={styles.status}>{name} differs</span>
              <button type="button" className={styles.small} onClick={() => setView("this_computer")}>
                Show
              </button>
            </>
          ) : null}
          {overrides ? (
            <>
              <span className={`${styles.status} ${styles.accentText}`}>Overrides all computers</span>
              <button type="button" className={styles.small} disabled={save === "saving"} onClick={() => void switchToShared()}>
                Use all computers
              </button>
            </>
          ) : null}
          {sameAsShared ? <span className={styles.muted}>Same as all computers</span> : null}
          <span className={styles.spacer} />
          <span className={styles.muted} role="status" aria-live="polite">{savePill}</span>
          <button type="button" className={styles.small} disabled={busy || themes === null} onClick={() => void startImport()}>
            Import theme
          </button>
        </div>

        {themes === null ? (
          <ul className={styles.grid} aria-label="Themes" aria-busy="true">
            {BUILTIN_NAMES.map(([id, label]) => (
              <li key={id} className={styles.cell} data-theme={id}>
                <span className={styles.card}>
                  <span className={styles.loading} />
                  <span className={styles.footer}>
                    <span className={styles.name}>{label}</span>
                  </span>
                </span>
              </li>
            ))}
          </ul>
        ) : differs && !sharedSlot ? (
          <p className={styles.lead}>{name} uses its own settings, so the shared ones are not shown here.</p>
        ) : (
          <ul className={styles.grid} role="group" aria-label="Themes" ref={grid} onKeyDown={onGridKey}>
            {themes.map((t, i) => (
              <ThemeCard
                key={t.id}
                ref={(el) => {
                  cards.current[i] = el;
                }}
                info={t}
                current={ringId === t.id}
                disabled={save === "saving"}
                tabIndex={i === Math.min(focusAt, themes.length - 1) ? 0 : -1}
                onFocus={() => setFocusAt(i)}
                onApply={() => void apply(t)}
                onExport={() => void doExport(t)}
                onDelete={() => setDeleting(t)}
              />
            ))}
          </ul>
        )}
      </section>
      <PanelSlot slot="appearance" view={view} computer={computer} />
      {availability === "no-device" ? (
        <p className={styles.note}>The keyboard is not connected. It gets the theme when it connects.</p>
      ) : null}
      {dialogs}
    </div>
    </>
  );
}
