import type { ButtonCfg, DeckState, LogEntry } from "./types";

// Sample data for the browser demo (`npm run dev`): the story of docs/contracts/deck/fixtures, shortened.
const b = (id: string, x: number, y: number, over: Partial<ButtonCfg>): ButtonCfg => ({
  id, x, y, w: 1, h: 1, label: "", hue: 0, bg: null, fg: null, kind: "push", target: null, action: null,
  icon_src: null, icon_fill: false, icon: null, imported: false, state: null, ...over,
});

export const DEMO_DECK: DeckState = {
  rev: 7,
  delivery: { state: "delivered", message: null },
  pages: [
    {
      id: "main", name: "Main", cols: 4, rows: 4,
      buttons: [
        b("mute", 0, 0, { label: "Mute", hue: 1, icon_src: "lib:lucide/mic-off", action: { type: "hotkey", params: { keys: ["shift", "meta", "m"] } } }),
        b("term", 1, 0, { label: "Terminal", hue: 6, icon_src: "lib:lucide/square-terminal", action: { type: "command", params: { program: "/usr/bin/open", args: ["-a", "Terminal"] } } }),
        b("lights", 2, 0, { label: "Lights", hue: 3, kind: "toggle", state: { on: true }, icon_src: "lib:lucide/lightbulb", action: { type: "command", params: { program: "/usr/local/bin/hue", args: ["toggle", "desk"] } } }),
        b("deploy", 0, 1, { label: "Deploy", hue: 2, w: 2, icon_src: "lib:lucide/rocket", imported: true, action: { type: "command", params: { program: "/Users/studio/bin/deploy.sh", args: ["--prod"], cwd: "/Users/studio/site" } } }),
        b("more", 3, 3, { label: "More", kind: "folder", target: "media", icon_src: "lib:lucide/folder" }),
      ],
    },
    { id: "media", name: "Media", cols: 4, rows: 4, buttons: [b("play", 1, 0, { label: "Play", hue: 5, icon_src: "lib:lucide/play", action: { type: "media", params: { key: "play_pause" } } })] },
  ],
};

export const DEMO_DECK_LOG: LogEntry[] = [
  { t_ms: Date.now() - 60_000, button: "deploy", label: "Deploy", page: "main", action: DEMO_DECK.pages[0]!.buttons[3]!.action, source: "press", ok: false, result: "failed", detail: "exit code 1", ms: 2310 },
  { t_ms: Date.now() - 600_000, button: "lights", label: "Lights", page: "main", action: DEMO_DECK.pages[0]!.buttons[2]!.action, source: "press", ok: true, result: "ok", detail: "", ms: 41 },
];
