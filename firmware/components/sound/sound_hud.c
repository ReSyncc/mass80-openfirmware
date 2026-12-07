/*
 * The level bar (docs/contracts/sound/README.md "The level bar"; design/components/keyboard/level-bar.md): sound-fw's
 * own overlay on lv_layer_top() in the toast's box (16, 408, 448 x 56; radius.control, color.surface-2 with a 1 px
 * color.line rim, opaque, theme tokens also over an image), relative to the box:
 *   glyph      16, 18, 20 x 20: volu in color.text-2, volx in color.muted
 *   bar        48, 24, 308 x 8: 24 segments or solid (bar.md), lit color.accent (muted: color.off), track color.track;
 *              the track only without a volume control
 *   value box  360, 10, 72 x 36, right-aligned (its right edge at 432, screen 448): "62%" in type.num-m color.text;
 *              "MUTED" in type.mono-s color.muted, vertically centred; "—" in type.num-m color.muted. The
 *              design's box is 64 (384, 418: "the width of 100%" in the browser's face); the bitmap num-m sets
 *              "100%" 66 wide, so it reaches 8 px further left, still clear of the bar (which ends at 356)
 *
 * When: sound_core decides at a STATE (sound_level_bar: a change of a level or a mute of the same output, `hud`, the
 * panel closed, the display ON or DIM, the pager started) and holds it UI_MOTION_HUD_MS after the last change; this
 * file shows it while that hold runs, the state is `on` and the display is ON or DIM (never OFF or under the ambient
 * clock: it never wakes the display). Appears and leaves in one frame; a change while shown updates the glyph, the bar
 * and the value in place. Never takes touches (not clickable: a touch goes to the page under it). Like a toast it
 * closes the navigation (ui_chrome_set_hidden(true)).
 *
 * The toast's box is shared (request R4 to settings-device): before showing, sd_toast_dismiss() (the toast leaves in
 * the frame the level bar appears); through sd_toast_set_show_hook() the level bar leaves right before any toast shows,
 * in the frame the toast is drawn (in place, no slide: level-bar.md, toast.md). One of them at a time; the level bar
 * is created before the toast, so a toast would be drawn above it. LVGL task: a 50 ms timer, like the toast's.
 */
#include <stdio.h>
#include <string.h>
#include "esp_timer.h"
#include "power_core.h"
#include "sd_rows.h"
#include "sound_ui.h"
#include "ui.h"

#define HUD_X 16
#define HUD_Y 408
#define HUD_W 448
#define HUD_H 56
#define G_X 16
#define G_Y 18
#define G_S 20
#define BAR_X 48
#define BAR_Y 24
#define BAR_W 308
#define BAR_H 8
#define V_X 360           /* right edge 432 (screen 448); 72 wide: see the value box in the comment above */
#define V_Y 10
#define V_W 72
#define V_H 36

static struct {
    lv_obj_t *box, *glyph, *bar, *value;
    bool shown;
    uint32_t gen;
    sound_lb_t lb;          /* as drawn */
    char value_text[8];     /* while shown, for dbg.sound */
} H;

static uint32_t now_ms(void) { return (uint32_t)(esp_timer_get_time() / 1000); }

const char *sound_hud_value(void) { return H.shown ? H.value_text : ""; }

static void glyph_draw(lv_event_t *e)
{
    lv_area_t a;
    lv_obj_get_coords(lv_event_get_current_target(e), &a);
    sound_glyph(lv_event_get_layer(e), H.lb.glyph, G_S, &a,
                SOUND_TK(H.lb.lit_off ? UI_TK_MUTED : UI_TK_TEXT_2));
}

static void bar_draw(lv_event_t *e)
{
    lv_area_t a;
    lv_obj_get_coords(lv_event_get_current_target(e), &a);
    sound_bar(lv_event_get_layer(e), a.x1, a.y1, BAR_W, BAR_H, H.lb.level, H.lb.bar,
              SOUND_TK(H.lb.lit_off ? UI_TK_OFF : UI_TK_ACCENT), SOUND_TK(UI_TK_TRACK));
}

static void value_draw(lv_event_t *e)
{
    lv_area_t a;
    lv_obj_get_coords(lv_event_get_current_target(e), &a);
    const bool mono = strcmp(H.lb.value, "MUTED") == 0;
    const bool dash = !H.lb.bar && !mono;
    if (mono)
        sound_text(lv_event_get_layer(e), H.lb.value, UI_TYPE_MONO_S, SOUND_TK(UI_TK_MUTED), a.x1,
                   a.y1 + (V_H - UI_TYPE_LINE_MONO_S) / 2, V_W, LV_TEXT_ALIGN_RIGHT);
    else
        sound_text(lv_event_get_layer(e), H.lb.value, UI_TYPE_NUM_M, SOUND_TK(dash ? UI_TK_MUTED : UI_TK_TEXT), a.x1,
                   a.y1, V_W, LV_TEXT_ALIGN_RIGHT);
}

static lv_obj_t *part(int x, int y, int w, int h, lv_event_cb_t draw)
{
    lv_obj_t *o = ui_box(H.box);
    lv_obj_set_pos(o, x - UI_SIZE_HAIRLINE, y - UI_SIZE_HAIRLINE); /* (inside the box's 1 px rim) */
    lv_obj_set_size(o, w, h);
    lv_obj_add_event_cb(o, draw, LV_EVENT_DRAW_MAIN, NULL);
    return o;
}

static void hud_hide(void)
{
    if (!H.shown) return;
    H.shown = false;
    lv_obj_add_flag(H.box, LV_OBJ_FLAG_HIDDEN); /* leaves in one frame: the page underneath redraws */
    sound_ui_diag_flush();
}

/* A toast is about to show in the shared box (settings-device calls this first, LVGL task). */
static void toast_hook(void)
{
    sound_core_lb_leave();
    hud_hide();
}

static void hud_tick(lv_timer_t *t)
{
    (void)t;
    sound_view_t v;
    sound_core_view(&v);
    const power_state_t ps = power_core_state();
    const bool want = v.lb_on && (int32_t)(v.lb_until - now_ms()) > 0 && v.applied && v.st.on &&
                      (ps == POWER_ON || ps == POWER_DIM);
    if (!want) {
        hud_hide();
        sound_ui_diag_flush();
        return;
    }
    if (!H.shown) {
        sd_toast_dismiss();                    /* one of them at a time in the box */
        H.lb = v.lb;
        H.gen = v.lb_gen;
        snprintf(H.value_text, sizeof H.value_text, "%s", v.lb.value);
        H.shown = true;
        lv_obj_remove_flag(H.box, LV_OBJ_FLAG_HIDDEN);   /* appears in one frame */
        lv_obj_invalidate(H.box);
        ui_chrome_set_hidden(true);
    } else if (v.lb_gen != H.gen) {            /* updated in place: only what changed */
        if (strcmp(v.lb.glyph, H.lb.glyph) != 0 || v.lb.lit_off != H.lb.lit_off) lv_obj_invalidate(H.glyph);
        if (v.lb.level != H.lb.level || v.lb.bar != H.lb.bar || v.lb.lit_off != H.lb.lit_off) lv_obj_invalidate(H.bar);
        if (strcmp(v.lb.value, H.lb.value) != 0) lv_obj_invalidate(H.value);
        H.lb = v.lb;
        H.gen = v.lb_gen;
        snprintf(H.value_text, sizeof H.value_text, "%s", v.lb.value);
    }
    sound_ui_diag_flush();
}

/* Built before the toast (settings-device, M80_PHASE_UI 800) and protect's overlays (900): both stay above it on
 * lv_layer_top(). */
static void sound_hud_init(m80_link_t *link)
{
    (void)link;
    H.box = ui_box(lv_layer_top());
    lv_obj_set_pos(H.box, HUD_X, HUD_Y);
    lv_obj_set_size(H.box, HUD_W, HUD_H);
    lv_obj_add_style(H.box, ui_style_bg(UI_TK_SURFACE_2), 0);
    lv_obj_add_style(H.box, ui_style_border(UI_TK_LINE), 0);
    lv_obj_set_style_border_width(H.box, UI_SIZE_HAIRLINE, 0);
    lv_obj_set_style_radius(H.box, ui_radius(UI_RADIUS_CONTROL), 0);
    lv_obj_remove_flag(H.box, LV_OBJ_FLAG_CLICKABLE); /* never takes touches */
    H.lb.glyph = "volu";
    H.glyph = part(G_X, G_Y, G_S, G_S, glyph_draw);
    H.bar = part(BAR_X, BAR_Y, BAR_W, BAR_H, bar_draw);
    H.value = part(V_X, V_Y, V_W, V_H, value_draw);
    lv_obj_add_flag(H.box, LV_OBJ_FLAG_HIDDEN);
    sd_toast_set_show_hook(toast_hook);
    lv_timer_create(hud_tick, 50, NULL);
}
M80_INIT(sound_hud, M80_PHASE_UI, 790, sound_hud_init);

/* A theme change: the box's corners are a local style (radius.control). */
static void sound_hud_restyle(const ui_theme_t *t)
{
    (void)t;
    if (H.box) lv_obj_set_style_radius(H.box, ui_radius(UI_RADIUS_CONTROL), 0);
}
UI_ON_THEME(sound_hud_restyle, 1000, sound_hud_restyle);
