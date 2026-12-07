// Test support: loads the contract's fixtures (docs/contracts/deck/fixtures/*.json, relative to the repo root).
import { readFileSync } from "node:fs";
import { join } from "node:path";
import type { MockOptions } from "../../service/mockClient";
import type { ActionType, DeckState, IconInfo, LogEntry } from "./types";

const DIR = join(process.cwd(), "..", "..", "docs", "contracts", "deck", "fixtures");

export const fixture = <T = any>(name: string): T => JSON.parse(readFileSync(join(DIR, `${name}.json`), "utf8")) as T; // eslint-disable-line @typescript-eslint/no-explicit-any

export const getResult = () => fixture<{ result: DeckState }>("ipc_deck_get").result;
export const importedResult = () => fixture<{ result: DeckState }>("ipc_deck_get_imported").result;
export const actionTypes = () => fixture<{ result: { types: ActionType[] } }>("ipc_deck_actions").result.types;
export const pluginTypes = () => fixture<{ result: { types: ActionType[] } }>("ipc_deck_actions_plugin").result.types;
export const logEntries = () => fixture<{ result: { entries: LogEntry[] } }>("ipc_deck_log").result.entries;
export const library = (): IconInfo[] =>
  fixture<{ icons: { id: string; name: string; pack: string }[] }>("library_test").icons.map(({ id, name, pack }) => ({ id, name, pack }));

/** Mock options answering with the fixtures. */
export const fixtureOptions = (over: MockOptions = {}): MockOptions => ({
  deckState: getResult(),
  deckActionTypes: actionTypes(),
  deckLibrary: library(),
  deckLog: logEntries(),
  ...over,
});
