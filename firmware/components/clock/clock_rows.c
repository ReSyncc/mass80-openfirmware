/*
 * The clock's rows on the keyboard's Settings page (docs/contracts/clock/README.md "Settings (C11)", amended
 * 2026-11-15; design/screens/keyboard/settings.md "Keyboard (sub-page)"), drawn by the settings-device page through
 * the SD_ROW seam (sd_rows.h):
 *
 *   main      Keyboard        450  link, "SAME ON EVERY COMPUTER", glyph kbd, green; no value; opens the Keyboard page
 *   keyboard  Time            100  detail  "10:41 · THU 12 NOV" ("9:41 AM · ..." in 12-hour); "—" (muted) while none
 *             Clock           110  detail  "SYNCED 10:12" / "SYNCED 12 NOV" / "KEPT SINCE RESTART"; "NOT SET" (muted)
 *             Time zone       120  detail  "MST · UTC-07:00", "UTC+05:30", "UTC"; "—" (muted) while none
 *             24-hour time    200  switch, glyph clock, teal; on = 24-hour (clock.h12 false); reports clock.h12
 *   (Screen off, 300, is clock-power-fw's; About, 900, settings-device's row moved here by the design's C-D1.)
 *
 * The texts are clock_core.c's (fixtures/rows_text.json); a leading '\t' asks the page to draw the value muted. The rows
 * are polled every UI_REFRESH_MS while their page is open; an unchanged text draws nothing, so the Time row repaints
 * once a minute. LVGL task.
 */
#include <stdio.h>
#include <string.h>
#include <time.h>
#include "clock.h"
#include "clock_core.h"
#include "clock_internal.h"
#include "esp_log.h"
#include "sd_rows.h"
#include "settings_device.h"
#include "ui_tokens.h"

static const char *TAG = "clock";

/* The Keyboard page is a list sub-page: its rows start at y 48 under the header, like the main page's and About's. */
#define KB_LIST_X UI_SIZE_MARGIN
#define KB_LIST_Y 48
#define KB_LIST_W (UI_SIZE_CANVAS - 2 * UI_SIZE_MARGIN)
#define KB_LIST_H (UI_SIZE_CANVAS - KB_LIST_Y - UI_SIZE_MARGIN)

/* ------------------------------------------------------------------------------------------------ the Keyboard row */
static void keyboard_fill(void *ctx, lv_obj_t *body)
{
    (void)ctx;
    lv_obj_set_pos(body, KB_LIST_X, KB_LIST_Y);
    lv_obj_set_size(body, KB_LIST_W, KB_LIST_H);
    sd_rows_fill(body, SD_PAGE_KEYBOARD);
}

SD_ROW(keyboard, .page = SD_PAGE_MAIN, .order = 450, .kind = SD_ROW_LINK, .label = "Keyboard",
       .caption = "SAME ON EVERY COMPUTER", .glyph = "kbd", .hue = UI_HUE_GREEN, .build_subpage = keyboard_fill);

/* ------------------------------------------------------------------------------------------------ the details */
/* "\t<text>": the whole value muted (the page's mark for a state that is not a value) */
static void muted(char *buf, size_t n, const char *text) { snprintf(buf, n, "\t%s", text); }

static void time_value(void *ctx, char *buf, size_t n)
{
    (void)ctx;
    const clock_state_t st = clock_state();
    char t[48];
    if (st == CLOCK_NONE) {
        clock_row_time(t, sizeof t, st, NULL, false);
        muted(buf, n, t);
        return;
    }
    time_t now = time(NULL);
    struct tm lt;
    localtime_r(&now, &lt);
    clock_row_time(t, sizeof t, st, &lt, clock_h12());
    snprintf(buf, n, "%s", t);
}

static void state_value(void *ctx, char *buf, size_t n)
{
    (void)ctx;
    const clock_state_t st = clock_state();
    char t[48];
    int64_t set_ms;
    if (st == CLOCK_SYNCED && clock_last_sync_ms(&set_ms)) {
        time_t now = time(NULL), at = (time_t)(set_ms / 1000);
        struct tm lt, st_tm;
        localtime_r(&now, &lt);
        localtime_r(&at, &st_tm);
        clock_row_clock(t, sizeof t, st, &lt, &st_tm, clock_h12());
    } else {
        clock_row_clock(t, sizeof t, st == CLOCK_SYNCED ? CLOCK_NONE : st, NULL, NULL, false);
    }
    if (st == CLOCK_NONE) muted(buf, n, t);
    else snprintf(buf, n, "%s", t);
}

static void tz_value(void *ctx, char *buf, size_t n)
{
    (void)ctx;
    const clock_state_t st = clock_state();
    char t[48];
    if (st == CLOCK_NONE) {
        clock_row_tz(t, sizeof t, st, 0, NULL);
        muted(buf, n, t);
        return;
    }
    time_t now = time(NULL);
    struct tm lt, gt;
    localtime_r(&now, &lt);
    gmtime_r(&now, &gt);
    const char *name = (lt.tm_isdst > 0 ? tzname[1] : tzname[0]);
    clock_row_tz(t, sizeof t, st, clock_offset_min(&lt, &gt), name);
    snprintf(buf, n, "%s", t);
}

SD_ROW(clock_time, .page = SD_PAGE_KEYBOARD, .order = 100, .kind = SD_ROW_DETAIL, .label = "Time",
       .value = time_value);
SD_ROW(clock_state, .page = SD_PAGE_KEYBOARD, .order = 110, .kind = SD_ROW_DETAIL, .label = "Clock",
       .value = state_value);
SD_ROW(clock_tz, .page = SD_PAGE_KEYBOARD, .order = 120, .kind = SD_ROW_DETAIL, .label = "Time zone",
       .value = tz_value);

/* ------------------------------------------------------------------------------------------------ 24-hour time */
/* Keyboard-wide (README "Keyboard-wide and per-computer settings", K2): the keyboard owns the value. A change made here
 * is stored at once and reported to an attached computer with CHANGED "clock.h12", which the computer only
 * acknowledges; whatever the answer -- {"ok": true}, ERR 4 from a service without the key, a refusal no service sends
 * -- the keyboard keeps its value and shows nothing (no label: no toast). With no computer it is stored only. */
static int h12_level(void *ctx)
{
    (void)ctx;
    return clock_switch_level(clock_h12());
}

static void h12_on_level(void *ctx, int level, bool released)
{
    (void)ctx;
    if (!released) return;
    if (!clock_set_h12(level == 0)) return;
    const bool reported = sd_changed("clock.h12"); /* false: no computer attached -- it stays on the keyboard */
    ESP_LOGI(TAG, "24-hour time %s on the keyboard (%s)", level ? "on" : "off", reported ? "reported" : "not reported");
}

static bool h12_encode(void *ctx, m80_cbor_writer_t *w)
{
    (void)ctx;
    m80_cbor_put_bool(w, clock_h12());
    return true;
}

static void h12_outcome(void *ctx, sd_outcome_t o, const char *reason)
{
    (void)ctx;
    if (o == SD_OUTCOME_REJECTED) ESP_LOGI(TAG, "clock.h12 refused by the computer (%s): kept", reason ? reason : "");
}

SD_KEY(clock_h12_key, .key = "clock.h12", .label = NULL, .encode = h12_encode, .outcome = h12_outcome);
SD_ROW(clock_h12, .page = SD_PAGE_KEYBOARD, .order = 200, .kind = SD_ROW_SWITCH, .label = "24-hour time",
       .glyph = "clock", .hue = UI_HUE_TEAL, .level = h12_level, .on_level = h12_on_level);
