/*
 * Screen protection, device side (protect.h): overlays on lv_layer_top(), one LVGL timer for pixel shift, chrome
 * auto-hide, the static watchdog and the ambient clock. Everything LVGL runs on the LVGL task; the setters other
 * tasks call only store values the timer picks up.
 */
#include <stdio.h>
#include <string.h>
#include <time.h>
#include "protect.h"
#include "appstate.h"
#include "clock.h"
#include "board.h"
#include "m80_reg.h"
#include "ui.h"
#include "ui_fonts.h"
#include "ui_tokens.h"
#include "esp_cache.h"
#include "esp_log.h"
#include "esp_timer.h"

static const char *TAG = "protect";

/* set from any task, read by the LVGL timer */
static volatile bool s_pixel_shift = true;
static volatile uint32_t s_static_limit_ms = 600000;
static volatile int s_display = PROTECT_DISPLAY_ON;
static volatile bool s_touched;
static void (*volatile s_wd_cb)(void);
static volatile bool s_refreshing;

/* LVGL task */
static lv_obj_t *s_ambient, *s_ambient_block, *s_ambient_clock;
static lv_obj_t *s_refresh;
static lv_timer_t *s_refresh_timer;
static int s_refresh_phase;
static uint64_t s_last_touch_ms, s_next_sample_ms, s_rebase_at_ms;
static bool s_rebase_pending;
static protect_wd_t s_wd;
static uint8_t s_luma[PROTECT_WD_N];
static protect_info_t s_info; /* published for diagnostics (read racily by design) */

static uint64_t now_ms(void) { return (uint64_t)(esp_timer_get_time() / 1000); }

void protect_set_policy(bool pixel_shift, uint32_t static_limit_s)
{
    s_pixel_shift = pixel_shift;
    s_static_limit_ms = static_limit_s * 1000u;
}

void protect_set_display(int state) { s_display = state; }
void protect_note_touch(void) { s_touched = true; }
void protect_set_watchdog_cb(void (*cb)(void)) { s_wd_cb = cb; }
bool protect_refresh_running(void) { return s_refreshing; }

void protect_info(protect_info_t *out)
{
    *out = s_info;
    out->refreshing = s_refreshing;
}

/* ------------------------------------------------------------------------------------------------ refresh pass */
/* full fills and horizontal / vertical gradients that flip direction: every pixel swings through the grey range
 * several times, in both directions, with moving edges */
static void refresh_phase(int i)
{
    static const struct { uint32_t a, b; lv_grad_dir_t dir; } P[PROTECT_REFRESH_PHASES] = {
        { 0xFFFFFF, 0xFFFFFF, LV_GRAD_DIR_NONE }, { 0x000000, 0x000000, LV_GRAD_DIR_NONE },
        { 0x000000, 0xFFFFFF, LV_GRAD_DIR_HOR },  { 0xFFFFFF, 0x000000, LV_GRAD_DIR_HOR },
        { 0x808080, 0x808080, LV_GRAD_DIR_NONE }, { 0x000000, 0xFFFFFF, LV_GRAD_DIR_VER },
        { 0xFFFFFF, 0x000000, LV_GRAD_DIR_VER },  { 0xFFFFFF, 0xFFFFFF, LV_GRAD_DIR_NONE },
        { 0x404040, 0xC0C0C0, LV_GRAD_DIR_HOR },  { 0xC0C0C0, 0x404040, LV_GRAD_DIR_HOR },
        { 0xFFFFFF, 0xFFFFFF, LV_GRAD_DIR_NONE }, { 0x000000, 0x000000, LV_GRAD_DIR_NONE },
    };
    lv_obj_set_style_bg_color(s_refresh, lv_color_hex(P[i].a), 0);
    lv_obj_set_style_bg_grad_color(s_refresh, lv_color_hex(P[i].b), 0);
    lv_obj_set_style_bg_grad_dir(s_refresh, P[i].dir, 0);
}

static void refresh_step(lv_timer_t *t)
{
    (void)t;
    if (++s_refresh_phase >= PROTECT_REFRESH_PHASES) {
        lv_timer_pause(s_refresh_timer);
        s_refreshing = false;
        ESP_LOGI(TAG, "refresh pass done");
        return;
    }
    refresh_phase(s_refresh_phase);
}

void protect_refresh_start(void)
{
    if (!s_refresh) return;
    s_refresh_phase = 0;
    refresh_phase(0);
    lv_obj_remove_flag(s_refresh, LV_OBJ_FLAG_HIDDEN);
    lv_obj_move_foreground(s_refresh);
    lv_timer_reset(s_refresh_timer);
    lv_timer_resume(s_refresh_timer);
    s_refreshing = true;
    s_info.refresh_passes++;
    ESP_LOGI(TAG, "refresh pass start");
}

void protect_refresh_stop(void)
{
    if (!s_refresh) return;
    lv_timer_pause(s_refresh_timer);
    lv_obj_add_flag(s_refresh, LV_OBJ_FLAG_HIDDEN);
    s_refreshing = false;
}

/* ------------------------------------------------------------------------------------------------ ambient */
/* The block (design/components/keyboard/ambient-clock.md): 208 x 78, the time centred in it in type.clock-s, Geist
 * whatever the theme (ui_font_fixed). The label fills the block and the block clips its invalidation, so a new
 * minute repaints the whole block once and a move repaints the old and the new block. It walks inside the 16 px
 * margins: x 16 to 256, y 16 to 386. The time is the clock's text in the keyboard's 12- or 24-hour form
 * (clock_format_hm, clock_h12: "9:41" or "09:41", no AM or PM; docs/contracts/clock/ CK1); while the clock is not
 * known (clock_state() none) it reads "--:--" in the same colour, role and block (C14, design C-D3; the clock glyph
 * set has the hyphen since pre-commit P6). */
#define AMBIENT_W 208
#define AMBIENT_H UI_TYPE_LINE_CLOCK_S
#define AMBIENT_MARGIN UI_SIZE_MARGIN

static void ambient_font(void)
{
    const ui_type_t role = UI_TYPE_CLOCK_S;
    lv_obj_set_style_text_font(s_ambient_clock, ui_font_fixed(role), 0);
    lv_obj_set_style_text_letter_space(s_ambient_clock, ui_type_info(role)->tracking, 0);
    lv_obj_set_style_pad_top(s_ambient_clock, (AMBIENT_H - ui_type_info(role)->line) / 2, 0); /* centred line */
}

static void ambient_update(uint64_t now)
{
    char text[8];
    if (clock_state() != CLOCK_NONE) {
        time_t t = time(NULL);
        struct tm tm;
        localtime_r(&t, &tm);
        clock_format_hm(text, sizeof text, tm.tm_hour, tm.tm_min, clock_h12());
    } else {
        snprintf(text, sizeof text, "--:--");
    }
    if (strcmp(lv_label_get_text(s_ambient_clock), text) != 0) lv_label_set_text(s_ambient_clock, text);
    int x, y;
    protect_ambient_pos((uint32_t)(now / PROTECT_AMBIENT_STEP_MS), AMBIENT_W + 2 * AMBIENT_MARGIN,
                        AMBIENT_H + 2 * AMBIENT_MARGIN, BOARD_LCD_H_RES, BOARD_LCD_V_RES, &x, &y);
    x += AMBIENT_MARGIN;
    y += AMBIENT_MARGIN;
    if (x != s_info.ambient_x || y != s_info.ambient_y) lv_obj_set_pos(s_ambient_block, x, y);
    s_info.ambient_x = x;
    s_info.ambient_y = y;
    memcpy(s_info.ambient_text, text, sizeof text);
}

void protect_ambient_show(bool show)
{
    if (!s_ambient || show == s_info.ambient) return;
    s_info.ambient = show;
    if (show) {
        ambient_update(now_ms());
        lv_obj_remove_flag(s_ambient, LV_OBJ_FLAG_HIDDEN);
    } else {
        lv_obj_add_flag(s_ambient, LV_OBJ_FLAG_HIDDEN);
    }
    ui_display_set_covered(show); /* nothing under the opaque ambient screen redraws (the Home clock's minute) */
    ESP_LOGI(TAG, "ambient %s", show ? "on" : "off");
}

/* ------------------------------------------------------------------------------------------------ periodic */
static void watchdog_sample(uint64_t now, int display)
{
    const uint16_t *fb = board_display_framebuffer();
    if (!fb) return;
    /* the panel's DMA writes the frame buffer behind the cache */
    esp_cache_msync((void *)fb, (size_t)BOARD_LCD_H_RES * BOARD_LCD_V_RES * 2,
                    ESP_CACHE_MSYNC_FLAG_DIR_M2C | ESP_CACHE_MSYNC_FLAG_TYPE_DATA);
    protect_wd_sample_rgb565(fb, BOARD_LCD_H_RES, BOARD_LCD_V_RES, BOARD_LCD_H_RES, s_luma);
    const bool lit = display == PROTECT_DISPLAY_ON && !s_refreshing && !s_info.ambient;
    if (s_rebase_pending) {
        /* a pixel-shift step: never a "change", never part of one; take the shifted frame as the reference */
        if (now >= s_rebase_at_ms) {
            s_rebase_pending = false;
            if (lit) protect_wd_rebase(&s_wd, s_luma);
        }
        return;
    }
    if (protect_wd_feed(&s_wd, s_luma, lit, now)) {
        s_info.wd_fired++;
        ESP_LOGW(TAG, "static content for %lu s: watchdog", (unsigned long)(s_wd.limit_ms / 1000));
        void (*cb)(void) = s_wd_cb;
        if (cb) cb();
    }
    s_info.wd_permille = s_wd.last_permille;
}

static void tick(lv_timer_t *t)
{
    (void)t;
    const uint64_t now = now_ms();
    const int display = s_display;
    const bool lit_ui = display == PROTECT_DISPLAY_ON || display == PROTECT_DISPLAY_DIM;

    /* pixel shift: follow the orbit while the UI is lit; centred when disabled */
    int dx = 0, dy = 0;
    if (s_pixel_shift) protect_shift_at(now, &dx, &dy);
    if ((lit_ui || !s_pixel_shift) && (dx != s_info.offset_x || dy != s_info.offset_y)) {
        ui_display_set_offset(dx, dy);
        s_info.offset_x = dx;
        s_info.offset_y = dy;
        s_info.shift_steps++;
        s_rebase_pending = true;
        s_rebase_at_ms = now + 700; /* after LVGL has redrawn the moved frame */
    }

    /* touches: chrome back, a new static spell */
    if (s_touched) {
        s_touched = false;
        s_last_touch_ms = now;
        protect_wd_reset(&s_wd, now);
        if (ui_chrome_hidden()) ui_chrome_set_hidden(false);
    }
    if (display == PROTECT_DISPLAY_ON && !ui_chrome_hidden() && now - s_last_touch_ms >= PROTECT_CHROME_HIDE_MS)
        ui_chrome_set_hidden(true);
    s_info.chrome_hidden = ui_chrome_hidden();

    protect_wd_set_limit(&s_wd, s_static_limit_ms);
    if (now >= s_next_sample_ms) {
        s_next_sample_ms = now + PROTECT_WD_SAMPLE_MS;
        watchdog_sample(now, display);
    }
    s_info.wd_static_ms = (uint32_t)(now - s_wd.static_since_ms);

    if (s_info.ambient) ambient_update(now);
}

/* ------------------------------------------------------------------------------------------------ boot */
/* Full-screen overlays on lv_layer_top() (not moved by the pixel shift). Never themed: the ambient screen uses the
 * fixed colours (design/components/keyboard/ambient-clock.md, UI_FIXED_* in ui_tokens.h), the refresh pass its own
 * fixed patterns. */
static lv_obj_t *overlay(void)
{
    lv_obj_t *o = lv_obj_create(lv_layer_top());
    lv_obj_remove_style_all(o);
    lv_obj_set_size(o, LV_PCT(100), LV_PCT(100));
    lv_obj_set_style_bg_opa(o, LV_OPA_COVER, 0);
    lv_obj_set_style_bg_color(o, lv_color_hex(UI_FIXED_BG_RGB888), 0);
    lv_obj_remove_flag(o, LV_OBJ_FLAG_CLICKABLE);
    lv_obj_remove_flag(o, LV_OBJ_FLAG_SCROLLABLE);
    lv_obj_add_flag(o, LV_OBJ_FLAG_HIDDEN);
    return o;
}

static void protect_ui_init(m80_link_t *link)
{
    (void)link;
    const uint64_t now = now_ms();
    s_ambient = overlay();
    s_ambient_block = lv_obj_create(s_ambient);
    lv_obj_remove_style_all(s_ambient_block);           /* transparent, clips its children */
    lv_obj_remove_flag(s_ambient_block, LV_OBJ_FLAG_CLICKABLE);
    lv_obj_remove_flag(s_ambient_block, LV_OBJ_FLAG_SCROLLABLE);
    lv_obj_set_size(s_ambient_block, AMBIENT_W, AMBIENT_H);
    s_ambient_clock = lv_label_create(s_ambient_block);
    lv_obj_set_size(s_ambient_clock, AMBIENT_W, AMBIENT_H);
    lv_obj_set_style_text_align(s_ambient_clock, LV_TEXT_ALIGN_CENTER, 0);
    lv_label_set_long_mode(s_ambient_clock, LV_LABEL_LONG_CLIP);
    lv_obj_set_style_text_color(s_ambient_clock, lv_color_hex(UI_FIXED_AMBIENT_CLOCK_RGB888), 0);
    ambient_font();
    lv_label_set_text(s_ambient_clock, "--:--");
    s_info.ambient_x = s_info.ambient_y = -1;
    s_refresh = overlay(); /* above the ambient screen */
    s_refresh_timer = lv_timer_create(refresh_step, PROTECT_REFRESH_PHASE_MS, NULL);
    lv_timer_pause(s_refresh_timer);
    protect_wd_init(&s_wd, s_static_limit_ms, now);
    s_last_touch_ms = now;
    s_next_sample_ms = now + PROTECT_WD_SAMPLE_MS;
    lv_timer_create(tick, 250, NULL);
    ESP_LOGI(TAG, "pixel shift %s, static limit %lu s", s_pixel_shift ? "on" : "off",
             (unsigned long)(s_static_limit_ms / 1000));
}
M80_INIT(protect_ui_init, M80_PHASE_UI, 900, protect_ui_init);
