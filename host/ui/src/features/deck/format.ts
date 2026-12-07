import { commandLine, hotkeyCaps, type Platform } from "./model";
import { S } from "./strings";
import type { Action, ActionType, LogEntry, RunResult } from "./types";

/** Whole milliseconds with a thousands separator from 1,000 ("2,310"). */
export const formatMs = (ms: number) => Math.round(ms).toLocaleString("en-US");

/** "Finished in 12 ms", "Failed: exit code 1", "Refused: computer locked" (list-and-table.md "Log row forms"). */
export function resultWords(result: RunResult, detail: string, ms: number | null): string {
  if (result === "ok") return ms === null ? "Finished" : S.finishedIn(formatMs(ms));
  return result === "failed" ? S.failedWith(detail) : S.refusedWith(detail);
}

/** Local clock time, 24 hours ("10:39"). */
export const clockTime = (t_ms: number) =>
  new Date(t_ms).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", hour12: false });

/** The last-run bar text after the name (tile-grid-editor.md "Last run"). */
export function lastRunText(e: LogEntry): string {
  const time = clockTime(e.t_ms);
  if (e.result === "ok") return S.ranAt(time, e.ms === null ? "0 ms" : `${formatMs(e.ms)} ms`);
  return e.result === "failed" ? S.failedAt(time, e.detail) : S.refusedAt(time, e.detail);
}

export const entryName = (e: LogEntry) => e.label || S.testName;

/** One line naming what an action runs ("Hotkey ⇧⌘M", "Run /usr/bin/open -a Terminal"), for the log rows. */
export function actionLine(a: Action | null, types: ActionType[], platform: Platform): string {
  if (!a) return "No action";
  const p = a.params;
  switch (a.type) {
    case "hotkey":
      return `Hotkey ${hotkeyCaps(Array.isArray(p.keys) ? (p.keys as string[]) : [], platform).joined}`;
    case "command":
      return `Run ${commandLine(p)}`;
    case "open":
      return `Open ${String(p.target ?? "")}`;
    case "media":
      return `Media ${(S.mediaKeys[String(p.key)] ?? String(p.key)).toLowerCase()}`;
    case "text":
      return "Type text";
    case "page":
      return `Go to ${String(p.page ?? "")}`;
    case "multi": {
      const n = Array.isArray(p.steps) ? p.steps.length : 0;
      return `${n} ${n === 1 ? "step" : "steps"}`;
    }
    default:
      return types.find((t) => t.id === a.type)?.name ?? a.type;
  }
}
