/* Private to the ui component. */
#pragma once
#include <stdint.h>
#include "lvgl.h"

/** ui_init(), LVGL lock held, before any widget exists: build the shared styles from the current token table and
 *  install the ui theme on disp (ui_theme.c). */
void ui_theme_lvgl_init(lv_display_t *disp);

/** Make the role fonts draw the word roles in this typeface (ui_typeface_t; unknown -> geist). Called by the theme
 *  seam (ui_theme.c) with the switch in effect, before every object re-reads its styles; a no-op if unchanged
 *  (ui_fonts.c). */
void ui_type_set_typeface(uint8_t typeface);
/** The typeface the role fonts draw now. */
uint8_t ui_type_typeface(void);

/* ---- the pager (ui.c) and the navigation over it (ui_nav.c); LVGL task / lock held ---- */
#include "ui_screen.h"
/** The pager's current page index (0 before ui_init). */
int ui_pager_active(void);
/** Pager page i, or NULL. */
const ui_screen_t *ui_pager_screen(int i);
/** The pager object (lv_tileview). */
lv_obj_t *ui_pager_obj(void);
/** A pager page is what the screen shows: rendering not paused, the UI not covered, no full-screen overlay on
 *  lv_layer_top() / lv_layer_sys() (a Settings sub-page or confirmation, the ambient clock, the start-up screen). */
bool ui_pager_page_shown(void);
/** Show page idx at once (a cut: one full repaint, no animation) and publish it. */
void ui_pager_cut(int idx);

/** Build the page indicator and the navigation strip on root, above the pager (n pages). */
void ui_nav_create(lv_obj_t *root, lv_obj_t *pager, int n);
/** The pager's page changed (the current mark and the strip's pill move with it). */
void ui_nav_page_changed(void);
/** The chrome was hidden or shown (ui_chrome_set_hidden): the indicator follows, hiding closes the strip. */
void ui_nav_chrome_changed(bool hidden);
/** Every UI_REFRESH_MS, after the screens' refresh: the strip's closing rules, the indicator's visibility. */
void ui_nav_refresh(void);
/** ui_pager_cut is scrolling the pager itself (not a finger): the drag rule leaves it alone. */
void ui_nav_cutting(bool cutting);
