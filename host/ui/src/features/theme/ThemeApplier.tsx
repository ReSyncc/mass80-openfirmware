import { useEffect, useRef } from "react";
import { useService } from "../../state/ServiceProvider";
import { useNotification } from "../../state/useNotification";
import { applyTheme, clearTheme } from "./apply";
import type { ThemeNotification } from "./types";

/**
 * The runtime theme applier, mounted once for the app's lifetime through the shell's root hook. Until a
 * theme has been received it does nothing (the app wears `tokens.css`' graphite); each time the service
 * becomes reachable it reads `theme.get` and applies `active.theme`; a `theme` notification with `active`
 * applies at once. A theme stays applied until a newer one arrives, also while the service is down.
 */
export function ThemeApplier() {
  const { client, connection } = useService();
  /** Bumped by every applied theme, so a slow `theme.get` never overwrites a newer notification. */
  const generation = useRef(0);

  useEffect(() => {
    if (connection !== "up") return;
    let cancelled = false;
    const started = generation.current;
    client
      .themeGet()
      .then((r) => {
        if (cancelled || generation.current !== started || !r?.active?.theme) return;
        generation.current++;
        applyTheme(r.active.theme);
      })
      .catch(() => {
        /* keep what is applied; the next reconnect or notification corrects it */
      });
    return () => {
      cancelled = true;
    };
  }, [client, connection]);

  useNotification<ThemeNotification | null>("theme", (p) => {
    if (p && typeof p === "object" && "active" in p && p.active?.theme) {
      generation.current++;
      applyTheme(p.active.theme);
    }
  });

  // The root lives as long as the app; unmounting (tests) hands the document back to the default.
  useEffect(() => () => clearTheme(), []);

  return null;
}
