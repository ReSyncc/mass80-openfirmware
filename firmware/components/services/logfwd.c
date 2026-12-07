/*
 * Device log over the M80 Link, ESP-IDF glue (logfwd.h): the esp_log vprintf hook, the link-task pump and GET/SET
 * dbg.log. Parsing, the ring and the budget are logfwd_core.c (host-tested).
 *
 * How ESP-IDF v5.5 (log v1, CONFIG_LOG_VERSION_1) reaches the hook: ESP_LOGx -> esp_log() -> esp_log_va(), which
 * checks the tag's level and then calls the installed vprintf function with the LOG_FORMAT string ("I (%lu) %s: ...")
 * and its arguments -- no lock held, from whatever context logged, possibly several tasks at once and, if a component
 * misuses ESP_LOGx there, an interrupt. ESP_EARLY_LOGx and ESP_DRAM_LOGx go to esp_rom_printf() and never reach the
 * hook (nor does anything printed before app_main). So the hook:
 *   - calls the previous function (the console) first, with the original arguments: console output is unchanged;
 *   - in an interrupt: counts the line and returns (no formatting, no ring);
 *   - on the link task while it sends log lines: does not keep the line (whatever the transport logs while sending
 *     cannot feed back into more sending);
 *   - otherwise logfwd_capture(): one of four static formatting buffers (claimed atomically; all busy = dropped and
 *     counted), then one bounded copy into the ring under a spinlock. No allocation, no blocking, no logging.
 */
#include "logfwd.h"
#include <inttypes.h>
#include <stdio.h>
#include <string.h>
#include "logfwd_core.h"
#include "appstate.h"
#include "m80_reg.h"
#include "m80_transport.h"
#include "m80_usb_flow.h"
#include "safemode.h"
#include "esp_log.h"
#include "freertos/FreeRTOS.h"
#include "freertos/task.h"
#include "sdkconfig.h"

#define RING_BYTES 8192
#define QUIET_MS 100           /* log lines use the link only after this long without a frame from the host */
#define RETRY_MS 1000          /* after the transport refused a frame: wait for another frame to get out, or this */

/* the emulator and test builds can make noise on request (SET dbg.log {"flood": n}); the hw image cannot */
#define LOGFWD_FLOOD (!CONFIG_M80_LINK_TRANSPORT_USB_CDC || CONFIG_M80_SAFEMODE_DEBUG)

static uint8_t s_ring[RING_BYTES];
static logfwd_t s_f;
static portMUX_TYPE s_mux = portMUX_INITIALIZER_UNLOCKED;
static vprintf_like_t volatile s_console;     /* the vprintf function the hook replaced */
static TaskHandle_t volatile s_quiet_task;    /* its lines skip the console: the repeated safe-mode lines */
static TaskHandle_t volatile s_pump_task;     /* the link task while it sends log lines: its lines are not kept */
static volatile bool s_started;
/* link task only */
static bool s_session;                         /* a HELLO was answered in the current transport session */
static uint32_t s_session_usb;                 /* USB host sessions (port opens) counted at that HELLO */
static bool s_blocked;                         /* the transport refused a frame: wait for one to get out, or RETRY_MS */
static uint32_t s_blocked_ms, s_blocked_tx, s_tx_errors;

static void ring_lock(void *ctx)
{
    (void)ctx;
    portENTER_CRITICAL_SAFE(&s_mux);
}

static void ring_unlock(void *ctx)
{
    (void)ctx;
    portEXIT_CRITICAL_SAFE(&s_mux);
}

static int logfwd_vprintf(const char *fmt, va_list args)
{
    vprintf_like_t console = s_console;
    if (!console) console = vprintf;
    if (xPortInIsrContext()) {
        logfwd_note_isr(&s_f);
        return console(fmt, args);
    }
    const TaskHandle_t me = xTaskGetCurrentTaskHandle();
    va_list copy;
    va_copy(copy, args);
    const int r = me == s_quiet_task ? 0 : console(fmt, args);
    if (me == s_pump_task) logfwd_note_suppressed(&s_f);
    else logfwd_capture(&s_f, fmt, copy);
    va_end(copy);
    return r;
}

void logfwd_start(void)
{
    if (s_started) return;
    logfwd_init(&s_f, s_ring, sizeof s_ring, ring_lock, ring_unlock, NULL);
    s_console = vprintf;                       /* esp_log's default, until the exchange below says otherwise */
    const vprintf_like_t prev = esp_log_set_vprintf(logfwd_vprintf);
    if (prev && prev != logfwd_vprintf) s_console = prev;
    s_started = true;
    /* safemode_early() printed the decision and the M-Panel line before this capture existed: repeat them into the
     * ring only (this task's lines skip the console meanwhile, so the console shows them once, as before) */
    s_quiet_task = xTaskGetCurrentTaskHandle();
    safemode_log_boot_lines();
    s_quiet_task = NULL;
}

/* ------------------------------------------------------------------------------------------------ link task */

/* Port opens on the USB CDC transport (0 on the UART one, which never starts a USB session). */
static uint32_t usb_sessions(void)
{
    const struct m80_usb_stats *u = m80_transport_usb_cdc_stats();
    return u ? *(const volatile uint32_t *)&u->sessions : 0;
}

static int send_line(void *ctx, const uint8_t *payload, size_t n)
{
    return m80_link_send_evt((m80_link_t *)ctx, M80_CH_LOG, LOGFWD_METHOD_LINE, payload, n);
}

static void block(m80_link_t *link, uint32_t now)
{
    s_blocked = true;
    s_blocked_ms = now;
    s_blocked_tx = link->stats.tx_frames;
}

/* Lines wait in the ring until a host session exists: a HELLO answered in this boot and in this transport session (a
 * host that re-opens the USB port sends HELLO again first), and a frame from the host within the last 15 s. They go
 * out only in the gaps of the host's own traffic -- QUIET_MS after its last frame -- so they never interleave with a
 * request burst or a transfer, and never while the transport is refusing frames (any frame: a host that stopped
 * reading must not find its FIFO filled with log lines in front of the replies it waits for). The budget in
 * logfwd_pump() bounds them further. */
static void pump_tick(m80_link_t *link, uint32_t now)
{
    if (!s_started || !s_session || !appstate_linked()) return;
    if (usb_sessions() != s_session_usb) {
        s_session = false;                             /* the port was re-opened: wait for that host's HELLO */
        return;
    }
    if (link->stats.tx_errors != s_tx_errors) {        /* a frame was refused since the last look */
        s_tx_errors = link->stats.tx_errors;
        block(link, now);
        return;
    }
    if (appstate_rx_age_ms() < QUIET_MS) return;
    if (s_blocked) {
        if (link->stats.tx_frames == s_blocked_tx && now - s_blocked_ms < RETRY_MS) return;
        s_blocked = false;
    }
    s_pump_task = xTaskGetCurrentTaskHandle();
    const logfwd_pump_t r = logfwd_pump(&s_f, now, send_line, link);
    s_pump_task = NULL;
    s_tx_errors = link->stats.tx_errors;               /* our own refused frame is handled here, not as news */
    if (r == LOGFWD_PUMP_BLOCKED) block(link, now);
}
M80_TICK(logfwd_pump, 1000, pump_tick);

static void on_hello(m80_link_t *link, const struct m80_hello_req *req)
{
    (void)req;
    s_session = true;
    s_session_usb = usb_sessions();
    s_tx_errors = link->stats.tx_errors;
    s_blocked = false;                                 /* a new host session: offer a refused line again at once */
}
M80_ON_HELLO(logfwd_session, 1000, on_hello);

/* ------------------------------------------------------------------------------------------------ dbg.log */

#if LOGFWD_FLOOD
static volatile bool s_flooding;

static void flood_task(void *arg)
{
    static const char *TAG = "logfwd.flood";
    const uint32_t n = (uint32_t)(uintptr_t)arg;
    for (uint32_t i = 1; i <= n; i++) {
        const char *what = "the quick brown fox jumps over the lazy dog";
        switch (i % 3) {                               /* error, warning, info in turn */
        case 1: ESP_LOGE(TAG, "flood %" PRIu32 " of %" PRIu32 ": %s", i, n, what); break;
        case 2: ESP_LOGW(TAG, "flood %" PRIu32 " of %" PRIu32 ": %s", i, n, what); break;
        default: ESP_LOGI(TAG, "flood %" PRIu32 " of %" PRIu32 ": %s", i, n, what); break;
        }
    }
    s_flooding = false;
    vTaskDelete(NULL);
}
#endif

static int get_dbg_log(void *ctx, const m80_msg_t *m, m80_reply_t *r)
{
    (void)ctx;
    (void)m;
    logfwd_stats_t st;
    logfwd_stats(&s_f, &st);
    m80_cbor_map_begin(&r->w);
    m80_cbor_kv_uint(&r->w, "level", st.level);
    m80_cbor_kv_bool(&r->w, "started", s_started);
    m80_cbor_kv_uint(&r->w, "captured", st.c.captured);
    m80_cbor_kv_uint(&r->w, "sent", st.c.sent);
    m80_cbor_kv_uint(&r->w, "markers", st.c.markers);
    m80_cbor_kv_uint(&r->w, "dropped", st.c.dropped);
    m80_cbor_kv_uint(&r->w, "filtered", st.c.filtered);
    m80_cbor_kv_uint(&r->w, "suppressed", st.c.suppressed);
    m80_cbor_kv_uint(&r->w, "isr", st.c.isr);
    m80_cbor_kv_uint(&r->w, "busy", st.c.busy);
    m80_cbor_kv_uint(&r->w, "retries", st.c.retries);
    m80_cbor_kv_uint(&r->w, "pending", st.pending);
    m80_cbor_kv_uint(&r->w, "used", st.used);
    m80_cbor_kv_uint(&r->w, "size", st.size);
    m80_cbor_kv_uint(&r->w, "high_water", st.high_water);
    m80_cbor_map_end(&r->w);
    return 0;
}

/* SET dbg.log {"level": 0..5} (not persisted); emulator/test builds also {"flood": 1..100000}. */
static int set_dbg_log(void *ctx, const m80_msg_t *m, m80_cbor_item_t v, m80_reply_t *r)
{
    (void)ctx;
    (void)m;
    m80_cbor_item_t x;
    uint64_t level = 0, flood = 0;
    const bool is_map = m80_cbor_type(v) == M80_CBOR_MAP;
    const bool has_level = is_map && m80_cbor_map_get(v, "level", &x);
    if (has_level && (!m80_cbor_get_uint(x, &level) || level > 5)) {
        r->err_msg = "level: 0..5 expected";
        return M80_ERR_BAD_PAYLOAD;
    }
    const bool has_flood = is_map && m80_cbor_map_get(v, "flood", &x);
    if (has_flood && (!m80_cbor_get_uint(x, &flood) || flood < 1 || flood > 100000)) {
        r->err_msg = "flood: 1..100000 expected";
        return M80_ERR_BAD_PAYLOAD;
    }
    if (!has_level && !has_flood) {
        r->err_msg = "level expected";
        return M80_ERR_BAD_PAYLOAD;
    }
#if LOGFWD_FLOOD
    if (has_flood) {
        if (s_flooding) return M80_ERR_BUSY;
        s_flooding = true;
        if (xTaskCreate(flood_task, "logflood", 4096, (void *)(uintptr_t)flood, 1, NULL) != pdPASS) {
            s_flooding = false;
            return M80_ERR_NO_SPACE;
        }
    }
#else
    if (has_flood) {
        r->err_msg = "not in this build";
        return M80_ERR_UNSUPPORTED;
    }
#endif
    if (has_level) logfwd_set_level(&s_f, (unsigned)level);
    m80_cbor_map_begin(&r->w);
    m80_cbor_map_end(&r->w);
    return 0;
}
M80_SETTING(logfwd_dbg, .key = "dbg.log", .get = get_dbg_log, .set = set_dbg_log);
