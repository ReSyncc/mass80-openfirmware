/*
 * The start-up screen, LVGL side (design/screens/keyboard/boot.md, design/components/keyboard/boot-ring.md).
 *
 * One full-screen container on lv_layer_sys() -- above the pager, the dock and every overlay on lv_layer_top(), not
 * moved by the pixel shift -- with the twelve ring segments and four labels, drawn from the stored built-in theme's
 * colours and radius set (never the theme seam's table, never the fixed colours of safe mode) and the compiled-in
 * Geist Mono roles (ui_font_fixed: constants, usable before ui_init). Every style is set here explicitly: the objects
 * are created before ui_init(), under LVGL's default theme, and its styles are removed.
 *
 * An LVGL timer applies the core's view (boot_core.h) every TICK_MS: only what changed is restyled, so a pulse step is
 * one segment (1,024 px), a stage line 448 x 20 px, and a change is drawn at once (lv_refr_now) rather than at LVGL's
 * next refresh period. The first draw, the restart look and the cut to Home are full repaints, rendered the same way
 * and waited for until the last strip is in the frame buffer.
 *
 * While the start-up screen covers the UI, the pager and the dock are hidden (ui_display_set_covered), so nothing
 * under it redraws; ui_init() and M80_PHASE_UI run with invalidation off (boot_screen_cover), so building the UI does
 * not repaint the start-up screen either. The cut deletes the container and uncovers the UI: one full repaint.
 */
#include <ctype.h>
#include <inttypes.h>
#include <stdio.h>
#include <string.h>
#include "boot.h"
#include "boot_internal.h"
#include "ui.h"
#include "ui_fonts.h"
#include "esp_app_desc.h"
#include "esp_log.h"
#include "esp_lvgl_port.h"
#include "esp_rom_sys.h"
#include "freertos/FreeRTOS.h"
#include "freertos/task.h"
#include "display/lv_display_private.h" /* lv_display_t.flushing: LVGL 9.2 has no getter for "the last flush is done" */

static const char *TAG = "boot";

#define TICK_MS        20     /* view refresh while the start-up screen shows */
#define FLUSH_WAIT_MS  50     /* the last strip's 2D-DMA copy into the frame buffer takes well under 1 ms */
#define KICK_LOCK_MS   100    /* a restart never waits longer than this for the LVGL lock */

volatile bool boot_restart_drawn;
volatile bool boot_home_drawn;

static lv_display_t *s_disp;
static lv_timer_t *s_timer;
static TaskHandle_t s_lvgl_task;
static const ui_builtin_theme_t *s_theme;
static lv_obj_t *s_root;
static lv_obj_t *s_seg[BOOT_SEGMENTS];
static lv_obj_t *s_wordmark, *s_line, *s_line2, *s_version;
static uint8_t s_seg_kind[BOOT_SEGMENTS];   /* what each segment shows now */
static boot_view_t s_applied;               /* the labels' state now */
static bool s_fresh;                        /* nothing applied yet */
static bool s_covering;                     /* ui_init() under the start-up screen */
static char s_version_text[40];

static lv_color_t tk(ui_token_t t) { return lv_color_hex(s_theme->rgb888[t]); }

/* Render everything invalid now and wait until it is in the frame buffer. LVGL lock held. */
static void flush_now(void)
{
    lv_refr_now(s_disp);
    const uint32_t t0 = boot_now_ms();
    while (s_disp->flushing && boot_now_ms() - t0 < FLUSH_WAIT_MS) esp_rom_delay_us(100);
}

/* A one-line label of a Geist Mono role, never wrapped: full width (its line box of 448 px at x 16) with its run
 * centred, or sized to its run and centred on x 240. LVGL leaves out the tracking after the last glyph, so a centred
 * run is centred on its ink. Each label sits in a box of exactly that area, which clips it: LVGL redraws a label
 * with font_h / 4 px around it (for overhanging glyphs, which Geist Mono has none of), and the box keeps a change of
 * the label to the repaint area of the design's budget. */
static lv_obj_t *text(ui_type_t role, int32_t tracking, uint32_t rgb, int32_t y, bool full_width, const char *s)
{
    lv_obj_t *box = lv_obj_create(s_root);
    lv_obj_remove_style_all(box);                   /* (no LV_OBJ_FLAG_OVERFLOW_VISIBLE: children are clipped) */
    lv_obj_remove_flag(box, LV_OBJ_FLAG_CLICKABLE);
    lv_obj_remove_flag(box, LV_OBJ_FLAG_SCROLLABLE);
    lv_obj_t *l = lv_label_create(box);
    lv_obj_remove_style_all(l);
    lv_obj_set_style_text_font(l, ui_font_fixed(role), 0);
    lv_obj_set_style_text_letter_space(l, tracking, 0);
    lv_obj_set_style_text_color(l, lv_color_hex(rgb), 0);
    lv_label_set_long_mode(l, LV_LABEL_LONG_CLIP);
    lv_label_set_text(l, s);
    if (full_width) {
        lv_obj_set_pos(box, BOOT_TEXT_X, y);
        lv_obj_set_size(box, BOOT_TEXT_W, ui_type_info(role)->line);
        lv_obj_set_width(l, BOOT_TEXT_W);
        lv_obj_set_style_text_align(l, LV_TEXT_ALIGN_CENTER, 0);
    } else {
        lv_obj_set_size(box, LV_SIZE_CONTENT, LV_SIZE_CONTENT);
        lv_obj_align(box, LV_ALIGN_TOP_MID, 0, y);
    }
    return l;
}

static void build(void)
{
    s_root = lv_obj_create(lv_layer_sys());
    lv_obj_remove_style_all(s_root);
    lv_obj_remove_flag(s_root, LV_OBJ_FLAG_SCROLLABLE);   /* (stays clickable: a press lands here and does nothing) */
    lv_obj_set_pos(s_root, 0, 0);
    lv_obj_set_size(s_root, UI_SIZE_CANVAS, UI_SIZE_CANVAS);
    lv_obj_set_style_bg_color(s_root, tk(UI_TK_BG), 0);
    lv_obj_set_style_bg_opa(s_root, LV_OPA_COVER, 0);

    const uint8_t radius = boot_badge_radius(s_theme);
    for (int i = 0; i < BOOT_SEGMENTS; i++) {
        int x, y;
        boot_segment_xy(i, &x, &y);
        lv_obj_t *o = lv_obj_create(s_root);
        lv_obj_remove_style_all(o);
        lv_obj_remove_flag(o, LV_OBJ_FLAG_CLICKABLE);
        lv_obj_remove_flag(o, LV_OBJ_FLAG_SCROLLABLE);
        lv_obj_set_pos(o, x, y);
        lv_obj_set_size(o, UI_SIZE_BOOT_SEGMENT, UI_SIZE_BOOT_SEGMENT);
        lv_obj_set_style_radius(o, radius, 0);
        lv_obj_set_style_bg_opa(o, LV_OPA_COVER, 0);
        lv_obj_set_style_bg_color(o, tk(UI_TK_TRACK), 0);
        s_seg[i] = o;
        s_seg_kind[i] = BOOT_SEG_UNLIT;
    }
    const int32_t tr = ui_type_info(UI_TYPE_MONO_S)->tracking;
    s_wordmark = text(UI_TYPE_MONO_M, BOOT_WORDMARK_TRACKING, s_theme->rgb888[UI_TK_TEXT], BOOT_WORDMARK_Y, false,
                      BOOT_WORDMARK);
    s_line = text(UI_TYPE_MONO_S, tr, s_theme->rgb888[UI_TK_MUTED], BOOT_LINE_Y, true, "");
    s_line2 = text(UI_TYPE_MONO_S, tr, s_theme->rgb888[UI_TK_OFF], BOOT_LINE2_Y, true, BOOT_LONG_HINT);
    s_version = text(UI_TYPE_MONO_S, tr, s_theme->rgb888[UI_TK_OFF], BOOT_VERSION_Y, true, s_version_text);
    lv_obj_add_flag(s_line, LV_OBJ_FLAG_HIDDEN);
    lv_obj_add_flag(s_line2, LV_OBJ_FLAG_HIDDEN);
    memset(&s_applied, 0, sizeof s_applied);
    s_applied.version = true;
    s_fresh = true;
}

static void show(lv_obj_t *o, bool on)
{
    if (on) lv_obj_remove_flag(o, LV_OBJ_FLAG_HIDDEN);
    else lv_obj_add_flag(o, LV_OBJ_FLAG_HIDDEN);
}

/* Restyle what differs from what is shown (each change invalidates that object's area only). True if anything did. */
static bool apply(const boot_view_t *v)
{
    static const ui_token_t SEG_TK[] = {UI_TK_TRACK, UI_TK_OFF, UI_TK_ACCENT, UI_TK_MUTED}; /* by boot_seg_t */
    bool changed = s_fresh;
    for (int i = 0; i < BOOT_SEGMENTS; i++) {
        if (v->seg[i] == s_seg_kind[i] || v->seg[i] > BOOT_SEG_TRAVEL) continue;
        lv_obj_set_style_bg_color(s_seg[i], tk(SEG_TK[v->seg[i]]), 0);
        s_seg_kind[i] = v->seg[i];
        changed = true;
    }
    if (s_fresh || v->wordmark_off != s_applied.wordmark_off) {
        lv_obj_set_style_text_color(s_wordmark, tk(v->wordmark_off ? UI_TK_OFF : UI_TK_TEXT), 0);
        changed = true;
    }
    if (s_fresh || strcmp(v->line, s_applied.line) != 0) {
        if (v->line[0]) lv_label_set_text(s_line, v->line);
        show(s_line, v->line[0] != 0);
        changed = true;
    }
    if (s_fresh || v->second_line != s_applied.second_line) {
        show(s_line2, v->second_line);
        changed = true;
    }
    if (s_fresh || v->version != s_applied.version) {
        show(s_version, v->version);
        changed = true;
    }
    s_applied = *v;
    s_fresh = false;
    return changed;
}

/* The cut: the start-up screen goes, the UI under it comes back -- one full repaint, no fade, no slide. */
static void handover(void)
{
    lv_obj_delete(s_root);
    s_root = NULL;
    ui_display_set_covered(false);
    lv_obj_invalidate(lv_screen_active());          /* the whole screen, once */
    /* a finger still down from the start-up screen must not press what is under it on Home */
    for (lv_indev_t *i = lv_indev_get_next(NULL); i; i = lv_indev_get_next(i)) lv_indev_wait_release(i);
    const uint32_t now = boot_now_ms();
    boot_lock();
    boot_core_home(now);
    boot_times_t t;
    boot_core_times(&t);
    boot_unlock();
    flush_now();
    boot_home_drawn = true;
    ESP_LOGI(TAG, "cut to Home at %" PRIu32 " ms (start-up screen lit for %" PRIu32 " ms, %" PRIu32
             " ms after the last stage)", now, now - t.lit_ms, now - t.finished_ms);
}

/* The restart look: the start-up screen again (rebuilt if Home was showing) with no waiting segment and the restart
 * line, on the panel before the caller resets. LVGL lock held. */
static void restart_look(const boot_view_t *v)
{
    if (!s_root) {
        s_theme = boot_theme_read();               /* the stored theme now (a pick may have changed it) */
        build();
        ui_display_set_covered(true);              /* nothing under it redraws until the reset */
    }
    apply(v);
    if (!boot_restart_drawn) {
        if (!ui_display_paused()) flush_now();      /* (display asleep: nothing to draw, and no reason to wait) */
        boot_restart_drawn = true;
        ESP_LOGW(TAG, "restart look: %s", v->line);
    }
}

static void tick(lv_timer_t *t)
{
    if (!s_lvgl_task) s_lvgl_task = xTaskGetCurrentTaskHandle();
    boot_view_t v;
    boot_view_now(&v);
    if (v.look == BOOT_LOOK_RESTART) {
        restart_look(&v);
        lv_timer_pause(t);
        return;
    }
    if (v.look == BOOT_LOOK_HOME || !s_root) {
        lv_timer_pause(t);
        return;
    }
    const bool changed = apply(&v);
    if (v.handover) {
        handover();
        lv_timer_pause(t);
        return;
    }
    /* draw it now rather than at LVGL's next refresh period (up to 33 ms on): a step of the ring is on the panel
     * within a tick of the change it shows */
    if (changed) lv_refr_now(s_disp);
    uint32_t period = TICK_MS;
    if (v.look == BOOT_LOOK_DONE) {                 /* wake up at the moment of the cut */
        boot_times_t bt;
        boot_lock();
        boot_core_times(&bt);
        const uint32_t now = boot_now_ms();
        boot_unlock();
        uint32_t at = bt.finished_ms + UI_MOTION_BOOT_HOLD_MS;
        if (bt.lit_ms + UI_MOTION_BOOT_MIN_MS > at) at = bt.lit_ms + UI_MOTION_BOOT_MIN_MS;
        if (at > now && at - now < period) period = at - now;
    }
    lv_timer_set_period(t, period ? period : 1);
}

/* ------------------------------------------------------------------------------------------------ main.c */
static void warn_name(void *ctx, const boot_stage_t *s)
{
    (void)ctx;
    ESP_LOGE(TAG, "start-up stage %s: name missing or longer than %d characters", s->id, BOOT_STAGE_NAME_MAX);
}

void boot_screen_show(lv_display_t *disp)
{
    if (!disp || s_disp) return;
    boot_core_check(warn_name, NULL);
    snprintf(s_version_text, sizeof s_version_text, "M80FW %s", esp_app_get_description()->version);
    for (char *c = s_version_text; *c; c++) *c = (char)toupper((unsigned char)*c);
    s_theme = boot_theme_read();                   /* NVS, before the SD card */
    if (!lvgl_port_lock(0)) return;
    s_disp = disp;
    build();
    boot_view_t v;
    boot_lock();
    const uint32_t now = boot_now_ms();
    boot_core_shown(now);
    boot_core_view(now, &v);
    boot_unlock();
    apply(&v);
    flush_now();                                    /* in the frame buffer before the backlight turns on */
    s_timer = lv_timer_create(tick, TICK_MS, NULL);
    lvgl_port_unlock();
    boot_screen_poke();                             /* (the LVGL task may be asleep for up to 500 ms) */
    ESP_LOGI(TAG, "start-up screen drawn at %" PRIu32 " ms", now);
}

void boot_screen_lit(void)
{
    if (!s_disp) return;
    boot_lock();
    const uint32_t now = boot_now_ms();
    boot_core_lit(now);
    boot_unlock();
    ESP_LOGI(TAG, "backlight on at %" PRIu32 " ms", now);
}

void boot_screen_cover(bool begin)
{
    if (!s_disp || !s_root || begin == s_covering) return;
    s_covering = begin;
    if (begin) {
        lv_display_enable_invalidation(s_disp, false);
    } else {
        ui_display_set_covered(true);               /* hidden: not drawn (or invalidated) until the cut */
        lv_display_enable_invalidation(s_disp, true);
    }
}

/* ------------------------------------------------------------------------------------------------ boot_esp.c */
bool boot_screen_is_up(void) { return s_timer != NULL; }

void boot_screen_poke(void)
{
    if (s_timer) lvgl_port_task_wake(LVGL_PORT_EVENT_USER, NULL);
}

bool boot_screen_on_lvgl_task(void) { return s_lvgl_task && xTaskGetCurrentTaskHandle() == s_lvgl_task; }

void boot_screen_kick(void)
{
    if (!s_timer || !lvgl_port_lock(KICK_LOCK_MS)) return; /* a busy or stuck LVGL task: the reset goes on anyway */
    lv_timer_resume(s_timer);
    lv_timer_set_period(s_timer, TICK_MS);
    lv_timer_ready(s_timer);
    lvgl_port_unlock();
    boot_screen_poke();
}

void boot_screen_restart_here(void)
{
    boot_view_t v;
    boot_view_now(&v);
    restart_look(&v);
    if (s_timer) lv_timer_pause(s_timer);
}
