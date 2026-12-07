/*
 * The hold cue (design/components/keyboard/hold-cue.md; docs/contracts/safemode trigger 5, amended 2026-11-15): while
 * the home hold counts a press that has been down UI_MOTION_HOLD_CUE_MS, an overlay at the top of the screen reads
 * "Keep holding to restart in safe mode" over an 8-segment bar that fills as the hold goes on (solid when the theme's
 * bar style is). safemode_home.c sets it from every touch read with sm_home_cue_segments(); it only draws.
 *
 * The toast's body (settings_device sd_widgets.c), at the top instead of the bottom -- the holding hand covers the
 * bottom: 16, 16, 448 x 56, radius.control, opaque surface-2, a 1 px line rim; the text at 32, 24 (type.text-m, text,
 * one line); the bar 416 x 6 at 32, 56 (bar.md: lit accent, track track; segmented with 4 px gaps, or a solid fill of
 * one more eighth per step with radius.badge ends). Built once, hidden, as the lowest child of lv_layer_top(): every
 * full-screen thing there (a Settings page, the ambient clock, a refresh pass) covers it, and a toast at the bottom
 * never meets it. It appears in one frame with no animation (the corner radius is read from the theme then; the bar
 * reads the bar style when it draws), a step repaints the bar only (416 x 6), and it goes in one frame. Nothing in it
 * is clickable, so LVGL's object search passes through it: the press stays with Home.
 *
 * LVGL task only (the read callback, LVGL lock held). Nothing here blocks.
 */
#include "safemode_internal.h"
#include "lvgl.h"
#include "ui.h"         /* ui_switch(), ui_radius() */
#include "ui_fonts.h"   /* ui_font() */
#include "ui_screen.h"  /* ui_box(), ui_label(), ui_color(), ui_style_bg() / _border() */

#define CUE_X UI_SIZE_MARGIN                              /* 16 */
#define CUE_Y UI_SIZE_MARGIN                              /* 16 */
#define CUE_W (UI_SIZE_CANVAS - 2 * UI_SIZE_MARGIN)       /* 448 */
#define CUE_H 56
#define CUE_PAD_X UI_SPACE_4                              /* 16: the text and the bar at x 32 */
#define CUE_TEXT_Y 8                                      /* text at y 24 (space.2 above it) */
#define CUE_BAR_Y (CUE_TEXT_Y + UI_TYPE_LINE_TEXT_M + 8)  /* 40: bar at y 56 (8 px under the text) */
#define CUE_BAR_W (CUE_W - 2 * CUE_PAD_X)                 /* 416 */
#define CUE_BAR_H 6
#define CUE_GAP UI_SPACE_1                                /* 4: between segments */
#define CUE_TEXT "Keep holding to restart in safe mode"

static lv_obj_t *s_body, *s_bar;
static volatile uint8_t s_lit;                            /* segments lit now; 0 = not shown */

static void rect(lv_layer_t *layer, int32_t x0, int32_t y0, int32_t w, int32_t h, ui_token_t tk, int32_t radius)
{
    lv_draw_rect_dsc_t d;
    lv_draw_rect_dsc_init(&d);
    d.bg_color = ui_color(tk);
    d.bg_opa = LV_OPA_COVER;
    d.radius = radius;
    d.border_width = 0;
    const lv_area_t a = {x0, y0, x0 + w - 1, y0 + h - 1};
    lv_draw_rect(layer, &d, &a);
}

/* bar.md: segment k of n spans floor(k (W + 4) / n) .. floor((k + 1) (W + 4) / n) - 4, square ends; solid: the track
 * and a fill of round(lit / n x W) (at least h), radius.badge capped at half the height. */
static void bar_draw(lv_event_t *e)
{
    lv_obj_t *o = lv_event_get_current_target(e);
    lv_layer_t *layer = lv_event_get_layer(e);
    lv_area_t a;
    lv_obj_get_coords(o, &a);
    const int lit = s_lit;
    if (ui_switch(UI_SWITCH_BAR_STYLE) == UI_BAR_STYLE_SOLID) {
        int32_t r = ui_radius(UI_RADIUS_BADGE);
        if (r > CUE_BAR_H / 2) r = CUE_BAR_H / 2;
        rect(layer, a.x1, a.y1, CUE_BAR_W, CUE_BAR_H, UI_TK_TRACK, r);
        int32_t fw = (lit * CUE_BAR_W + SM_HOME_CUE_SEGMENTS / 2) / SM_HOME_CUE_SEGMENTS;
        if (fw > 0 && fw < CUE_BAR_H) fw = CUE_BAR_H;
        if (fw > 0) rect(layer, a.x1, a.y1, fw, CUE_BAR_H, UI_TK_ACCENT, r);
        return;
    }
    for (int k = 0; k < SM_HOME_CUE_SEGMENTS; k++) {
        const int32_t x0 = k * (CUE_BAR_W + CUE_GAP) / SM_HOME_CUE_SEGMENTS;
        const int32_t x1 = (k + 1) * (CUE_BAR_W + CUE_GAP) / SM_HOME_CUE_SEGMENTS - CUE_GAP;
        rect(layer, a.x1 + x0, a.y1, x1 - x0, CUE_BAR_H, k < lit ? UI_TK_ACCENT : UI_TK_TRACK, 0);
    }
}

void sm_cue_init(void)
{
    if (s_body) return;
    s_body = ui_box(lv_layer_top());                         /* (ui_box: not clickable, not scrollable) */
    lv_obj_set_pos(s_body, CUE_X, CUE_Y);
    lv_obj_set_size(s_body, CUE_W, CUE_H);
    lv_obj_add_style(s_body, ui_style_bg(UI_TK_SURFACE_2), 0);
    lv_obj_add_style(s_body, ui_style_border(UI_TK_LINE), 0);
    lv_obj_set_style_border_width(s_body, UI_SIZE_HAIRLINE, 0);
    lv_obj_t *l = ui_label(s_body, ui_font(UI_TYPE_TEXT_M), UI_TK_TEXT, CUE_TEXT);
    lv_obj_remove_flag(l, LV_OBJ_FLAG_CLICKABLE);
    /* children sit inside the rim: positions relative to the body less the hairline */
    lv_obj_set_pos(l, CUE_PAD_X - UI_SIZE_HAIRLINE, CUE_TEXT_Y - UI_SIZE_HAIRLINE);
    lv_obj_set_size(l, CUE_BAR_W, UI_TYPE_LINE_TEXT_M);
    lv_label_set_long_mode(l, LV_LABEL_LONG_DOT);            /* one line (339 px in Geist): a guard only */
    s_bar = ui_box(s_body);
    lv_obj_set_pos(s_bar, CUE_PAD_X - UI_SIZE_HAIRLINE, CUE_BAR_Y - UI_SIZE_HAIRLINE);
    lv_obj_set_size(s_bar, CUE_BAR_W, CUE_BAR_H);
    lv_obj_add_event_cb(s_bar, bar_draw, LV_EVENT_DRAW_MAIN, NULL);
    lv_obj_add_flag(s_body, LV_OBJ_FLAG_HIDDEN);
    lv_obj_move_to_index(s_body, 0);                         /* under everything else on the top layer */
}

void sm_cue_set(uint8_t lit)
{
    if (lit > SM_HOME_CUE_SEGMENTS) lit = SM_HOME_CUE_SEGMENTS;
    if (!s_body || lit == s_lit) return;
    const uint8_t was = s_lit;
    s_lit = lit;
    if (!lit) {
        lv_obj_add_flag(s_body, LV_OBJ_FLAG_HIDDEN);         /* gone in one frame: Home redraws under it */
    } else if (!was) {
        lv_obj_set_style_radius(s_body, ui_radius(UI_RADIUS_CONTROL), 0);
        lv_obj_remove_flag(s_body, LV_OBJ_FLAG_HIDDEN);      /* in one frame, no animation */
    } else {
        lv_obj_invalidate(s_bar);                            /* one more segment: the bar only */
    }
}

uint8_t sm_cue_lit(void) { return s_lit; }
