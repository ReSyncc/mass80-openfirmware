// The browser demo's history (`npm run dev`): one entry of each of the common kinds, newest first by `id`.
import type { ActivityEntry } from "./types";

const MIN = 60_000;

export function demoActivity(now = Date.now()): ActivityEntry[] {
  return [
    { id: 5, t_ms: now - 2 * MIN, kind: "deck_run", title: "Mute", detail: "ok", data: { button: "mute", ms: 12 } },
    { id: 4, t_ms: now - 30 * MIN, kind: "profile_sync", title: "Profile synced to the keyboard", detail: "deck, sleep, theme", data: { rev: "0f1e2d3c4b5a6978", sections: ["theme", "deck", "power"] } },
    { id: 3, t_ms: now - 44 * MIN, kind: "transfer", title: "Sent lanterns.jpg to the keyboard", detail: "1.2 MB to /pictures", data: { xfer_id: 3, dir: "push", remote: "/pictures/lanterns.jpg", bytes: 1_200_000, state: "done" } },
    { id: 2, t_ms: now - 90 * MIN, kind: "display", title: "Screen woke", detail: "touch", data: { state: "on", from: "off", why: "touch" } },
    { id: 1, t_ms: now - 91 * MIN, kind: "link", title: "Keyboard connected", detail: "USB · m80sim 0.1.0", data: { event: "linked", generation: 1, device_id: "5e1180000001", fw: "m80sim", fw_ver: "0.1.0" } },
  ];
}
