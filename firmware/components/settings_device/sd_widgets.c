/*
 * The drawn parts of the Settings page (sd_ui.h), after design/components/keyboard/: list-row icon tile, glyphs,
 * switch, slider (bar.md, slider.md), pill and full-width buttons (button.md), the header chip (chip.md) and the
 * toast (toast.md; sd_toast(), sd_toast_dismiss(), sd_toast_set_show_hook() of the seam). Icon tiles, glyphs, the
 * switch and the slider draw themselves in LV_EVENT_DRAW_MAIN from the token table as it is at draw time, so a theme
 * change (one full repaint) restyles them without code; everything else uses the seam's shared styles.
 */
#include <stdio.h>
#include <string.h>
#include "appstate.h"
#include "esp_log.h"
#include "esp_timer.h"
#include "freertos/FreeRTOS.h"
#include "m80_reg.h"
#include "board.h"
#include "profile.h"
#include "sd_fmt.h"
#include "sd_icons.h"
#include "sd_toast_q.h"
#include "sd_ui.h"
#include "ui.h"

static const char *TAG = "settings_device";

/* ------------------------------------------------------------------------------------------------ styles */
static lv_style_t s_rad[UI_RADIUS_COUNT];
static bool s_rad_made[UI_RADIUS_COUNT];

lv_style_t *sd_style_radius(ui_radius_t r)
{
    if ((unsigned)r >= UI_RADIUS_COUNT) r = UI_RADIUS_CONTROL;
    if (!s_rad_made[r]) {
        lv_style_init(&s_rad[r]);
        lv_style_set_radius(&s_rad[r], ui_radius(r));
        s_rad_made[r] = true;
    }
    return &s_rad[r];
}

/* A theme was applied (LVGL lock held): the radius set may have changed. Everything drawn by hand reads the table
 * at draw time, inside the theme's one full repaint. */
static void sd_restyle(const ui_theme_t *t)
{
    (void)t;
    for (int r = 0; r < UI_RADIUS_COUNT; r++) {
        if (!s_rad_made[r]) continue;
        lv_style_set_radius(&s_rad[r], ui_radius((ui_radius_t)r));
        lv_obj_report_style_change(&s_rad[r]);
    }
}
UI_ON_THEME(settings_device_restyle, 1000, sd_restyle);

lv_obj_t *sd_label(lv_obj_t *parent, ui_type_t role, ui_token_t tk, const char *text)
{
    return ui_label(parent, ui_font(role), tk, text);
}

lv_obj_t *sd_label_inherit(lv_obj_t *parent, ui_type_t role, const char *text)
{
    lv_obj_t *l = lv_label_create(parent);
    lv_obj_add_style(l, ui_style_type(role), 0);
    lv_label_set_text(l, text);
    return l;
}

void sd_label_tk(lv_obj_t *label, ui_token_t from, ui_token_t to)
{
    if (from != to) lv_obj_replace_style(label, ui_style_text(from), ui_style_text(to), 0);
}

lv_obj_t *sd_hairline(lv_obj_t *parent, int x, int y, int w)
{
    lv_obj_t *o = ui_box(parent);
    lv_obj_set_pos(o, x, y);
    lv_obj_set_size(o, w, UI_SIZE_HAIRLINE);
    lv_obj_add_style(o, ui_style_bg(UI_TK_LINE), 0);
    return o;
}

/* hue h (1..8) part p (0 hue, 1 fill, 2 edge, 3 on); hue 0 is neutral (ui_tokens.h) */
static ui_token_t hue_tk(uint8_t h, int p)
{
    if (h >= 1 && h <= 8) return (ui_token_t)(UI_TK_HUE_FIRST + (h - 1) * UI_TK_HUE_STRIDE + p);
    static const ui_token_t NEUTRAL[4] = {UI_TK_HUE_NEUTRAL, UI_TK_HUE_NEUTRAL_FILL, UI_TK_HUE_NEUTRAL_EDGE,
                                          UI_TK_HUE_NEUTRAL_ON};
    return NEUTRAL[p & 3];
}

static uint32_t ud(lv_obj_t *o) { return (uint32_t)(uintptr_t)lv_obj_get_user_data(o); }
static void set_ud(lv_obj_t *o, uint32_t v) { lv_obj_set_user_data(o, (void *)(uintptr_t)v); }

static void fill(lv_layer_t *layer, const lv_area_t *a, ui_token_t bg, int radius, int border_w, ui_token_t border)
{
    lv_draw_rect_dsc_t d;
    lv_draw_rect_dsc_init(&d);
    d.bg_color = ui_color(bg);
    d.bg_opa = LV_OPA_COVER;
    d.radius = radius;
    if (border_w) {
        d.border_color = ui_color(border);
        d.border_width = border_w;
        d.border_opa = LV_OPA_COVER;
    } else {
        d.border_width = 0;
    }
    lv_draw_rect(layer, &d, a);
}

static lv_area_t rect_at(const lv_area_t *base, int x, int y, int w, int h)
{
    lv_area_t a = {base->x1 + x, base->y1 + y, base->x1 + x + w - 1, base->y1 + y + h - 1};
    return a;
}

/* ------------------------------------------------------------------------------------------------ glyphs */
#define NO_ICON 0xFFFFu
#define MAX_ICONS 32

static const lv_image_dsc_t *icon_dsc(uint32_t idx)
{
    static lv_image_dsc_t dsc[MAX_ICONS]; /* static: LVGL may key caches by the source pointer */
    if (idx >= SD_ICON_COUNT || idx >= MAX_ICONS) return NULL;
    lv_image_dsc_t *d = &dsc[idx];
    if (!d->data) {
        const sd_icon_t *ic = &SD_ICONS[idx];
        d->header.magic = LV_IMAGE_HEADER_MAGIC;
        d->header.cf = LV_COLOR_FORMAT_A8;
        d->header.w = ic->size;
        d->header.h = ic->size;
        d->header.stride = ic->size;
        d->data_size = (uint32_t)ic->size * ic->size;
        d->data = ic->a8;
    }
    return d;
}

static uint32_t icon_index(const char *name, int size)
{
    const sd_icon_t *ic = sd_icon_find(name, size);
    return ic ? (uint32_t)(ic - SD_ICONS) : NO_ICON;
}

/* the glyph idx centred on area a, tinted with tk */
static void draw_glyph(lv_layer_t *layer, uint32_t idx, const lv_area_t *a, ui_token_t tk)
{
    const lv_image_dsc_t *d = icon_dsc(idx);
    if (!d) return;
    int w = d->header.w, h = d->header.h;
    int x = a->x1 + (lv_area_get_width(a) - w) / 2, y = a->y1 + (lv_area_get_height(a) - h) / 2;
    lv_area_t g = {x, y, x + w - 1, y + h - 1};
    lv_draw_image_dsc_t img;
    lv_draw_image_dsc_init(&img);
    img.src = d;
    img.recolor = ui_color(tk);
    img.recolor_opa = LV_OPA_COVER;
    lv_draw_image(layer, &img, &g);
}

/* glyph object: user data = icon index << 8 | token */
static void glyph_draw(lv_event_t *e)
{
    lv_obj_t *o = lv_event_get_current_target(e);
    uint32_t v = ud(o);
    ui_token_t tk = (ui_token_t)(v & 0xFF);
    if (tk == SD_TK_PRESSED_TEXT) {
        lv_obj_t *p = lv_obj_get_parent(o);
        tk = p && lv_obj_has_state(p, LV_STATE_PRESSED) ? UI_TK_TEXT : UI_TK_TEXT_2;
    }
    lv_area_t a;
    lv_obj_get_coords(o, &a);
    draw_glyph(lv_event_get_layer(e), v >> 8, &a, tk);
}

lv_obj_t *sd_glyph(lv_obj_t *parent, const char *name, int size, ui_token_t tk)
{
    lv_obj_t *g = ui_box(parent);
    lv_obj_set_size(g, size, size);
    set_ud(g, icon_index(name, size) << 8 | (uint32_t)(tk & 0xFF));
    lv_obj_add_event_cb(g, glyph_draw, LV_EVENT_DRAW_MAIN, NULL);
    return g;
}

void sd_glyph_tk(lv_obj_t *g, ui_token_t tk)
{
    uint32_t v = (ud(g) & ~0xFFu) | (uint32_t)(tk & 0xFF);
    if (v != ud(g)) {
        set_ud(g, v);
        lv_obj_invalidate(g);
    }
}

/* ------------------------------------------------------------------------------------------------ icon tile */
/* user data = icon index << 16 | hue << 8 | disabled */
static void tile_draw(lv_event_t *e)
{
    lv_obj_t *o = lv_event_get_current_target(e);
    lv_layer_t *layer = lv_event_get_layer(e);
    uint32_t v = ud(o);
    uint8_t hue = (v >> 8) & 0xFF;
    bool tinted = ui_switch(UI_SWITCH_TILE_STYLE) == UI_TILE_STYLE_TINTED;
    lv_area_t a;
    lv_obj_get_coords(o, &a);
    fill(layer, &a, tinted ? hue_tk(hue, 1) : UI_TK_SURFACE, ui_radius(UI_RADIUS_CONTROL), UI_SIZE_HAIRLINE,
         tinted ? hue_tk(hue, 2) : UI_TK_LINE);
    draw_glyph(layer, v >> 16, &a, (v & 1) ? UI_TK_OFF : hue_tk(hue, 0));
}

lv_obj_t *sd_icon_tile(lv_obj_t *parent, const char *glyph, uint8_t hue)
{
    lv_obj_t *t = ui_box(parent);
    lv_obj_set_size(t, 40, 40);
    set_ud(t, icon_index(glyph, 20) << 16 | (uint32_t)hue << 8);
    lv_obj_add_event_cb(t, tile_draw, LV_EVENT_DRAW_MAIN, NULL);
    return t;
}

void sd_icon_tile_disabled(lv_obj_t *t, bool disabled)
{
    uint32_t v = (ud(t) & ~1u) | (disabled ? 1u : 0u);
    if (v != ud(t)) {
        set_ud(t, v);
        lv_obj_invalidate(t);
    }
}

static void hero_draw(lv_event_t *e)
{
    lv_obj_t *o = lv_event_get_current_target(e);
    lv_layer_t *layer = lv_event_get_layer(e);
    lv_area_t a;
    lv_obj_get_coords(o, &a);
    fill(layer, &a, UI_TK_SURFACE, ui_radius(UI_RADIUS_TILE), UI_SIZE_HAIRLINE, UI_TK_LINE);
    draw_glyph(layer, ud(o), &a, UI_TK_TEXT);
}

lv_obj_t *sd_hero(lv_obj_t *parent, const char *glyph)
{
    lv_obj_t *t = ui_box(parent);
    lv_obj_set_size(t, 72, 72);
    set_ud(t, icon_index(glyph, 28));
    lv_obj_add_event_cb(t, hero_draw, LV_EVENT_DRAW_MAIN, NULL);
    return t;
}

/* ------------------------------------------------------------------------------------------------ switch */
/* user data = on | disabled << 1 */
static void switch_draw(lv_event_t *e)
{
    lv_obj_t *o = lv_event_get_current_target(e);
    lv_layer_t *layer = lv_event_get_layer(e);
    uint32_t v = ud(o);
    bool on = v & 1, disabled = v & 2;
    int r = ui_radius(UI_RADIUS_CONTROL), kr = r > 4 ? r - 4 : 0;
    lv_area_t a;
    lv_obj_get_coords(o, &a);
    if (disabled) fill(layer, &a, UI_TK_SURFACE, r, UI_SIZE_HAIRLINE, UI_TK_LINE);
    else if (on) fill(layer, &a, UI_TK_ACCENT, r, 0, UI_TK_ACCENT);
    else fill(layer, &a, UI_TK_SURFACE_2, r, UI_SIZE_HAIRLINE, UI_TK_LINE);
    lv_area_t k = rect_at(&a, on ? 32 : 4, 4, 28, 28);
    fill(layer, &k, on && !disabled ? UI_TK_ON_ACCENT : UI_TK_OFF, kr, 0, UI_TK_OFF);
}

lv_obj_t *sd_switch(lv_obj_t *parent)
{
    lv_obj_t *s = ui_box(parent);
    lv_obj_set_size(s, 64, 36);
    set_ud(s, 0);
    lv_obj_add_event_cb(s, switch_draw, LV_EVENT_DRAW_MAIN, NULL);
    return s;
}

void sd_switch_set(lv_obj_t *s, bool on, bool disabled)
{
    uint32_t v = (on ? 1u : 0u) | (disabled ? 2u : 0u);
    if (v != ud(s)) {
        set_ud(s, v);
        lv_obj_invalidate(s); /* 64 x 36: the knob jumps, no slide */
    }
}

bool sd_switch_on(lv_obj_t *s) { return ud(s) & 1; }

/* ------------------------------------------------------------------------------------------------ slider */
/* The band of the 104 px row from y 48 (the touch target, slider.md): the bar 20 high at band y 18 (row y 66), the
 * thumb 12 x 36 at band y 10 (row y 58). user data = level (0xFF: not drawn yet) | disabled << 8 | hue << 16. */
#define SL_BAR_Y 18
#define SL_BAR_H 20
#define SL_THUMB_Y 10
#define SL_THUMB_W 12
#define SL_THUMB_H 36
#define SL_UNSET 0xFFu

static bool bar_solid(void) { return ui_switch(UI_SWITCH_BAR_STYLE) == UI_BAR_STYLE_SOLID; }

static void slider_draw(lv_event_t *e)
{
    lv_obj_t *o = lv_event_get_current_target(e);
    lv_layer_t *layer = lv_event_get_layer(e);
    uint32_t v = ud(o);
    if ((v & 0xFF) == SL_UNSET) return;
    int level = (int)(v & 0xFF);
    bool disabled = (v >> 8) & 1, solid = bar_solid();
    ui_token_t lit_tk = disabled ? UI_TK_OFF : hue_tk((v >> 16) & 0xFF, 0);
    lv_area_t a;
    lv_obj_get_coords(o, &a);
    if (solid) {
        int r = ui_radius(UI_RADIUS_BADGE), fw = sd_bar_fill_w(level, SD_W, SL_BAR_H);
        if (r > SL_BAR_H / 2) r = SL_BAR_H / 2;
        lv_area_t t = rect_at(&a, 0, SL_BAR_Y, SD_W, SL_BAR_H);
        fill(layer, &t, UI_TK_TRACK, r, 0, UI_TK_TRACK);
        if (fw) {
            lv_area_t f = rect_at(&a, 0, SL_BAR_Y, fw, SL_BAR_H);
            fill(layer, &f, lit_tk, r, 0, lit_tk);
        }
    } else {
        int lit = sd_bar_lit(level, 100, SD_BAR_SEGMENTS);
        for (int k = 0; k < SD_BAR_SEGMENTS; k++) {
            int x0, x1;
            sd_bar_segment(k, SD_BAR_SEGMENTS, SD_W, &x0, &x1);
            lv_area_t s = rect_at(&a, x0, SL_BAR_Y, x1 - x0, SL_BAR_H);
            fill(layer, &s, k < lit ? lit_tk : UI_TK_TRACK, 0, 0, UI_TK_TRACK);
        }
    }
    int cx = sd_slider_thumb_x(level, solid);
    lv_area_t th = rect_at(&a, cx - SL_THUMB_W / 2, SL_THUMB_Y, SL_THUMB_W, SL_THUMB_H);
    fill(layer, &th, disabled ? UI_TK_OFF : UI_TK_TEXT, ui_radius(UI_RADIUS_BADGE), 3, UI_TK_BG);
}

static void inval_band(lv_obj_t *o, int x0, int x1, int y0, int y1) /* x1, y1 excluded; band coordinates */
{
    if (x0 < 0) x0 = 0;
    if (x1 > SD_W) x1 = SD_W;
    if (x1 <= x0) return;
    lv_area_t a;
    lv_obj_get_coords(o, &a);
    lv_area_t r = rect_at(&a, x0, y0, x1 - x0, y1 - y0);
    lv_obj_invalidate_area(o, &r);
}

lv_obj_t *sd_slider(lv_obj_t *parent, uint8_t hue)
{
    lv_obj_t *s = ui_box(parent);
    lv_obj_set_size(s, SD_W, 56);
    set_ud(s, SL_UNSET | (uint32_t)hue << 16);
    lv_obj_add_event_cb(s, slider_draw, LV_EVENT_DRAW_MAIN, NULL);
    return s;
}

void sd_slider_set(lv_obj_t *s, int level, bool disabled)
{
    if (level < 0) level = 0;
    if (level > 100) level = 100;
    uint32_t old = ud(s);
    uint32_t v = (old & 0xFF0000u) | (uint32_t)level | (disabled ? 0x100u : 0u);
    if (v == old) return;
    set_ud(s, v);
    int was = (int)(old & 0xFF);
    if (was == (int)SL_UNSET || ((old ^ v) & 0x100u)) {
        lv_obj_invalidate(s);
        return;
    }
    /* repaint budget (slider.md): the changed segments (or fill span), the old and the new thumb */
    bool solid = bar_solid();
    if (solid) {
        int f0 = sd_bar_fill_w(was, SD_W, SL_BAR_H), f1 = sd_bar_fill_w(level, SD_W, SL_BAR_H);
        int lo = f0 < f1 ? f0 : f1, hi = f0 < f1 ? f1 : f0;
        if (lo != hi) inval_band(s, lo - SL_BAR_H, hi + SL_BAR_H, SL_BAR_Y, SL_BAR_Y + SL_BAR_H);
    } else {
        int l0 = sd_bar_lit(was, 100, SD_BAR_SEGMENTS), l1 = sd_bar_lit(level, 100, SD_BAR_SEGMENTS);
        if (l0 != l1) {
            int lo = l0 < l1 ? l0 : l1, hi = l0 < l1 ? l1 : l0, x0, x1, y0, y1;
            sd_bar_segment(lo, SD_BAR_SEGMENTS, SD_W, &x0, &y0);
            sd_bar_segment(hi - 1, SD_BAR_SEGMENTS, SD_W, &y1, &x1);
            inval_band(s, x0, x1, SL_BAR_Y, SL_BAR_Y + SL_BAR_H);
        }
    }
    int c0 = sd_slider_thumb_x(was, solid), c1 = sd_slider_thumb_x(level, solid);
    if (c0 != c1) {
        inval_band(s, c0 - SL_THUMB_W / 2, c0 + SL_THUMB_W / 2, SL_THUMB_Y, SL_THUMB_Y + SL_THUMB_H);
        inval_band(s, c1 - SL_THUMB_W / 2, c1 + SL_THUMB_W / 2, SL_THUMB_Y, SL_THUMB_Y + SL_THUMB_H);
    }
}

int sd_slider_level(lv_obj_t *s)
{
    uint32_t v = ud(s) & 0xFF;
    return v == SL_UNSET ? -1 : (int)v;
}

/* ------------------------------------------------------------------------------------------------ taps */
static lv_point_t s_tap_at;
static bool s_tap_moved;

static void tap_guard(lv_event_t *e)
{
    lv_event_code_t code = lv_event_get_code(e);
    lv_indev_t *in = lv_indev_active();
    if (!in || (code != LV_EVENT_PRESSED && code != LV_EVENT_PRESSING)) return;
    lv_point_t p;
    lv_indev_get_point(in, &p);
    if (code == LV_EVENT_PRESSED) {
        s_tap_at = p;
        s_tap_moved = false;
    } else if (!s_tap_moved && (LV_ABS(p.x - s_tap_at.x) > SD_TAP_SLOP || LV_ABS(p.y - s_tap_at.y) > SD_TAP_SLOP)) {
        s_tap_moved = true; /* a swipe across it (a sub-page does nothing on a swipe) */
        lv_obj_remove_state(lv_event_get_current_target(e), LV_STATE_PRESSED);
    }
}

void sd_tap_target(lv_obj_t *obj)
{
    lv_obj_add_flag(obj, LV_OBJ_FLAG_CLICKABLE);
    lv_obj_remove_flag(obj, LV_OBJ_FLAG_PRESS_LOCK);
    lv_obj_add_event_cb(obj, tap_guard, LV_EVENT_ALL, NULL);
}

bool sd_tap_ok(void) { return !s_tap_moved; }

/* ------------------------------------------------------------------------------------------------ buttons */
lv_obj_t *sd_pill(lv_obj_t *parent, const char *text)
{
    lv_obj_t *p = ui_box(parent);
    sd_tap_target(p);
    lv_obj_set_size(p, LV_SIZE_CONTENT, 40);
    lv_obj_set_style_pad_hor(p, UI_SPACE_4 - UI_SIZE_HAIRLINE, 0); /* label + 32 with the 1 px rim */
    lv_obj_add_style(p, sd_style_radius(UI_RADIUS_CONTROL), 0);
    lv_obj_add_style(p, ui_style_bg(UI_TK_SURFACE_2), 0);
    lv_obj_add_style(p, ui_style_border(UI_TK_LINE), 0);
    lv_obj_set_style_border_width(p, UI_SIZE_HAIRLINE, 0);
    lv_obj_add_style(p, ui_style_text(UI_TK_TEXT), 0);
    lv_obj_add_style(p, ui_style_bg(UI_TK_RAISE), LV_STATE_PRESSED); /* pressed: raise, no rim, label in text */
    lv_obj_add_style(p, ui_style_border(UI_TK_RAISE), LV_STATE_PRESSED); /* (the rim melts into the fill) */
    lv_obj_add_style(p, ui_style_text(UI_TK_OFF), LV_STATE_DISABLED);
    lv_obj_set_ext_click_area(p, (UI_SIZE_TOUCH_MIN - 40) / 2); /* 56 px hit area */
    char up[24];
    sd_fmt_upper(up, sizeof up, text ? text : "");
    lv_obj_t *l = sd_label_inherit(p, UI_TYPE_MONO_S, up);
    lv_obj_align(l, LV_ALIGN_LEFT_MID, 0, 0);
    return p;
}

void sd_pill_disabled(lv_obj_t *p, bool disabled)
{
    if (disabled == lv_obj_has_state(p, LV_STATE_DISABLED)) return;
    if (disabled) lv_obj_add_state(p, LV_STATE_DISABLED); /* label in off; LVGL sends no events: no pressed look */
    else lv_obj_remove_state(p, LV_STATE_DISABLED);
}

lv_obj_t *sd_button(lv_obj_t *parent, sd_btn_kind_t kind, int y, const char *text)
{
    lv_obj_t *b = ui_box(parent);
    sd_tap_target(b);
    lv_obj_set_pos(b, SD_X, y);
    lv_obj_set_size(b, SD_W, kind == SD_BTN_PLAIN ? 56 : 64);
    lv_obj_add_style(b, sd_style_radius(UI_RADIUS_TILE), 0);
    switch (kind) {
    case SD_BTN_PRIMARY:
        lv_obj_add_style(b, ui_style_bg(UI_TK_ACCENT), 0);
        lv_obj_add_style(b, ui_style_text(UI_TK_ON_ACCENT), 0);
        break;
    case SD_BTN_SECONDARY:
        lv_obj_add_style(b, ui_style_bg(UI_TK_SURFACE_2), 0);
        lv_obj_add_style(b, ui_style_border(UI_TK_LINE), 0);
        lv_obj_set_style_border_width(b, UI_SIZE_HAIRLINE, 0);
        lv_obj_add_style(b, ui_style_border(UI_TK_RAISE), LV_STATE_PRESSED); /* pressed: no rim */
        lv_obj_add_style(b, ui_style_text(UI_TK_TEXT), 0);
        break;
    default: lv_obj_add_style(b, ui_style_text(UI_TK_TEXT_2), 0); break; /* plain: no fill until pressed */
    }
    lv_obj_add_style(b, ui_style_bg(UI_TK_RAISE), LV_STATE_PRESSED);  /* every kind: raise, label in text */
    lv_obj_add_style(b, ui_style_text(UI_TK_TEXT), LV_STATE_PRESSED);
    lv_obj_t *l = sd_label_inherit(b, UI_TYPE_TEXT_M, text);
    lv_obj_center(l);
    return b;
}

/* ------------------------------------------------------------------------------------------------ chip */
int sd_text_w(ui_type_t role, const char *s)
{
    lv_point_t p;
    lv_text_get_size(&p, s, ui_font(role), ui_type_info(role)->tracking, 0, LV_COORD_MAX, LV_TEXT_FLAG_NONE);
    return p.x;
}

void sd_computer_name(char *buf, size_t n)
{
    char prof[48] = "", host[64] = "";
    if (!profile_active_name(prof, sizeof prof)) prof[0] = 0;
    appstate_get_host_name(host, sizeof host);
    sd_fmt_computer(buf, n, prof, host);
}

void sd_chip_create(sd_chip_t *c, lv_obj_t *parent, int max_w)
{
    memset(c, 0, sizeof *c);
    c->max_w = max_w;
    c->linked = -1;
    c->box = ui_box(parent);
    lv_obj_set_size(c->box, LV_SIZE_CONTENT, 24);
    lv_obj_set_flex_flow(c->box, LV_FLEX_FLOW_ROW);
    lv_obj_set_flex_align(c->box, LV_FLEX_ALIGN_START, LV_FLEX_ALIGN_CENTER, LV_FLEX_ALIGN_CENTER); /* (content width: START; the box itself is aligned right) */
    lv_obj_set_style_pad_column(c->box, UI_SPACE_2, 0);
    lv_obj_align(c->box, LV_ALIGN_TOP_RIGHT, -SD_X, SD_HDR_Y);
    c->dot = ui_box(c->box);
    lv_obj_set_size(c->dot, 8, 8);
    lv_obj_set_style_radius(c->dot, LV_RADIUS_CIRCLE, 0);
    lv_obj_add_style(c->dot, ui_style_bg(UI_TK_OFF), 0);
    c->label = sd_label(c->box, UI_TYPE_MONO_S, UI_TK_MUTED, "");
    lv_label_set_long_mode(c->label, LV_LABEL_LONG_DOT);
    lv_obj_set_height(c->label, UI_TYPE_LINE_MONO_S);
    sd_chip_update(c);
}

void sd_chip_update(sd_chip_t *c)
{
    if (!c->box) return;
    int linked = appstate_linked() ? 1 : 0;
    char text[48], name[48];
    if (linked) {
        sd_computer_name(name, sizeof name);
        sd_fmt_upper(text, sizeof text, name);
    } else {
        snprintf(text, sizeof text, "NO COMPUTER");
    }
    if (linked != c->linked) {
        lv_obj_replace_style(c->dot, ui_style_bg(c->linked == 1 ? UI_TK_OK : UI_TK_OFF),
                             ui_style_bg(linked ? UI_TK_OK : UI_TK_OFF), 0);
        c->linked = linked;
    }
    if (strcmp(text, c->text) != 0) {
        snprintf(c->text, sizeof c->text, "%s", text);
        int w = sd_text_w(UI_TYPE_MONO_S, text);
        lv_obj_set_width(c->label, w < c->max_w ? w + 1 : c->max_w); /* a longer name ends with "..." */
        lv_label_set_text(c->label, text);
    }
}

/* ------------------------------------------------------------------------------------------------ toast */
/* Shared with any task (sd_toast); the LVGL timer below draws it. One toast at a time (the slot: sd_toast_q.c): a new
 * one replaces the shown one in place, with its own hold time. The text is drawn after the room rule (toast.md "Room",
 * sd_fmt_toast_fit): a long label gives way to " failed: <reason>"; LV_LABEL_LONG_DOT stays as the last guard.
 *
 * The toast's box (16, 408, 448 x 56) is shared with the sound level bar (sound contract S19, request R4; toast.md and
 * level-bar.md: "a toast replaces a shown level bar and a level bar replaces a shown toast, in place"): the show hook
 * runs right before every toast is drawn, so the box's other user leaves first, and sd_toast_dismiss() is how that user
 * takes the box from a toast. A toast that takes the box from another toast or from that other user appears in place,
 * with no slide (toast.md "Replaced"). */
static portMUX_TYPE s_tmux = portMUX_INITIALIZER_UNLOCKED;
static sd_tq_t s_tq;                                /* under s_tmux */

static lv_obj_t *s_toast, *s_toast_glyph, *s_toast_label;
static void (*volatile s_toast_show_hook)(void);    /* LVGL task */

#define TOAST_Y 408
#define TOAST_H 56

void sd_toast(sd_toast_kind_t kind, const char *text)
{
    static const char *const KIND[] = {"finished", "failed", "info"};
    ESP_LOGI(TAG, "toast (%s): %s", (unsigned)kind < 3 ? KIND[kind] : "?", text ? text : "");
    int64_t until = esp_timer_get_time() + (kind == SD_TOAST_FAILED ? 5000 : 3000) * 1000LL;
    portENTER_CRITICAL(&s_tmux);
    sd_tq_ask(&s_tq, (uint8_t)kind, text, until);
    portEXIT_CRITICAL(&s_tmux);
}

/* The width of s[0..len) in the toast's face: the active type.text-m (Geist or Alexandria) and its tracking, as LVGL
 * lays the label out. */
static int toast_text_w(const char *s, size_t len, void *ctx)
{
    (void)ctx;
    return (int)lv_text_get_width(s, (uint32_t)len, ui_font(UI_TYPE_TEXT_M), ui_type_info(UI_TYPE_TEXT_M)->tracking);
}

bool sd_toast_drawn(char *out, size_t n)
{
    int64_t now = esp_timer_get_time();
    portENTER_CRITICAL(&s_tmux);
    bool shown = sd_tq_text(&s_tq, now, true, out, n);
    portEXIT_CRITICAL(&s_tmux);
    return shown;
}

bool sd_toast_now(char *out, size_t n)
{
    int64_t now = esp_timer_get_time();
    portENTER_CRITICAL(&s_tmux);
    bool shown = sd_tq_text(&s_tq, now, false, out, n);
    portEXIT_CRITICAL(&s_tmux);
    return shown;
}

static void toast_hide(void)
{
    if (!lv_obj_has_flag(s_toast, LV_OBJ_FLAG_HIDDEN)) lv_obj_add_flag(s_toast, LV_OBJ_FLAG_HIDDEN);
    lv_anim_delete(s_toast, NULL);
}

/* LVGL task: the toast that is drawn leaves in one frame (the page underneath redraws); a toast asked for since and not
 * drawn yet still shows at the next tick (sd_tq_end), its show hook taking the box back. No-op without one. */
void sd_toast_dismiss(void)
{
    if (!s_toast) return; /* (not built: nothing is up) */
    portENTER_CRITICAL(&s_tmux);
    bool up = sd_tq_end(&s_tq);
    portEXIT_CRITICAL(&s_tmux);
    if (up) toast_hide();
}

void sd_toast_set_show_hook(void (*hook)(void)) { s_toast_show_hook = hook; }

/* Another user of the box is up: a shown object on lv_layer_top() other than the toast with exactly the box's area
 * (sound's level bar; full-screen overlays such as the Settings page's frame do not count). */
static bool box_taken(void)
{
    lv_obj_t *top = lv_layer_top();
    for (uint32_t i = 0, n = lv_obj_get_child_count(top); i < n; i++) {
        lv_obj_t *o = lv_obj_get_child(top, (int32_t)i);
        if (o == s_toast || lv_obj_has_flag(o, LV_OBJ_FLAG_HIDDEN)) continue;
        lv_area_t a;
        lv_obj_get_coords(o, &a);
        if (a.x1 == SD_X && a.y1 == TOAST_Y && a.x2 == SD_X + SD_W - 1 && a.y2 == TOAST_Y + TOAST_H - 1) return true;
    }
    return false;
}

static void toast_shift(void *obj, int32_t v) { lv_obj_set_style_translate_y((lv_obj_t *)obj, v, 0); }

static void toast_show(uint8_t kind, const char *text, uint32_t seq)
{
    static const char *const GLYPH[] = {"check", "x", "alert"};
    static const ui_token_t TK[] = {UI_TK_OK, UI_TK_ERROR, UI_TK_TEXT_2};
    if (kind > 2) kind = 2;
    /* the box's other user leaves first, in this same frame: the toast replaces it in place */
    const bool in_place = !lv_obj_has_flag(s_toast, LV_OBJ_FLAG_HIDDEN) || box_taken();
    void (*hook)(void) = s_toast_show_hook;
    if (hook) hook();
    lv_obj_t *g = s_toast_glyph;
    lv_obj_delete(g); /* the glyph differs per kind: make it anew */
    s_toast_glyph = sd_glyph(s_toast, GLYPH[kind], 20, TK[kind]);
    lv_obj_set_pos(s_toast_glyph, 16 - UI_SIZE_HAIRLINE, 18 - UI_SIZE_HAIRLINE);
    char drawn[SD_TQ_DRAWN];
    sd_fmt_toast_fit(text, toast_text_w, NULL, drawn, sizeof drawn);  /* the room rule */
    lv_label_set_text(s_toast_label, drawn);
    portENTER_CRITICAL(&s_tmux);
    sd_tq_drawn(&s_tq, seq, drawn);
    portEXIT_CRITICAL(&s_tmux);
    if (lv_obj_has_flag(s_toast, LV_OBJ_FLAG_HIDDEN)) {
        lv_obj_remove_flag(s_toast, LV_OBJ_FLAG_HIDDEN);
        ui_chrome_set_hidden(true); /* a toast closes the navigation first (toast.md; here: the dock) */
        /* reduced motion while dimmed (the power feature caps the backlight): appears in place (motion.md); so does a
         * toast that takes the box from its other user */
        bool reduced = board_backlight_limit() < 100;
        if (reduced || in_place) {
            lv_obj_set_style_translate_y(s_toast, 0, 0);
        } else {
            lv_anim_t a;
            lv_anim_init(&a);
            lv_anim_set_var(&a, s_toast);
            lv_anim_set_exec_cb(&a, toast_shift);
            lv_anim_set_values(&a, UI_SIZE_TOAST_SHIFT, 0);
            lv_anim_set_duration(&a, UI_MOTION_TOAST_MS);
            lv_anim_set_path_cb(&a, lv_anim_path_ease_out);
            toast_shift(s_toast, UI_SIZE_TOAST_SHIFT);
            lv_anim_start(&a);
        }
    }
    /* (already shown: replaced in place, no slide) */
}

static void toast_timer(lv_timer_t *t)
{
    (void)t;
    char text[SD_TQ_TEXT];
    uint8_t kind = 0;
    uint32_t seq = 0;
    int64_t now = esp_timer_get_time();
    portENTER_CRITICAL(&s_tmux);
    sd_tq_do_t d = sd_tq_tick(&s_tq, now, &kind, text, sizeof text, &seq);
    portEXIT_CRITICAL(&s_tmux);
    if (d == SD_TQ_SHOW) toast_show(kind, text, seq);
    else if (d == SD_TQ_HIDE) toast_hide(); /* leaves in one frame */
}

static void toast_tapped(lv_event_t *e)
{
    (void)e;
    portENTER_CRITICAL(&s_tmux);
    sd_tq_end(&s_tq); /* a tap hides it at once (and is not delivered to the page underneath) */
    portEXIT_CRITICAL(&s_tmux);
    toast_hide();
}

/* Built before protect's overlays (M80_PHASE_UI order 900), so the ambient screen and the refresh pass stay above
 * it on lv_layer_top(). */
static void sd_toast_init(m80_link_t *link)
{
    (void)link;
    s_toast = ui_box(lv_layer_top());
    lv_obj_add_flag(s_toast, LV_OBJ_FLAG_CLICKABLE);
    lv_obj_set_pos(s_toast, SD_X, TOAST_Y);
    lv_obj_set_size(s_toast, SD_W, TOAST_H);
    lv_obj_add_style(s_toast, sd_style_radius(UI_RADIUS_CONTROL), 0);
    lv_obj_add_style(s_toast, ui_style_bg(UI_TK_SURFACE_2), 0);
    lv_obj_add_style(s_toast, ui_style_border(UI_TK_LINE), 0);
    lv_obj_set_style_border_width(s_toast, UI_SIZE_HAIRLINE, 0);
    s_toast_glyph = sd_glyph(s_toast, "x", 20, UI_TK_ERROR);
    s_toast_label = sd_label(s_toast, UI_TYPE_TEXT_M, UI_TK_TEXT, "");
    lv_obj_set_pos(s_toast_label, 48 - UI_SIZE_HAIRLINE, 16 - UI_SIZE_HAIRLINE); /* screen x 64, y 424 (inside the rim) */
    lv_obj_set_size(s_toast_label, 384, UI_TYPE_LINE_TEXT_M);
    lv_label_set_long_mode(s_toast_label, LV_LABEL_LONG_DOT); /* one line, cut with "..." at 384 px */
    lv_obj_add_event_cb(s_toast, toast_tapped, LV_EVENT_CLICKED, NULL);
    lv_obj_add_flag(s_toast, LV_OBJ_FLAG_HIDDEN);
    lv_timer_create(toast_timer, 50, NULL);
}
M80_INIT(settings_device_toast, M80_PHASE_UI, 800, sd_toast_init);
