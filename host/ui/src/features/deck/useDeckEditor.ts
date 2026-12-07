import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { parseHash } from "../../hashRoute";
import { describeError, toServiceError } from "../../service/errors";
import { useService } from "../../state/ServiceProvider";
import { useToast } from "../../state/Toasts";
import { useNotification } from "../../state/useNotification";
import { deckProfileName } from "./client";
import {
  applyMoves, blankButton, blankPage, byteLength, clone, draftKey, duplicateButton, findButton, firstFreeCell, gridHolds,
  mapServerKey, movePage, newButtonId, removeButton, removePage, sortButtons, toSetParams, updateButton, validate,
  type DropPlan, type FieldError, type FieldKey, MAX_BUTTONS, MAX_PAGES, LABEL_MAX_BYTES, pageIsFull,
} from "./model";
import { actionKey, loadDraft, loadTested, markTested, saveDraft } from "./storage";
import { S } from "./strings";
import type { Action, ActionType, ButtonCfg, Delivery, DeckNotification, LogEntry, PageCfg, TestResult } from "./types";

export const SAVED_MS = 2000;
export const LOG_LIMIT = 200;

export interface ServerError {
  buttonId: string | null;
  pageId: string;
  field: FieldKey;
  message: string;
}

export type SaveState = "idle" | "saving" | "saved" | "error";
export type Panel = "inspector" | "activity";

const WAITING: Delivery = { state: "waiting", message: null };

/** The editor's state and operations: the draft pages, selection, Save, Test, the log and the `deck` notifications. */
export function useDeckEditor() {
  const { client } = useService();
  const toast = useToast();
  const [status, setStatus] = useState<"loading" | "ready" | "error">("loading");
  const [loadError, setLoadError] = useState<string | null>(null);
  const [baseline, setBaseline] = useState<PageCfg[]>([]);
  const [draft, setDraft] = useState<PageCfg[]>([]);
  const [rev, setRev] = useState(0);
  const [delivery, setDelivery] = useState<Delivery>(WAITING);
  const [types, setTypes] = useState<ActionType[]>([]);
  const [pageId, setPageId] = useState("");
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [opened, setOpened] = useState<Set<string>>(new Set());
  const [save, setSave] = useState<SaveState>("idle");
  const [serverErrors, setServerErrors] = useState<ServerError[]>([]);
  const [panel, setPanel] = useState<Panel>(() => (parseHash(window.location.hash).params.get("panel") === "activity" ? "activity" : "inspector"));
  const [log, setLog] = useState<LogEntry[]>([]);
  const [focusLabel, setFocusLabel] = useState(0);
  const [focusInvalid, setFocusInvalid] = useState(0);
  const [renamePageId, setRenamePageId] = useState<string | null>(null);
  const [tested, setTested] = useState<Record<string, string>>(() => loadTested());
  const [computer, setComputer] = useState<string>(S.computerFallback);
  const [testing, setTesting] = useState(false);
  const [testResult, setTestResult] = useState<{ buttonId: string; result: TestResult } | null>(null);
  const savedTimer = useRef<ReturnType<typeof setTimeout>>(undefined);
  const revRef = useRef(0);
  const dirtyRef = useRef(false);

  const dirty = useMemo(() => draftKey(draft) !== draftKey(baseline), [draft, baseline]);
  dirtyRef.current = dirty;
  const canSave = dirty || opened.size > 0;

  const adopt = useCallback((pages: PageCfg[], r: number, keepDraft: PageCfg[] | null, openedIds: string[]) => {
    setBaseline(pages);
    setDraft(keepDraft ?? clone(pages));
    setOpened(new Set(openedIds));
    setRev(r);
    revRef.current = r;
    setPageId((cur) => ((keepDraft ?? pages).some((p) => p.id === cur) ? cur : (keepDraft ?? pages)[0]?.id ?? ""));
  }, []);

  const load = useCallback(async () => {
    setStatus("loading");
    try {
      const [state, actions, entries] = await Promise.all([
        client.deckGet(),
        client.deckActions().catch(() => ({ types: [] as ActionType[] })),
        client.deckLog(LOG_LIMIT).catch(() => ({ entries: [] as LogEntry[] })),
      ]);
      const stored = loadDraft();
      const useStored = stored !== null && draftKey(stored.pages) !== draftKey(state.pages);
      adopt(state.pages, state.rev, useStored ? stored.pages : null, useStored ? stored.opened : []);
      setDelivery(state.delivery);
      setTypes(actions.types);
      setLog(entries.entries);
      setLoadError(null);
      setStatus("ready");
    } catch (e) {
      setLoadError(describeError(e));
      setStatus("error");
    }
  }, [client, adopt]);

  useEffect(() => {
    void load();
  }, [load]);

  useEffect(() => {
    let live = true;
    void deckProfileName(client).then((n) => live && n && setComputer(n));
    return () => {
      live = false;
    };
  }, [client]);

  // The draft survives leaving the page and quitting.
  useEffect(() => {
    if (status !== "ready") return;
    saveDraft(dirty ? { pages: draft, opened: [...opened] } : null);
  }, [status, dirty, draft, opened]);

  useEffect(() => () => clearTimeout(savedTimer.current), []);

  useNotification<DeckNotification>("deck", (n) => {
    if ("rev" in n) {
      if (n.rev !== revRef.current && !dirtyRef.current) void load();
    } else if ("delivery" in n) {
      setDelivery(n.delivery);
    } else if ("result" in n) {
      setLog((l) => (l.some((x) => x.t_ms === n.result.t_ms && x.button === n.result.button) ? l : [n.result, ...l].slice(0, LOG_LIMIT)));
    } else if ("state" in n) {
      const { button, state } = n.state;
      const patch = (ps: PageCfg[]) => updateButton(ps, button, { state });
      setBaseline(patch);
      setDraft(patch);
    } else if ("log_cleared" in n) {
      setLog([]);
    }
  });

  // ---- derived ----
  const page = draft.find((p) => p.id === pageId) ?? draft[0];
  const pageIndex = page ? draft.indexOf(page) : 0;
  const selected = findButton(draft, selectedId);
  const clientErrors = useMemo(() => validate(draft, types), [draft, types]);
  const invalid = clientErrors.length > 0;

  const errorsFor = (buttonId: string): FieldError[] => [
    ...clientErrors.filter((e) => e.buttonId === buttonId),
    ...serverErrors.filter((e) => e.buttonId === buttonId).map((e) => ({ buttonId, field: e.field, message: e.message })),
  ];

  // ---- editing ----
  const edit = useCallback((fn: (p: PageCfg[]) => PageCfg[]) => {
    setServerErrors([]);
    setSave((s) => (s === "saved" || s === "error" ? "idle" : s));
    setDraft(fn);
  }, []);

  const select = useCallback(
    (id: string | null) => {
      setSelectedId(id);
      if (id) {
        const f = findButton(draft, id);
        if (f) {
          setPageId(f.page.id);
          if (f.button.imported) setOpened((o) => (o.has(id) ? o : new Set(o).add(id)));
        }
        setPanel("inspector");
      }
    },
    [draft],
  );

  const addButton = useCallback(
    (x?: number, y?: number) => {
      if (!page) return;
      const cell = x !== undefined && y !== undefined ? { x, y } : firstFreeCell(page, pageIndex);
      if (!cell || page.buttons.length >= MAX_BUTTONS) return;
      const id = newButtonId(draft);
      edit((ps) => ps.map((p) => (p.id === page.id ? { ...p, buttons: sortButtons([...p.buttons, blankButton(id, cell.x, cell.y)]) } : p)));
      setSelectedId(id);
      setPanel("inspector");
      setFocusLabel((n) => n + 1);
    },
    [page, pageIndex, draft, edit],
  );

  const patchButton = useCallback((id: string, patch: Partial<ButtonCfg>) => edit((ps) => updateButton(ps, id, patch)), [edit]);

  const setAction = useCallback(
    (id: string, action: Action | null) =>
      edit((ps) => {
        const f = findButton(ps, id);
        const changed = f && actionKey(f.button.action) !== actionKey(action);
        // Changing the action clears the imported mark (the service does the same on Save).
        return updateButton(ps, id, changed && f.button.imported ? { action, imported: false } : { action });
      }),
    [edit],
  );

  const setLabel = useCallback(
    (id: string, label: string) => patchButton(id, { label }),
    [patchButton],
  );

  const moveButtons = useCallback(
    (moves: DropPlan["moves"]) => {
      if (!page) return;
      edit((ps) => ps.map((p) => (p.id === page.id ? applyMoves(p, moves) : p)));
    },
    [page, edit],
  );

  const duplicate = useCallback(() => {
    if (!selected) return;
    const r = duplicateButton(draft, selected.pageIndex, selected.button.id);
    if (!r) return;
    edit(() => r.pages);
    setSelectedId(r.id);
    setFocusLabel((n) => n + 1);
  }, [selected, draft, edit]);

  const remove = useCallback(
    (id: string) => {
      edit((ps) => removeButton(ps, id));
      setSelectedId((cur) => (cur === id ? null : cur));
      setOpened((o) => {
        if (!o.has(id)) return o;
        const n = new Set(o);
        n.delete(id);
        return n;
      });
    },
    [edit],
  );

  const addPage = useCallback(() => {
    if (draft.length >= MAX_PAGES) return;
    const p = blankPage(draft);
    edit((ps) => [...ps, p]);
    setPageId(p.id);
    setSelectedId(null);
    setRenamePageId(p.id);
    return p.id;
  }, [draft, edit]);

  const renamePage = useCallback((id: string, name: string) => edit((ps) => ps.map((p) => (p.id === id ? { ...p, name } : p))), [edit]);

  const shiftPage = useCallback((id: string, by: -1 | 1) => edit((ps) => movePage(ps, ps.findIndex((p) => p.id === id), by)), [edit]);

  const deletePage = useCallback(
    (id: string) => {
      if (draft.length <= 1) return;
      const i = draft.findIndex((p) => p.id === id);
      const nextId = draft[i === 0 ? 1 : i - 1]!.id;
      edit((ps) => removePage(ps, i));
      setPageId(nextId);
      setSelectedId(null);
    },
    [draft, edit],
  );

  const setGrid = useCallback(
    (cols: number, rows: number) => {
      if (!page || !gridHolds(page, cols, rows)) return;
      edit((ps) => ps.map((p) => (p.id === page.id ? { ...p, cols, rows } : p)));
    },
    [page, edit],
  );

  // ---- Save ----
  const doSave = useCallback(async () => {
    if (clientErrors.length > 0) {
      const first = clientErrors[0]!;
      select(first.buttonId);
      setFocusInvalid((n) => n + 1);
      return;
    }
    const sent = toSetParams(draft, opened);
    setSave("saving");
    setServerErrors([]);
    try {
      const res = await client.deckSet(sent);
      adopt(res.pages, res.rev, null, []);
      saveDraft(null);
      setSave("saved");
      clearTimeout(savedTimer.current);
      savedTimer.current = setTimeout(() => setSave((s) => (s === "saved" ? "idle" : s)), SAVED_MS);
    } catch (e) {
      const err = toServiceError(e);
      const data = err.data as { key?: unknown; reason?: unknown } | undefined;
      const mapped = err.code === -32602 && typeof data?.key === "string" ? mapServerKey(data.key, typeof data.reason === "string" ? data.reason : undefined, err.message, sent) : null;
      setSave("error");
      if (mapped) {
        setServerErrors([{ ...mapped }]);
        setPageId(mapped.pageId);
        if (mapped.buttonId) {
          setSelectedId(mapped.buttonId);
          setPanel("inspector");
        }
      } else {
        toast.error(S.couldNotSaveToast(describeError(e)));
      }
    }
  }, [clientErrors, client, draft, opened, adopt, select, toast]);

  // ---- Test ----
  const runTest = useCallback(
    async (id: string) => {
      const f = findButton(draft, id);
      if (!f?.button.action) return;
      const action = f.button.action;
      const stored = findButton(baseline, id);
      // `button` must be a stored button whose action equals the action being run.
      const button = stored && actionKey(stored.button.action) === actionKey(action) ? id : undefined;
      setTesting(true);
      try {
        const result = await client.deckTest(action, button);
        markTested(id, action);
        setTested(loadTested());
        setTestResult({ buttonId: id, result });
        if (button) {
          const clear = (ps: PageCfg[]) => updateButton(ps, id, { imported: false });
          setBaseline(clear);
          setDraft(clear);
          setOpened((o) => {
            const n = new Set(o);
            n.delete(id);
            return n;
          });
        }
      } catch (e) {
        toast.error(describeError(e));
      } finally {
        setTesting(false);
      }
    },
    [draft, baseline, client, toast],
  );

  const clearLog = useCallback(async () => {
    try {
      await client.deckLogClear();
    } catch (e) {
      toast.error(S.clearLogFailed(toServiceError(e).message));
    }
    // The list empties either way: the service clears its memory even when the file could not be removed.
    setLog([]);
  }, [client, toast]);

  const isTested = (b: ButtonCfg) => tested[b.id] === actionKey(b.action);

  return {
    status, loadError, load, draft, baseline, rev, delivery, types, page, pageIndex, selected, selectedId,
    dirty, canSave, invalid, save, panel, setPanel, log, focusLabel, focusInvalid, renamePageId, setRenamePageId, computer,
    testing, testResult, errorsFor, isTested, opened,
    select, addButton, patchButton, setAction, setLabel, moveButtons, duplicate, remove, addPage, renamePage, shiftPage,
    deletePage, setGrid, setPageId: (id: string) => { setPageId(id); }, doSave, runTest, clearLog,
    pageFull: page ? pageIsFull(page, pageIndex) : true,
    labelTooLong: (l: string) => byteLength(l) > LABEL_MAX_BYTES,
  };
}

export type DeckEditor = ReturnType<typeof useDeckEditor>;
