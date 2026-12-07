/*
 * The clock on the device (docs/contracts/clock/README.md): time that survives restarts, and the keyboard-wide
 * 12-hour setting.
 *
 *   the record    RTC_NOINIT_ATTR clock_rtc[2] in LP SRAM, next to (not inside) the safe-mode record; written only
 *                 here, under one lock (clock_core.c: layout, CRC, the slot and seq rule)
 *   restore       M80_INIT(clock_restore, M80_PHASE_SETTINGS, 50): before the profile's boot activation (900) and the
 *                 UI; the ROM reset cause, the LP timer (rtc_time_get) and this boot's slow-clock calibration decide
 *                 (clock_restore_decide); kept: the wall clock = anchor + gap, TZ, appstate_set_time_valid(), an
 *                 anchor at once. The boot log says which ("clock: kept (...)" / "clock: not kept (...)").
 *   anchors       every 1000 ms (an esp_timer) while the record is kept, at every TIME_SET and right after a restore
 *   TIME_SET      clock_on_time_set() (svc_control.c's weak hook, seam CK2): skew, span, set_ms, tz, state synced; a
 *                 time before 2026-01-01 ends the record instead
 *   INFO          clock_info() (the other CK2 hook): "clock": {"state", "set_ms", "skew_ms", "span_s"}
 *   clock.h12     NVS clock/h12 (u8), control GET / SET (keyboard-wide: the keyboard is its source of truth); a
 *                 change on the keyboard is reported with settings-device CHANGED (SD_KEY, clock_rows.c)
 *   dbg.clock_keep  the restore's outcome, both slots, the counter; SET {"forget": true}; test builds also
 *                 {"reset": "cpu" | "core" | "rtc"} (hardware check H-2)
 *
 * Nothing about the time is written to flash (C4). ESP-IDF's RTC-backed time is not used (C2): gettimeofday() stays on
 * the high-resolution timer (sdkconfig.defaults).
 */
#include "sdkconfig.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/time.h>
#include <time.h>
#include "appstate.h"
#include "clock.h"
#include "clock_core.h"
#include "clock_internal.h"
#include "esp_attr.h"
#include "esp_log.h"
#include "esp_private/esp_clk.h"
#include "esp_rom_sys.h"
#include "esp_timer.h"
#include "freertos/FreeRTOS.h"
#include "freertos/semphr.h"
#include "m80_reg.h"
#include "nvs.h"
#include "safemode.h"
#include "soc/lp_timer_reg.h"
#include "soc/rtc.h"
#include "soc/soc.h"
#if CONFIG_M80_SAFEMODE_DEBUG
#include "hal/wdt_hal.h"
#include "soc/lp_system_reg.h"
#endif

static const char *TAG = "clock";

#define NVS_NS "clock"
#define NVS_KEY_H12 "h12"

/* The record (README "The record"): two 120-byte slots in LP SRAM that a restart other than a power loss keeps. */
RTC_NOINIT_ATTR clock_record_t clock_rtc[2];

static clock_core_t s_core;                 /* under s_mu */
static SemaphoreHandle_t s_mu;              /* every writer of clock_rtc and s_core */
static SemaphoreHandle_t s_h12_mu;          /* the 12-hour setting's NVS write (kept off the anchor's lock) */
static esp_timer_handle_t s_anchor_timer;
static volatile clock_state_t s_state = CLOCK_NONE;   /* s_core.state, for any task */
static volatile bool s_h12;
static bool s_lp_sys_rst;                   /* LP_TIMER_UPDATE_REG.MAIN_TIMER_SYS_RST as found at start-up */

static void lock(void)
{
    if (s_mu) xSemaphoreTake(s_mu, portMAX_DELAY);
}

static void unlock(void)
{
    if (s_mu) xSemaphoreGive(s_mu);
}

static int64_t now_us(void)
{
    struct timeval tv;
    gettimeofday(&tv, NULL);
    return (int64_t)tv.tv_sec * 1000000 + tv.tv_usec;
}

/* ------------------------------------------------------------------------------------------------ anchors */
/* The wall clock and the LP count read back to back, then the slot (lock held). */
static void anchor_locked(void)
{
    const int64_t us = now_us();
    const uint64_t lp = rtc_time_get();
    clock_core_anchor(&s_core, clock_rtc, us, lp, NULL, NULL);
}

static void anchor_cb(void *arg)
{
    (void)arg;
    lock();
    anchor_locked();
    unlock();
}

/* The periodic anchor runs exactly while the record is kept (lock held). */
static void anchor_timer_sync_locked(void)
{
    if (!s_anchor_timer) return;
    const bool active = esp_timer_is_active(s_anchor_timer);
    if (s_core.keeping && !active) esp_timer_start_periodic(s_anchor_timer, (uint64_t)CLOCK_ANCHOR_MS * 1000u);
    else if (!s_core.keeping && active) esp_timer_stop(s_anchor_timer);
}

/* ------------------------------------------------------------------------------------------------ 12-hour time */
static void h12_load(void)
{
    uint8_t v = 0;
    nvs_handle_t h;
    if (nvs_open(NVS_NS, NVS_READONLY, &h) == ESP_OK) {
        if (nvs_get_u8(h, NVS_KEY_H12, &v) != ESP_OK) v = 0;
        nvs_close(h);
    }
    s_h12 = v != 0;
}

bool clock_set_h12(bool h12)
{
    if (s_h12_mu) xSemaphoreTake(s_h12_mu, portMAX_DELAY);
    const bool changed = h12 != s_h12;
    if (changed) {
        s_h12 = h12;
        nvs_handle_t h;
        if (nvs_open(NVS_NS, NVS_READWRITE, &h) == ESP_OK) {
            if (nvs_set_u8(h, NVS_KEY_H12, h12 ? 1 : 0) == ESP_OK) nvs_commit(h);
            nvs_close(h);
        } else {
            ESP_LOGW(TAG, "12-hour setting not stored (nvs)");
        }
        ESP_LOGI(TAG, "%s-hour time", h12 ? "12" : "24");
    }
    if (s_h12_mu) xSemaphoreGive(s_h12_mu);
    return changed;
}

bool clock_h12(void) { return s_h12; }

clock_state_t clock_state(void) { return s_state; }

bool clock_last_sync_ms(int64_t *ms)
{
    lock();
    const bool known = s_core.state != CLOCK_NONE && s_core.have_set;
    if (known && ms) *ms = s_core.set_ms;
    unlock();
    return known;
}

/* ------------------------------------------------------------------------------------------------ restore */
/* MAIN_TIMER_SYS_RST (an undocumented R/W bit of the LP timer whose name says "reset the timer on a system reset",
 * reset value 0): left 0 -- cleared if something set it -- and reported by dbg.clock_keep as found. */
static void lp_sys_rst_check(void)
{
    const uint32_t v = REG_READ(LP_TIMER_UPDATE_REG);
    s_lp_sys_rst = (v & LP_TIMER_MAIN_TIMER_SYS_RST) != 0;
    if (s_lp_sys_rst) {
        REG_WRITE(LP_TIMER_UPDATE_REG, v & ~(LP_TIMER_MAIN_TIMER_SYS_RST | LP_TIMER_MAIN_TIMER_UPDATE));
        ESP_LOGW(TAG, "LP timer: MAIN_TIMER_SYS_RST was set; cleared");
    }
}

static void clock_restore(m80_link_t *link)
{
    (void)link;
    s_mu = xSemaphoreCreateMutex();
    s_h12_mu = xSemaphoreCreateMutex();
    h12_load();
    lp_sys_rst_check();
    const esp_timer_create_args_t args = {.callback = anchor_cb, .name = "clock_anchor"};
    if (esp_timer_create(&args, &s_anchor_timer) != ESP_OK) s_anchor_timer = NULL;

    const uint32_t cause = (uint32_t)esp_rom_get_reset_reason(0);
    const uint64_t lp = rtc_time_get();
    const uint32_t cal = esp_clk_slowclk_cal_get();
    const clock_restore_t r = clock_restore_decide(cause, clock_rtc, lp, cal);
    lock();
    clock_core_init(&s_core);
    clock_core_restored(&s_core, &r, clock_rtc);
    if (r.state == CLOCK_KEPT) {
        struct timeval tv = {.tv_sec = (time_t)(r.unix_us / 1000000u), .tv_usec = (suseconds_t)(r.unix_us % 1000000u)};
        settimeofday(&tv, NULL);
        setenv("TZ", s_core.tz, 1);
        tzset();
        appstate_set_time_valid();
        anchor_locked();
    }
    s_state = s_core.state;
    anchor_timer_sync_locked();
    unlock();
    if (r.state == CLOCK_KEPT)
        ESP_LOGI(TAG, "kept (reset %s, gap %llu ms)", safemode_reset_reason(), (unsigned long long)r.gap_ms);
    else
        ESP_LOGI(TAG, "not kept (reset %s: %s)", safemode_reset_reason(), clock_why_name(r.why));
}
M80_INIT(clock_restore, M80_PHASE_SETTINGS, 50, clock_restore);

/* ------------------------------------------------------------------------------------------------ CK2 hooks */
void clock_on_time_set(int64_t before_us, bool before_valid, int64_t set_us, const char *tz)
{
    lock();
    const bool floor = clock_core_time_set(&s_core, before_us, before_valid, set_us, tz);
    if (floor) clock_rec_invalidate(clock_rtc);
    else anchor_locked();
    s_state = s_core.state;
    anchor_timer_sync_locked();
    unlock();
    if (floor) ESP_LOGW(TAG, "a time before 2026-01-01: applied for this boot, not kept");
}

void clock_info(m80_cbor_writer_t *w)
{
    lock();
    const clock_core_t c = s_core;
    unlock();
    m80_cbor_put_text(w, "clock");
    clock_core_info_value(&c, w);
}

/* ------------------------------------------------------------------------------------------------ clock.h12 */
static int get_h12(void *ctx, const m80_msg_t *m, m80_reply_t *r)
{
    (void)ctx;
    (void)m;
    m80_cbor_put_bool(&r->w, s_h12);
    return 0;
}

static int set_h12(void *ctx, const m80_msg_t *m, m80_cbor_item_t value, m80_reply_t *r)
{
    (void)ctx;
    (void)m;
    bool v;
    if (!m80_cbor_get_bool(value, &v)) {
        r->err_msg = "clock.h12";
        return M80_ERR_BAD_PAYLOAD;
    }
    clock_set_h12(v); /* applied at once: whatever draws a time reads clock_h12() when it next refreshes */
    return 0;
}
M80_SETTING(clock_h12, .key = "clock.h12", .get = get_h12, .set = set_h12);

/* ------------------------------------------------------------------------------------------------ dbg.clock_keep */
static int get_dbg(void *ctx, const m80_msg_t *m, m80_reply_t *r)
{
    (void)ctx;
    (void)m;
    clock_record_t slots[2];
    lock();
    const clock_core_t c = s_core;
    memcpy(slots, clock_rtc, sizeof slots);
    unlock();
    const uint64_t lp = rtc_time_get();
    const uint32_t cal = esp_clk_slowclk_cal_get();

    m80_cbor_writer_t *w = &r->w;
    m80_cbor_map_begin(w);
    m80_cbor_kv_text(w, "state", clock_state_name(c.state));
    m80_cbor_kv_text(w, "why", clock_why_name(c.why));
    m80_cbor_put_text(w, "gap_ms");
    if (c.restored_slot >= 0) m80_cbor_put_uint(w, c.gap_ms);
    else m80_cbor_put_null(w);
    m80_cbor_put_text(w, "slot");
    if (c.restored_slot >= 0) m80_cbor_put_uint(w, (uint64_t)c.restored_slot);
    else m80_cbor_put_null(w);
    m80_cbor_put_text(w, "slots");
    m80_cbor_array_begin(w);
    for (int i = 0; i < 2; i++) {
        m80_cbor_map_begin(w);
        m80_cbor_kv_bool(w, "valid", clock_rec_valid(&slots[i]));
        m80_cbor_kv_uint(w, "seq", slots[i].seq);
        m80_cbor_kv_uint(w, "unix_ms", slots[i].anchor_unix_us / 1000u);
        m80_cbor_kv_uint(w, "lp", slots[i].anchor_lp);
        m80_cbor_map_end(w);
    }
    m80_cbor_array_end(w);
    m80_cbor_kv_uint(w, "lp_now", lp);
    m80_cbor_kv_uint(w, "cal", cal);
    m80_cbor_kv_bool(w, "lp_sys_rst", s_lp_sys_rst);
    m80_cbor_kv_uint(w, "writes", c.writes);
    m80_cbor_kv_bool(w, "h12", s_h12);
    m80_cbor_map_end(w);
    return 0;
}

#if CONFIG_M80_SAFEMODE_DEBUG
/* Test builds (firmware/build.sh test): restart the chip 200 ms later in one of three ways (hardware check H-2). */
typedef enum { RESET_CPU, RESET_CORE, RESET_RTC } dbg_reset_t;
static dbg_reset_t s_reset_kind;

static void dbg_reset_cb(void *arg)
{
    (void)arg;
    switch (s_reset_kind) {
    case RESET_CPU:
        ESP_LOGW(TAG, "dbg reset: cpu (software restart)");
        safemode_restart(SAFEMODE_RESTART_NORMAL); /* 0x0C, the firmware's own: not a failed start */
        break;
    case RESET_CORE:
        ESP_LOGW(TAG, "dbg reset: core (LP_SYS.SYS_SW_RST)");
        REG_SET_BIT(LP_SYSTEM_REG_SYS_CTRL_REG, LP_SYSTEM_REG_SYS_SW_RST); /* 0x03 */
        break;
    case RESET_RTC: {
        ESP_LOGW(TAG, "dbg reset: rtc (RTC watchdog, RESET_RTC)");
        static wdt_hal_context_t rwdt = RWDT_HAL_CONTEXT_DEFAULT();
        const uint32_t ticks = (uint32_t)((uint64_t)10 * rtc_clk_slow_freq_get_hz() / 1000); /* 10 ms */
        wdt_hal_init(&rwdt, WDT_RWDT, 0, false);
        wdt_hal_write_protect_disable(&rwdt);
        wdt_hal_config_stage(&rwdt, WDT_STAGE0, ticks, WDT_STAGE_ACTION_RESET_RTC); /* 0x10, as hw-fix1's escalation */
        wdt_hal_enable(&rwdt);
        wdt_hal_write_protect_enable(&rwdt);
        break;
    }
    }
}
#endif

static int set_dbg(void *ctx, const m80_msg_t *m, m80_cbor_item_t value, m80_reply_t *r)
{
    (void)ctx;
    (void)m;
    m80_cbor_item_t v;
    if (m80_cbor_type(value) == M80_CBOR_MAP && m80_cbor_map_get(value, "forget", &v)) {
        bool forget;
        if (!m80_cbor_get_bool(v, &forget)) {
            r->err_msg = "forget";
            return M80_ERR_BAD_PAYLOAD;
        }
        if (forget) {
            lock();
            clock_core_forget(&s_core, clock_rtc);
            anchor_timer_sync_locked();
            unlock();
            ESP_LOGW(TAG, "record forgotten: a restart shows dashes until the next TIME_SET");
        }
        return 0;
    }
    if (m80_cbor_type(value) == M80_CBOR_MAP && m80_cbor_map_get(value, "reset", &v)) {
#if CONFIG_M80_SAFEMODE_DEBUG
        char kind[8];
        if (!m80_cbor_get_text_buf(v, kind, sizeof kind)) kind[0] = 0;
        if (strcmp(kind, "cpu") == 0) s_reset_kind = RESET_CPU;
        else if (strcmp(kind, "core") == 0) s_reset_kind = RESET_CORE;
        else if (strcmp(kind, "rtc") == 0) s_reset_kind = RESET_RTC;
        else {
            r->err_msg = "reset";
            return M80_ERR_BAD_PAYLOAD;
        }
        static esp_timer_handle_t t;
        if (!t) {
            const esp_timer_create_args_t args = {.callback = dbg_reset_cb, .name = "clock_dbg_reset"};
            if (esp_timer_create(&args, &t) != ESP_OK) return M80_ERR_INTERNAL;
        }
        if (esp_timer_is_active(t)) esp_timer_stop(t);
        if (esp_timer_start_once(t, 200 * 1000) != ESP_OK) return M80_ERR_INTERNAL;
        ESP_LOGW(TAG, "dbg reset %s in 200 ms", kind);
        return 0;
#else
        r->err_msg = "reset"; /* test builds only */
        return M80_ERR_BAD_PAYLOAD;
#endif
    }
    r->err_msg = "forget";
    return M80_ERR_BAD_PAYLOAD;
}
M80_SETTING(dbg_clock_keep, .key = "dbg.clock_keep", .get = get_dbg, .set = set_dbg);
