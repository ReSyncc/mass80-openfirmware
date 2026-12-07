/*
 * Trigger 5, the home hold (docs/contracts/safemode, safemode_core.h): on the normal start's home screen, a finger
 * held still for SM_HOME_HOLD_MS, put down within SM_HOME_WINDOW_MS of Home first appearing, restarts into safe mode
 * with its own reason ("home_hold"). The decision is sm_home_hold_step() (host-tested); this file feeds it.
 *
 * How it sees the finger: it wraps the LVGL pointer input's read callback -- after power_esp.c's wrapper, which
 * reports a press that woke the display as "released" until it is lifted -- and passes what LVGL is about to get to
 * sm_home_hold_step(), changing nothing. So a press while the display is off, dimmed or showing the ambient clock is
 * never a hold, and Home (and everything else) sees exactly the presses it saw before: a shorter hold, a tap, a swipe
 * behave as without this file. "On Home" (ui_home_shown()): the pager's settled page is Home, rendering is not paused,
 * nothing covers it (the start-up screen until its cut, the ambient clock, a full-screen overlay), no burn-in refresh
 * pass is on the screen (protect_refresh_running()) and Home's corner panel (the sound panel, home_corner.h) is not
 * open -- its sliders take long presses.
 *
 * When it fires: the hold has been still on Home for 3 s; nothing on Home acts on a long press (Home has no handler
 * for one; the pager only moves on a drag past LVGL's 10 px scroll limit, the slop is 8 px; a dock button acts on
 * release, which never comes): lv_indev_wait_release() first, so even a release that might still be read is nobody's
 * click, then safemode_restart(SAFEMODE_RESTART_HOME_HOLD), the same path as REBOOT {"mode": "safe"} (it releases the
 * link port's USB first).
 *
 * After "Start normally" out of a home-hold safe mode (sm_result_t.lift_first) a press counts only after a read
 * without a finger since Home appeared: a hand resting on the glass through the restart cannot loop.
 *
 * The hold cue (safemode_cue.c; hold-cue.md, trigger 5 amended 2026-11-15): after each step the overlay shows
 * sm_home_cue_segments() -- nothing until a counted press has been down UI_MOTION_HOLD_CUE_MS, then one more of its 8
 * segments every 250 ms; gone at the read where the press stops counting (lifted, moved, Home left) or fires. It is
 * computed from the hold's state after the step and never feeds back into it.
 *
 * LVGL task only (the read callback runs in lv_timer_handler with the LVGL lock held). Nothing here blocks.
 */
#include <inttypes.h>
#include "safemode.h"
#include "safemode_internal.h"
#include "m80_reg.h"
#include "protect.h"
#include "ui.h"
#include "ui_tokens.h"  /* UI_MOTION_HOLD_CUE_MS */
#include "esp_log.h"
#include "esp_lvgl_port.h"
#include "esp_timer.h"

static const char *TAG = "safemode";

static lv_indev_read_cb_t s_prev_read;
static sm_home_hold_t s_hh;
static bool s_hooked, s_logged_armed, s_logged_over;

static uint32_t now_ms(void) { return (uint32_t)(esp_timer_get_time() / 1000); }

/* Home's corner panel (components/home, home_corner.h), by weak reference: safemode does not depend on home. */
extern bool home_corner_panel_open(void) __attribute__((weak));

static void home_read(lv_indev_t *indev, lv_indev_data_t *data)
{
    s_prev_read(indev, data);
    const bool on_home = ui_home_shown() && !protect_refresh_running() &&
                         !(home_corner_panel_open && home_corner_panel_open());
    const bool pressed = data->state == LV_INDEV_STATE_PRESSED;
    const sm_home_state_t before = s_hh.state;
    const uint32_t now = now_ms();
    const bool fired = sm_home_hold_step(&s_hh, now, on_home, pressed, data->point.x, data->point.y);
    sm_cue_set(sm_home_cue_segments(&s_hh, now, UI_MOTION_HOLD_CUE_MS));   /* 0 once fired: the restart look follows */
    if (before == SM_HOME_WAITING && s_hh.state != SM_HOME_WAITING && !s_logged_armed) {
        s_logged_armed = true;
        ESP_LOGI(TAG, "home hold: armed for %u s on Home (hold %u ms, %d px)%s", (unsigned)(SM_HOME_WINDOW_MS / 1000),
                 (unsigned)SM_HOME_HOLD_MS, SM_HOME_HOLD_SLOP_PX,
                 s_hh.lift_first ? "; after Start normally out of a home hold: a finger must be lifted first" : "");
    }
    if (s_hh.state == SM_HOME_OVER && !s_logged_over) {
        s_logged_over = true;
        ESP_LOGI(TAG, "home hold: window over, no hold (%u presses, longest %" PRIu32 " ms, last %s)",
                 (unsigned)s_hh.presses, s_hh.longest_ms, sm_home_end_id(s_hh.last_end));
    }
    if (!fired) return;
    ESP_LOGW(TAG, "home hold: a finger held %" PRIu32 " ms on Home (down %" PRIu32 " ms after Home appeared, moved %"
             PRId32 " px): restarting into safe mode", now_ms() - s_hh.down_ms, s_hh.fired_down_ms, s_hh.moved_px);
    lv_indev_wait_release(indev);
    safemode_restart(SAFEMODE_RESTART_HOME_HOLD);
}

/* M80_PHASE_UI after power_ui (order 1000): wrap the pointer input's read callback as it is then. */
static void home_ui(m80_link_t *link)
{
    (void)link;
    sm_home_hold_init(&s_hh, safemode_lift_first());
    sm_cue_init();
    for (lv_indev_t *i = lv_indev_get_next(NULL); i; i = lv_indev_get_next(i)) {
        if (lv_indev_get_type(i) == LV_INDEV_TYPE_POINTER && !s_hooked && lv_indev_get_read_cb(i)) {
            s_prev_read = lv_indev_get_read_cb(i);
            lv_indev_set_read_cb(i, home_read);
            s_hooked = true;
        }
    }
    if (!s_hooked) ESP_LOGW(TAG, "home hold: no touch input");
}
M80_INIT(safemode_home, M80_PHASE_UI, 1100, home_ui);

void safemode_home_dbg(m80_cbor_writer_t *w)
{
    sm_home_hold_t h = s_hh;                   /* LVGL task's state, read racily (diagnostics) */
    m80_cbor_put_text(w, "home_hold");
    m80_cbor_map_begin(w);
    m80_cbor_kv_bool(w, "hooked", s_hooked);
    m80_cbor_kv_text(w, "state", sm_home_state_id(h.state));
    m80_cbor_kv_bool(w, "lift_first", h.lift_first);
    m80_cbor_kv_bool(w, "lifted", h.lifted);
    m80_cbor_put_text(w, "home_ms");                          /* esp_timer ms when Home first appeared; null = not yet */
    if (h.state != SM_HOME_WAITING) m80_cbor_put_uint(w, h.home_ms);
    else m80_cbor_put_null(w);
    m80_cbor_kv_uint(w, "presses", h.presses);
    m80_cbor_kv_uint(w, "longest_ms", h.longest_ms);
    m80_cbor_kv_uint(w, "moved_px", (uint64_t)(h.moved_px < 0 ? 0 : h.moved_px));
    m80_cbor_kv_text(w, "last", sm_home_end_id(h.last_end));
    m80_cbor_kv_uint(w, "cue", sm_cue_lit());                 /* the hold cue's segments lit, 0 = not shown */
    m80_cbor_kv_uint(w, "hold_ms", SM_HOME_HOLD_MS);
    m80_cbor_kv_uint(w, "window_ms", SM_HOME_WINDOW_MS);
    m80_cbor_map_end(w);
}
