/*
 * Type roles, LVGL half (ui_fonts.h): the twelve compiled-in assets, one role font per role and the role styles.
 *
 * A role font is an lv_font_t in RAM holding a copy of its current asset (the asset's descriptor, glyph data and
 * metrics stay in flash; only the ~40-byte header is copied). Labels keep a pointer to the role font, so swapping
 * the copy -- ui_type_set_typeface(), called by the theme seam's restyle under the LVGL lock, right before every
 * object re-reads its styles -- changes the face of every word label at once, inside the seam's one full repaint.
 * LVGL resolves a glyph's bitmap through the font it was found in (lv_font_glyph_dsc_t.resolved_font -> dsc), so a
 * copy draws exactly like its asset.
 */
#include <string.h>
#include "ui_fonts.h"
#include "ui_internal.h"
#include "m80_reg.h"

static const lv_font_t *const ASSETS[UI_FONT_COUNT] = {
    [UI_FONT_GEIST_TEXT_S] = &m80_font_geist_text_s,
    [UI_FONT_GEIST_TEXT_M] = &m80_font_geist_text_m,
    [UI_FONT_GEISTMONO_MONO_S] = &m80_font_geistmono_mono_s,
    [UI_FONT_GEISTMONO_MONO_M] = &m80_font_geistmono_mono_m,
    [UI_FONT_GEISTMONO_NUM_M] = &m80_font_geistmono_num_m,
    [UI_FONT_GEISTMONO_NUM_L] = &m80_font_geistmono_num_l,
    [UI_FONT_GEIST_CLOCK_L] = &m80_font_geist_clock_l,
    [UI_FONT_GEIST_CLOCK_S] = &m80_font_geist_clock_s,
    [UI_FONT_ALEXANDRIA_TEXT_S] = &m80_font_alexandria_text_s,
    [UI_FONT_ALEXANDRIA_TEXT_M] = &m80_font_alexandria_text_m,
    [UI_FONT_ALEXANDRIA_CLOCK_L] = &m80_font_alexandria_clock_l,
    [UI_FONT_ALEXANDRIA_CLOCK_S] = &m80_font_alexandria_clock_s,
};

static lv_font_t s_role[UI_TYPE_COUNT];
static uint8_t s_typeface = UI_TYPEFACE_COUNT; /* none yet */
static lv_style_t s_style[UI_TYPE_COUNT];
static bool s_style_made[UI_TYPE_COUNT];

static ui_type_t valid(ui_type_t role) { return (unsigned)role < UI_TYPE_COUNT ? role : UI_TYPE_TEXT_M; }

void ui_type_set_typeface(uint8_t typeface)
{
    if (typeface >= UI_TYPEFACE_COUNT) typeface = UI_TYPEFACE_GEIST;
    if (typeface == s_typeface) return;
    for (int r = 0; r < UI_TYPE_COUNT; r++) s_role[r] = *ASSETS[ui_type_asset((ui_type_t)r, typeface)];
    s_typeface = typeface;
}

uint8_t ui_type_typeface(void) { return s_typeface < UI_TYPEFACE_COUNT ? s_typeface : UI_TYPEFACE_GEIST; }

M80_REG_CTOR(ui_fonts_ctor) { ui_type_set_typeface(UI_TYPEFACE_GEIST); } /* role fonts usable from the start */

const lv_font_t *ui_font(ui_type_t role)
{
    if (s_typeface >= UI_TYPEFACE_COUNT) ui_type_set_typeface(UI_TYPEFACE_GEIST);
    return &s_role[valid(role)];
}

const lv_font_t *ui_font_fixed(ui_type_t role) { return ASSETS[ui_type_fixed_asset(valid(role))]; }

const lv_font_t *ui_font_asset(ui_font_asset_t asset) { return (unsigned)asset < UI_FONT_COUNT ? ASSETS[asset] : NULL; }

lv_style_t *ui_style_type(ui_type_t role)
{
    role = valid(role);
    if (!s_style_made[role]) {
        lv_style_init(&s_style[role]);
        lv_style_set_text_font(&s_style[role], ui_font(role));
        lv_style_set_text_letter_space(&s_style[role], ui_type_info(role)->tracking);
        s_style_made[role] = true;
    }
    return &s_style[role];
}

int ui_font_asset_of(const lv_font_t *font)
{
    if (!font) return -1;
    for (int i = 0; i < UI_FONT_COUNT; i++)
        if (font == ASSETS[i] || font->dsc == ASSETS[i]->dsc) return i;
    return -1;
}

int ui_font_role_of(const lv_font_t *font)
{
    for (int r = 0; r < UI_TYPE_COUNT; r++)
        if (font == &s_role[r]) return r;
    return -1;
}
