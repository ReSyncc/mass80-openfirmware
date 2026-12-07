/*
 * power's rows on the keyboard's Settings page (docs/contracts/settings-device/README.md "The Settings page",
 * design/screens/keyboard/settings.md; docs/contracts/power/README.md "Follow-up lanes" item 4), drawn by the
 * settings-device page through the SD_ROW seam (sd_rows.h):
 *   Sleep now       main 200   button "Sleep"                     a keyboard sleep override
 *   Keep awake      main 300   switch, "FOR 1 HOUR"              on = a keyboard awake of 3600 s, off = "none"; its
 *                                                                 level reads whether an awake of either origin is
 *                                                                 running, so it turns off by itself at the end
 *   Clear ghosting  about 500  action "Run", "TAKES 2 SECONDS"    one refresh pass (the actuator runs
 *                                                                 protect_refresh_start under the LVGL lock and
 *                                                                 removes the overlay after it); disabled while a
 *                                                                 pass runs
 *   Screen off      keyboard 300  link, "WITHOUT A COMPUTER",     power.unlinked_off_s ("30 MIN", "NEVER", "10 MIN"),
 *                                 moon, purple                    its sub-page: the five Choice rows of
 *                                                                 SD_PAGE_SCREEN_OFF and the caption
 *                                                                 (docs/contracts/clock/ "Settings (C11)", C-D2)
 * The overrides and their report are power_core_keyboard_override / power_kb.c; the Screen off pick is
 * power_core_keyboard_unlinked_off.
 *
 * A tap reaches a row through the page's touch path (power's touch hook first: a tap while not ON only wakes).
 * Tested on the real page: tests/test_m80fw_power_contact.py.
 *
 * LVGL task (or the LVGL lock held).
 */
#include <stdint.h>
#include <string.h>
#include "power_core.h"
#include "power_kb.h"
#include "power_unlinked.h"
#include "sd_rows.h"
#include "ui_screen.h"
#include "ui_tokens.h"

#define KEEP_AWAKE_S 3600u

static void sleep_now_press(void *ctx)
{
    (void)ctx;
    power_core_keyboard_override(POWER_OVR_SLEEP, 0);
}

static int keep_awake_level(void *ctx)
{
    (void)ctx;
    return power_core_ovr(NULL) == POWER_OVR_AWAKE;
}

static void keep_awake_set(void *ctx, int level, bool released)
{
    (void)ctx;
    if (!released) return;
    power_core_keyboard_override(level ? POWER_OVR_AWAKE : POWER_OVR_NONE, level ? KEEP_AWAKE_S : 0);
}

static bool clear_ghosting_enabled(void *ctx)
{
    (void)ctx;
    return !power_refresh_busy();
}

static void clear_ghosting_press(void *ctx)
{
    (void)ctx;
    power_refresh_request();
}

SD_ROW(sleep_now, .page = SD_PAGE_MAIN, .order = 200, .kind = SD_ROW_BUTTON, .label = "Sleep now", .glyph = "moon",
       .hue = UI_HUE_PURPLE, .button = "Sleep", .on_press = sleep_now_press);
SD_ROW(keep_awake, .page = SD_PAGE_MAIN, .order = 300, .kind = SD_ROW_SWITCH, .label = "Keep awake",
       .caption = "FOR 1 HOUR", .glyph = "awake", .hue = UI_HUE_ORANGE, .level = keep_awake_level,
       .on_level = keep_awake_set);
SD_ROW(clear_ghosting, .page = SD_PAGE_ABOUT, .order = 500, .kind = SD_ROW_ACTION, .label = "Clear ghosting",
       .caption = "TAKES 2 SECONDS", .glyph = "ghosting", .hue = UI_HUE_TEAL, .button = "Run",
       .enabled = clear_ghosting_enabled, .on_press = clear_ghosting_press);

/* ------------------------------------------------------------------------------------------------ Screen off */
/* Settings -> Keyboard -> Screen off (docs/contracts/clock/ "Settings (C11)", amended 2026-11-15; design/screens/
 * keyboard/settings.md "Keyboard (sub-page)", "Screen off (sub-page)"): the Keyboard page's row (300, after 24-hour
 * time, before About) with power.unlinked_off_s as its value, and its sub-page -- the five Choice rows (SD_ROW_CHOICE)
 * and, under them at y 424, the caption, which follows the value while the page is open (a computer may set it). */
#define SO_LIST_Y 48                                     /* a list sub-page: rows from y 48, like About and Keyboard */
#define SO_CAPTION_Y (424 - SO_LIST_Y)                   /* the caption at screen y 424, h 20 */

static char s_caption[64];                               /* the caption shown (LVGL task writes; dbg.power reads) */

const char *power_rows_caption(void) { return s_caption; }

static void unlinked_value(void *ctx, char *buf, size_t n)
{
    (void)ctx;
    power_unlinked_text(buf, n, power_core_unlinked_off());
}

static void caption_poll(lv_timer_t *t)
{
    lv_obj_t *label = lv_timer_get_user_data(t);
    char text[sizeof s_caption];
    power_unlinked_caption(text, sizeof text, power_core_unlinked_off());
    if (strcmp(text, s_caption) != 0) {
        memcpy(s_caption, text, sizeof s_caption);
        lv_label_set_text(label, text);
    }
}

static void caption_deleted(lv_event_t *e)
{
    lv_timer_delete((lv_timer_t *)lv_event_get_user_data(e));
    s_caption[0] = 0;
}

static void screen_off_fill(void *ctx, lv_obj_t *body)
{
    (void)ctx;
    lv_obj_set_pos(body, UI_SIZE_MARGIN, SO_LIST_Y);
    lv_obj_set_size(body, UI_SIZE_CANVAS - 2 * UI_SIZE_MARGIN, UI_SIZE_CANVAS - SO_LIST_Y - UI_SIZE_MARGIN);
    sd_rows_fill(body, SD_PAGE_SCREEN_OFF);
    power_unlinked_caption(s_caption, sizeof s_caption, power_core_unlinked_off());
    lv_obj_t *cap = ui_label(body, ui_font(UI_TYPE_MONO_S), UI_TK_MUTED, s_caption); /* uppercase, tracking 1 */
    lv_obj_set_pos(cap, 0, SO_CAPTION_Y);
    lv_timer_t *t = lv_timer_create(caption_poll, UI_REFRESH_MS, cap);
    lv_obj_add_event_cb(cap, caption_deleted, LV_EVENT_DELETE, t);
}

SD_ROW(power_unlinked, .page = SD_PAGE_KEYBOARD, .order = 300, .kind = SD_ROW_LINK, .label = "Screen off",
       .caption = "WITHOUT A COMPUTER", .glyph = "moon", .hue = UI_HUE_PURPLE, .value = unlinked_value,
       .build_subpage = screen_off_fill);

/* the five choices: ctx is the value (s) */
static int choice_level(void *ctx) { return power_core_unlinked_off() == (uint32_t)(uintptr_t)ctx; }

static void choice_pick(void *ctx, int level, bool released)
{
    if (level && released) power_core_keyboard_unlinked_off((uint32_t)(uintptr_t)ctx);
}

#define SO_CHOICE(id_, order_, value_, label_)                                                                     \
    SD_ROW(id_, .page = SD_PAGE_SCREEN_OFF, .order = (order_), .kind = SD_ROW_CHOICE, .label = (label_),           \
           .level = choice_level, .on_level = choice_pick, .ctx = (void *)(uintptr_t)(value_))
SO_CHOICE(power_unlinked_300, 100, 300, POWER_UNLINKED_LABEL_300);
SO_CHOICE(power_unlinked_900, 200, 900, POWER_UNLINKED_LABEL_900);
SO_CHOICE(power_unlinked_1800, 300, 1800, POWER_UNLINKED_LABEL_1800);
SO_CHOICE(power_unlinked_3600, 400, 3600, POWER_UNLINKED_LABEL_3600);
SO_CHOICE(power_unlinked_0, 500, 0, POWER_UNLINKED_LABEL_0);
