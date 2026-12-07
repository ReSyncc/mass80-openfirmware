/*
 * Type roles, LVGL side (docs/EXTENDING.md "Type roles"; the roles and their metrics: ui_type.h). Name a role, never a
 * font object:
 *
 *   ui_label(page, ui_font(UI_TYPE_TEXT_M), UI_TK_TEXT, "System");      // face, size, line box and tracking
 *   lv_obj_add_style(obj, ui_style_type(UI_TYPE_MONO_S), 0);            // the same as a shared style
 *
 * ui_font(role) is the role in the theme's typeface. The pointer is stable for the life of the firmware: when a theme
 * with another typeface is applied, the seam changes what it draws (the word roles switch between Geist and
 * Alexandria) inside its one full repaint, so a screen follows the typeface with no code of its own. Mono and
 * numeral roles never change. Tracking is not part of a font: ui_label() and ui_style_type() apply it; a font set
 * by hand (lv_obj_set_style_text_font) gets none.
 *
 * ui_font_fixed(role) is the role as a fixed surface draws it -- Geist / Geist Mono whatever the theme -- for safe
 * mode and the ambient clock. It is a plain constant: no state, usable before ui_init() and without it.
 *
 * LVGL task / LVGL lock held, like every LVGL call (ui_font_fixed and ui_font_asset: any task).
 */
#pragma once
#include "lvgl.h"
#include "ui_type.h"

#ifdef __cplusplus
extern "C" {
#endif

/** The role's font in the current typeface (stable pointer, follows the typeface switch). */
const lv_font_t *ui_font(ui_type_t role);
/** The role's font on a fixed surface: always Geist / Geist Mono (never the typeface switch). */
const lv_font_t *ui_font_fixed(ui_type_t role);
/** The role as a shared style: text_font = ui_font(role), letter spacing = the role's tracking. */
lv_style_t *ui_style_type(ui_type_t role);

/** A compiled-in asset by id (NULL if out of range). */
const lv_font_t *ui_font_asset(ui_font_asset_t asset);
/** The asset `font` draws with now (a role font: its current face), or -1 if it is not one of the twelve. */
int ui_font_asset_of(const lv_font_t *font);
/** The role whose ui_font() is `font`, or -1. */
int ui_font_role_of(const lv_font_t *font);

/* The generated assets (fonts/m80_font_*.c). Use the role functions above instead of naming these. */
LV_FONT_DECLARE(m80_font_geist_text_s)
LV_FONT_DECLARE(m80_font_geist_text_m)
LV_FONT_DECLARE(m80_font_geistmono_mono_s)
LV_FONT_DECLARE(m80_font_geistmono_mono_m)
LV_FONT_DECLARE(m80_font_geistmono_num_m)
LV_FONT_DECLARE(m80_font_geistmono_num_l)
LV_FONT_DECLARE(m80_font_geist_clock_l)
LV_FONT_DECLARE(m80_font_geist_clock_s)
LV_FONT_DECLARE(m80_font_alexandria_text_s)
LV_FONT_DECLARE(m80_font_alexandria_text_m)
LV_FONT_DECLARE(m80_font_alexandria_clock_l)
LV_FONT_DECLARE(m80_font_alexandria_clock_s)

#ifdef __cplusplus
}
#endif
