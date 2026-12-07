/*
 * Type roles, portable half (ui_type.h): the role table and the role -> font asset mapping. No LVGL; host-tested in
 * test_host/test_ui_type.c. The LVGL half (the font objects, ui_font(), the role styles) is ui_fonts.c.
 */
#include "ui_type.h"

static const ui_type_info_t ROLES[UI_TYPE_COUNT] = {
    [UI_TYPE_TEXT_S] = {"text-s", UI_TYPE_SIZE_TEXT_S, UI_TYPE_LINE_TEXT_S, UI_TYPE_TRACKING_TEXT_S, true},
    [UI_TYPE_TEXT_M] = {"text-m", UI_TYPE_SIZE_TEXT_M, UI_TYPE_LINE_TEXT_M, UI_TYPE_TRACKING_TEXT_M, true},
    [UI_TYPE_MONO_S] = {"mono-s", UI_TYPE_SIZE_MONO_S, UI_TYPE_LINE_MONO_S, UI_TYPE_TRACKING_MONO_S, false},
    [UI_TYPE_MONO_M] = {"mono-m", UI_TYPE_SIZE_MONO_M, UI_TYPE_LINE_MONO_M, UI_TYPE_TRACKING_MONO_M, false},
    [UI_TYPE_NUM_M] = {"num-m", UI_TYPE_SIZE_NUM_M, UI_TYPE_LINE_NUM_M, UI_TYPE_TRACKING_NUM_M, false},
    [UI_TYPE_NUM_L] = {"num-l", UI_TYPE_SIZE_NUM_L, UI_TYPE_LINE_NUM_L, UI_TYPE_TRACKING_NUM_L, false},
    [UI_TYPE_CLOCK_L] = {"clock-l", UI_TYPE_SIZE_CLOCK_L, UI_TYPE_LINE_CLOCK_L, UI_TYPE_TRACKING_CLOCK_L, true},
    [UI_TYPE_CLOCK_S] = {"clock-s", UI_TYPE_SIZE_CLOCK_S, UI_TYPE_LINE_CLOCK_S, UI_TYPE_TRACKING_CLOCK_S, true},
};

/* [typeface][role]: Alexandria substitutes Geist only (core.json "typeface": {"alexandria": {"Geist": "Alexandria"}}) */
static const uint8_t ASSET[UI_TYPEFACE_COUNT][UI_TYPE_COUNT] = {
    [UI_TYPEFACE_GEIST] = {UI_FONT_GEIST_TEXT_S, UI_FONT_GEIST_TEXT_M, UI_FONT_GEISTMONO_MONO_S,
                           UI_FONT_GEISTMONO_MONO_M, UI_FONT_GEISTMONO_NUM_M, UI_FONT_GEISTMONO_NUM_L,
                           UI_FONT_GEIST_CLOCK_L, UI_FONT_GEIST_CLOCK_S},
    [UI_TYPEFACE_ALEXANDRIA] = {UI_FONT_ALEXANDRIA_TEXT_S, UI_FONT_ALEXANDRIA_TEXT_M, UI_FONT_GEISTMONO_MONO_S,
                                UI_FONT_GEISTMONO_MONO_M, UI_FONT_GEISTMONO_NUM_M, UI_FONT_GEISTMONO_NUM_L,
                                UI_FONT_ALEXANDRIA_CLOCK_L, UI_FONT_ALEXANDRIA_CLOCK_S},
};

static const char *const NAMES[UI_FONT_COUNT] = {
    [UI_FONT_GEIST_TEXT_S] = "geist text-s",
    [UI_FONT_GEIST_TEXT_M] = "geist text-m",
    [UI_FONT_GEISTMONO_MONO_S] = "geistmono mono-s",
    [UI_FONT_GEISTMONO_MONO_M] = "geistmono mono-m",
    [UI_FONT_GEISTMONO_NUM_M] = "geistmono num-m",
    [UI_FONT_GEISTMONO_NUM_L] = "geistmono num-l",
    [UI_FONT_GEIST_CLOCK_L] = "geist clock-l",
    [UI_FONT_GEIST_CLOCK_S] = "geist clock-s",
    [UI_FONT_ALEXANDRIA_TEXT_S] = "alexandria text-s",
    [UI_FONT_ALEXANDRIA_TEXT_M] = "alexandria text-m",
    [UI_FONT_ALEXANDRIA_CLOCK_L] = "alexandria clock-l",
    [UI_FONT_ALEXANDRIA_CLOCK_S] = "alexandria clock-s",
};

static ui_type_t valid(ui_type_t role) { return (unsigned)role < UI_TYPE_COUNT ? role : UI_TYPE_TEXT_M; }

const ui_type_info_t *ui_type_info(ui_type_t role) { return &ROLES[valid(role)]; }

ui_font_asset_t ui_type_asset(ui_type_t role, uint8_t typeface)
{
    if (typeface >= UI_TYPEFACE_COUNT) typeface = UI_TYPEFACE_GEIST;
    return (ui_font_asset_t)ASSET[typeface][valid(role)];
}

ui_font_asset_t ui_type_fixed_asset(ui_type_t role) { return ui_type_asset(role, UI_TYPEFACE_GEIST); }

const char *ui_font_asset_name(ui_font_asset_t asset) { return (unsigned)asset < UI_FONT_COUNT ? NAMES[asset] : ""; }
