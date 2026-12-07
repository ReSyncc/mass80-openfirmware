/*
 * The stats strip (docs/contracts/home/README.md "Stats strip"; design/components/keyboard/stats-strip.md,
 * hue-square.md): a strip widget of kind "stats", registered by home-fw itself, 84 high whenever its entry is usable
 * (a map with a keys array). Three columns at panel x 16, 154, 293; per column an 8 x 8 hue square at y 18, the label
 * (type.mono-s) at x + 16, y 12 and the value (type.num-m) at y 36. A column naming no strip id is empty.
 *
 * Values come from the last STATS (appstate), formatted by home_strip_value() (home_core.c). A value the sample lacks
 * is "—" in muted; every value turns muted once no STATS arrived for the stale time -- 3 x the stats layout's
 * interval_ms, never less than 3 s (stats_layout_interval_ms(), the Stats screen's rule) -- and returns with the next.
 * Each value sits in its own clipping box (65 x 36: the widest four characters, "100%", ink from x + 1 to x + 66), so a
 * change repaints that box only, at most once per STATS.
 *
 * Instances: one per panel the strip is built in (Home's strips and dbg.home's test frame); an instance ends when its
 * panel is deleted (an LV_EVENT_DELETE on its root), so release() has nothing to do. refresh() updates every instance.
 * Home's strips publish their values as dbg.ui "strip1".."strip3": the three columns joined by "|" (an empty column
 * is "").
 */
#include <stdio.h>
#include <string.h>
#include "appstate.h"
#include "esp_timer.h"
#include "home_internal.h"
#include "stats_layout.h"
#include "ui_screen.h"

#define STRIPS_MAX 6                /* Home's three, the test frame's, room to spare */
#define COL_X(k) (16 + (k) * 416 / 3)
#define SQ_Y 18
#define LABEL_DX 16
#define LABEL_Y 12
#define VALUE_Y 36
#define VALUE_W 65                  /* the value box: column x + 1 .. x + 66 */

typedef struct {
    lv_obj_t *root;                 /* NULL: free */
    int cols[HOME_STRIP_COLS];
    bool on_image;
    int slot;                       /* dbg.ui "strip<slot>"; 0: none */
    lv_obj_t *value[HOME_STRIP_COLS];
    home_ink_t ink[HOME_STRIP_COLS];
    char shown[HOME_STRIP_COLS][HOME_STRIP_TEXT];
    char published[48];
} strip_t;

static strip_t S[STRIPS_MAX];
static m80_stats_t s_stats;
static uint32_t s_gen;              /* the sample's generation (0: nothing received yet) */
static int64_t s_rx_us;             /* when it arrived */

/* the on-image hue of hue index h (image-background.md: the fixed hues; the theme's are not used on an image) */
static const uint32_t IMAGE_HUE[UI_HUE_COUNT] = {
    UI_IMAGE_TEXT_2_RGB888,  UI_IMAGE_HUE_RED_RGB888,  UI_IMAGE_HUE_ORANGE_RGB888, UI_IMAGE_HUE_YELLOW_RGB888,
    UI_IMAGE_HUE_GREEN_RGB888, UI_IMAGE_HUE_TEAL_RGB888, UI_IMAGE_HUE_BLUE_RGB888,  UI_IMAGE_HUE_PURPLE_RGB888,
    UI_IMAGE_HUE_PINK_RGB888,
};

void home_strip_observe(void)
{
    m80_stats_t s;
    const uint32_t gen = appstate_get_stats(&s);
    if (gen == s_gen) return;
    s_gen = gen;
    s_stats = s;
    s_rx_us = esp_timer_get_time();
}

static void on_root_delete(lv_event_t *e)
{
    strip_t *x = lv_event_get_user_data(e);
    memset(x, 0, sizeof *x);
}

static void update(strip_t *x)
{
    const int64_t age_ms = (esp_timer_get_time() - s_rx_us) / 1000;
    const bool stale = !s_gen || age_ms >= (int64_t)home_strip_stale_ms(stats_layout_interval_ms());
    char pub[48] = "";
    for (int k = 0; k < HOME_STRIP_COLS; k++) {
        char v[HOME_STRIP_TEXT] = "";
        if (x->cols[k] >= 0) {
            const bool present = home_strip_value(x->cols[k], s_gen ? &s_stats : NULL, v, sizeof v);
            const bool muted = stale || !present;
            home_ink_set(&x->ink[k], muted ? UI_TK_MUTED : UI_TK_TEXT, x->on_image,
                         muted ? UI_IMAGE_MUTED_RGB888 : UI_IMAGE_TEXT_RGB888);
            if (strcmp(v, x->shown[k]) != 0) {
                lv_label_set_text(x->value[k], v);
                snprintf(x->shown[k], sizeof x->shown[k], "%s", v);
            }
        }
        snprintf(pub + strlen(pub), sizeof pub - strlen(pub), "%s%s", k ? "|" : "", v);
    }
    if (x->slot && strcmp(pub, x->published) != 0) {
        char key[24];
        snprintf(key, sizeof key, "strip%d", x->slot);
        appstate_set_ui_text(key, pub);
        snprintf(x->published, sizeof x->published, "%s", pub);
    }
}

static int strip_height(void *ctx, const uint8_t *entry, size_t len)
{
    (void)ctx;
    int cols[HOME_STRIP_COLS];
    return home_strip_cols(entry, len, cols) ? HOME_STRIP_H : 0;
}

static void strip_build(void *ctx, lv_obj_t *panel, const uint8_t *entry, size_t len, const home_look_t *look)
{
    (void)ctx;
    strip_t *x = NULL;
    for (int i = 0; i < STRIPS_MAX && !x; i++)
        if (!S[i].root) x = &S[i];
    if (!x) return;
    memset(x, 0, sizeof *x);
    home_strip_cols(entry, len, x->cols);
    x->on_image = look->on_image;
    x->root = ui_box(panel);
    lv_obj_set_size(x->root, HOME_PANEL_W, HOME_STRIP_H);
    lv_obj_add_event_cb(x->root, on_root_delete, LV_EVENT_DELETE, x);
    for (int k = 0; k < HOME_STRIP_COLS; k++) {
        const home_stat_info_t *info = home_stat_info(x->cols[k]);
        if (!info) continue;                                    /* an empty column: no square, label or value */
        const int cx = COL_X(k);
        lv_obj_t *sq = ui_box(x->root);
        lv_obj_set_pos(sq, cx, SQ_Y);
        lv_obj_set_size(sq, 8, 8);
        if (look->on_image) {
            lv_obj_set_style_bg_color(sq, lv_color_hex(IMAGE_HUE[info->hue]), 0);
            lv_obj_set_style_bg_opa(sq, LV_OPA_COVER, 0);
        } else {
            lv_obj_add_style(sq, ui_style_bg((ui_token_t)(UI_TK_HUE_FIRST + (info->hue - 1) * UI_TK_HUE_STRIDE)), 0);
        }
        lv_obj_t *label = ui_label(x->root, ui_font(UI_TYPE_MONO_S), UI_TK_MUTED, info->label);
        lv_obj_set_pos(label, cx + LABEL_DX, LABEL_Y);
        if (look->on_image) lv_obj_set_style_text_color(label, lv_color_hex(UI_IMAGE_MUTED_RGB888), 0);
        lv_obj_t *box = ui_box(x->root);                        /* clips the value's repaint to its own box */
        lv_obj_set_pos(box, cx + 1, VALUE_Y);
        lv_obj_set_size(box, VALUE_W, UI_TYPE_LINE_NUM_M);
        x->value[k] = ui_label(box, ui_font(UI_TYPE_NUM_M), UI_TK_TEXT, "");
        lv_obj_set_pos(x->value[k], -1, 0);
        home_ink_init(&x->ink[k], x->value[k], UI_TK_TEXT);
    }
    update(x);
}

static void strip_refresh(void *ctx, const home_look_t *look)
{
    (void)ctx, (void)look;
    home_strip_observe();
    for (int i = 0; i < STRIPS_MAX; i++)
        if (S[i].root) update(&S[i]);
}

void home_strip_set_slot(lv_obj_t *panel, int slot)
{
    for (int i = 0; i < STRIPS_MAX; i++) {
        if (S[i].root && lv_obj_get_parent(S[i].root) == panel) {
            S[i].slot = slot;
            S[i].published[0] = '\x01'; /* publish at the next update, whatever it shows */
            update(&S[i]);
        }
    }
}

HOME_WIDGET(stats_strip, .kind = "stats", .height = strip_height, .build = strip_build, .refresh = strip_refresh);
