// The window's top drag band (design/components/desktop/app-shell.md "macOS drag band"): the sidebar's top 48 px and
// the content's top 24 px are empty and drag the window; the sidebar's keyboard card starts at y 48. On macOS the
// traffic lights sit over the sidebar band (the overlay title bar, tauri.conf.json); on Windows the system's own
// controls sit above the window and the same empty band stays, so both platforms share one layout.
//
// On inside the Tauri window, off in a plain browser and in tests. In the browser demo `?band=on` forces it on (to
// look at the layout) and `?band=off` forces it off.

export function windowBandOn(): boolean {
  if (typeof window === "undefined") return false;
  const forced = new URLSearchParams(window.location.search).get("band");
  if (forced === "on") return true;
  if (forced === "off") return false;
  return "__TAURI_INTERNALS__" in window;
}
