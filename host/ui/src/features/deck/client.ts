import type { ServiceClient } from "../../service/client";
import type { Transport } from "../../service/transport";
import type {
  Action,
  ActionType,
  DeckSetResult,
  DeckState,
  IconPreview,
  IconSearchResult,
  LogEntry,
  PageSet,
  TestResult,
} from "./types";

/** Methods this feature adds to `ServiceClient`. Naming: wire namespace + verb (`deck.get`). */
export interface DeckClient {
  deckGet(): Promise<DeckState>;
  /** Replaces the whole configuration. -32602 with `data.key` (and `data.reason`) names the first problem. */
  deckSet(pages: PageSet[]): Promise<DeckSetResult>;
  deckActions(): Promise<{ types: ActionType[] }>;
  deckIconsSearch(q: string, limit?: number): Promise<IconSearchResult>;
  deckIconsPreview(src: string, size: number): Promise<IconPreview>;
  /** Runs `action` once, now. `button` (a stored button whose action equals `action`) clears its imported mark. */
  deckTest(action: Action, button?: string): Promise<TestResult>;
  deckLog(limit?: number): Promise<{ entries: LogEntry[] }>;
  deckLogClear(): Promise<Record<string, never>>;
}

declare module "../../service/client" {
  interface ServiceClient extends DeckClient {}
}

/** Real implementation, through the generic `rpc` passthrough (no src-tauri change needed). */
export const deckClient = (t: Transport): DeckClient => ({
  deckGet: () => t.rpc<DeckState>("deck.get"),
  deckSet: (pages) => t.rpc<DeckSetResult>("deck.set", { pages }),
  deckActions: () => t.rpc<{ types: ActionType[] }>("deck.actions"),
  deckIconsSearch: (q, limit) => t.rpc<IconSearchResult>("deck.icons.search", limit === undefined ? { q } : { q, limit }),
  deckIconsPreview: (src, size) => t.rpc<IconPreview>("deck.icons.preview", { src, size }),
  deckTest: (action, button) => t.rpc<TestResult>("deck.test", button === undefined ? { action } : { action, button }),
  deckLog: (limit) => t.rpc<{ entries: LogEntry[] }>("deck.log", limit === undefined ? undefined : { limit }),
  deckLogClear: () => t.rpc<Record<string, never>>("deck.log_clear"),
});

/** This computer's name (`profile.get` → `name`), or null when it cannot be read. */
export async function deckProfileName(client: Pick<ServiceClient, "profileGet">): Promise<string | null> {
  try {
    const p = await client.profileGet();
    return p.name || null;
  } catch {
    return null;
  }
}
