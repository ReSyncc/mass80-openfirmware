import { useEffect, useSyncExternalStore } from "react";
import { useService } from "../../state/ServiceProvider";
import type { RebootMode } from "./types";

// The keyboard is restarting (device.md "Restarting"): from the moment `devices.reboot` returns until the link comes
// back (`link.generation` increases). After a restart into safe mode or flash mode the link does not come back: that
// restart ends once the link is seen down, and the app shows the no-keyboard state. One state for the whole app: the
// Device page's panels and the sidebar's keyboard card read it.

interface Pending {
  mode: RebootMode;
  /** `link.generation` when the restart began. */
  generation: number;
}

let pending: Pending | null = null;
const listeners = new Set<() => void>();
const set = (p: Pending | null) => {
  pending = p;
  for (const l of [...listeners]) l();
};
const subscribe = (l: () => void) => {
  listeners.add(l);
  return () => void listeners.delete(l);
};

/** Forgets any restart in progress (tests, and a stopped service). */
export function resetKeyboardRestart() {
  if (pending) set(null);
}

/** Whether the keyboard is restarting, and the way to say it began; call `useRestartWatch` somewhere mounted to end it. */
export function useKeyboardRestart() {
  const p = useSyncExternalStore(subscribe, () => pending);
  const { link } = useService();
  return {
    restarting: p !== null,
    begin: (mode: RebootMode) => set({ mode, generation: link?.generation ?? 0 }),
    cancel: () => set(null),
  };
}

/** Ends the restart when the link is back (normal) or seen down (safe mode, flash mode). */
export function useRestartWatch() {
  const { link, availability, connection } = useService();
  const generation = link?.generation ?? 0;
  const linked = availability === "linked";
  useEffect(() => {
    if (!pending) return;
    if (connection === "down") return set(null);
    if (pending.mode === "normal") {
      if (generation > pending.generation) set(null);
    } else if (!linked) {
      // seen down: the restart has happened and the link stays down
      set(null);
    }
  }, [generation, linked, connection, availability]);
}
