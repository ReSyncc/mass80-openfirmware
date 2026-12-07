/*
 * LVGL 9 user interface: a horizontal pager of screens with the page indicator and the navigation strip over it
 * (ui_nav.c; design/patterns/navigation.md). Screens are modules that self-register with
 * UI_SCREEN (ui_screen.h) -- here home (screen_home.c) and system stats (screen_stats.c), and any feature
 * component's -- and are laid out by their order key. They read appstate on a periodic refresh and publish what
 * they display back into appstate for the dbg.* link keys (registered by ui.c and the screens, m80_reg.h).
 */
#pragma once
#include "lvgl.h"
#include "ui_theme.h"

#ifdef __cplusplus
extern "C" {
#endif

/** Build the UI on disp from every registered screen, styled from the current theme. Call with the LVGL lock held
 *  (lvgl_port_lock). */
void ui_init(lv_display_t *disp);

/*
 * Theme seam (ui_theme.h; docs/EXTENDING.md "Theme seam"; docs/contracts/theme). The UI's colours and theme
 * switches are one runtime token table, Graphite (the compiled-in default) at boot:
 *   ui_theme_apply(&t) / ui_theme_apply_builtin(id)   any task: swap the table, restyle everything, one full repaint
 *                                                     (an identical table: nothing)
 *   ui_theme_current(), ui_tk_rgb888(tk), ui_switch(sw), ui_radius(r)   read the table (LVGL lock held)
 *   ui_color(tk), ui_style_bg/_text/_border(tk)       colours and shared styles for widgets (ui_screen.h)
 *   UI_ON_THEME(id, order, fn)                        restyle what was styled by hand
 * Safe mode and the ambient clock never use it (UI_FIXED_*).
 */

/*
 * Display layer (a seam for features, docs/EXTENDING.md "Display layer"). LVGL task / LVGL lock held.
 *
 * Offset: everything the pager and the navigation draw -- every screen and whatever a plugin draws in one -- is moved by
 * (dx, dy) pixels (pixel shift). Overlays on lv_layer_top()/lv_layer_sys() are not moved. The screen background
 * stays put, so the uncovered edge shows the background colour.
 * Pause: nothing is drawn or flushed to the panel until resumed (input keeps working); resuming redraws everything.
 * Chrome: navigation/status objects that may be hidden while nobody touches the screen (protect hides it 10 s after
 * the last touch and shows it on a touch; a toast and the level bar hide it). The page indicator follows it and the
 * navigation strip closes when it hides (ui_nav.c); screens may register status rows of their own with
 * ui_chrome_add. Hidden chrome is not drawn and not clickable.
 */
void ui_display_set_offset(int32_t dx, int32_t dy);
void ui_display_get_offset(int32_t *dx, int32_t *dy);
void ui_display_pause(bool paused);
bool ui_display_paused(void);
/* Covered: an opaque full-screen overlay (the ambient clock) hides the UI; the pager and the navigation are hidden too, so
 * a change under the overlay (the Home clock's minute) is not redrawn behind it. Uncovering redraws them once. */
void ui_display_set_covered(bool covered);
bool ui_display_covered(void);
/* Home is what the screen shows: the pager's active, settled page is Home (not mid-swipe or mid-animation), rendering
 * is not paused and nothing covers it -- neither the covered flag (the ambient clock; the UI under the start-up
 * screen until the cut) nor a full-screen object on lv_layer_top() / lv_layer_sys() (a Settings sub-page, a refresh
 * pass, the start-up screen). Read-only (safe mode's home hold, components/safemode/safemode_home.c). */
bool ui_home_shown(void);
#define UI_MAX_CHROME 8
void ui_chrome_add(lv_obj_t *obj);
void ui_chrome_set_hidden(bool hidden);
bool ui_chrome_hidden(void);

#ifdef __cplusplus
}
#endif
