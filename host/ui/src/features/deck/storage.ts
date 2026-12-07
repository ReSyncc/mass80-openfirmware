// The app-local state the service does not keep: the unsaved draft and the "Not tested" marks
// (design/screens/desktop/quick-actions.md "Drafts"; design/patterns/trust.md). Local storage can be missing or
// throw (private windows, blocked site data), so every access is guarded and the page works without it.

import type { Action, PageCfg } from "./types";

const DRAFT_KEY = "m80.deck.draft";
const TESTED_KEY = "m80.deck.tested";

export interface StoredDraft {
  pages: PageCfg[];
  opened: string[];
}

function read<T>(key: string): T | null {
  try {
    const raw = window.localStorage.getItem(key);
    return raw ? (JSON.parse(raw) as T) : null;
  } catch {
    return null;
  }
}

function write(key: string, value: unknown | null): void {
  try {
    if (value === null) window.localStorage.removeItem(key);
    else window.localStorage.setItem(key, JSON.stringify(value));
  } catch {
    /* storage unavailable: the page works without it */
  }
}

export const loadDraft = (): StoredDraft | null => {
  const d = read<StoredDraft>(DRAFT_KEY);
  return d && Array.isArray(d.pages) && Array.isArray(d.opened) ? d : null;
};
export const saveDraft = (d: StoredDraft | null) => write(DRAFT_KEY, d);

/** The action (as JSON) each button was last tested with, by button id. */
export const loadTested = (): Record<string, string> => read<Record<string, string>>(TESTED_KEY) ?? {};

export const actionKey = (a: Action | null) => JSON.stringify(a);

export function markTested(buttonId: string, action: Action | null): void {
  write(TESTED_KEY, { ...loadTested(), [buttonId]: actionKey(action) });
}
