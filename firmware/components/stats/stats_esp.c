/*
 * stats on the device (docs/contracts/gaps1/README.md "Rows 10 and 11", "Device: reading the section"): the profile
 * section stats.cbor, the cadence the device asks the computer for, and GET dbg.stats_layout. Portable rules:
 * stats_core.c; the screen: screen_stats.c.
 *
 *   PROFILE_SECTION stats   every activation keeps its layout (stats_store_set: the screen redraws once when it
 *                           changed) and marks a SUBSCRIBE due
 *   M80_TICK                after the profile component's tick (1000), so the handshake's activation and its
 *                           SUBSCRIBE fall in one pass: while a session is live, system SUBSCRIBE {"interval_ms"} (no
 *                           "keys"), never from inside on_activate; an ERR or no answer is not retried until the next
 *                           activation
 *   M80_ON_HELLO            a new session: nothing subscribed in it yet
 *   GET dbg.stats_layout    {"shown", "interval_ms", "source", "subscribed"}
 */
#include <stdint.h>
#include <stdio.h>
#include "appstate.h"
#include "esp_log.h"
#include "freertos/FreeRTOS.h"
#include "m80_reg.h"
#include "profile.h"
#include "stats_core.h"

static const char *TAG = "stats";

#define SYSTEM_SUBSCRIBE 2
#define SUBSCRIBE_TIMEOUT_MS 2000 /* the protocol's retry window; nothing is retried (README) */
#define SECTION_ORDER 300

/* the layout store: read by the LVGL task (the screen) and any task (stats_layout_interval_ms) */
static portMUX_TYPE s_mux = portMUX_INITIALIZER_UNLOCKED;
static void store_lock(void) { portENTER_CRITICAL(&s_mux); }
static void store_unlock(void) { portEXIT_CRITICAL(&s_mux); }

static void stats_init(m80_link_t *link)
{
    (void)link;
    stats_store_lock_ops(store_lock, store_unlock); /* before the boot activation (profile_boot, 900) */
}
M80_INIT(stats_init, M80_PHASE_SETTINGS, 100, stats_init);

/* The link task's (the boot activation runs on the main task before the link task exists). */
static stats_sub_t s_sub;

static void layout_text(const stats_layout_t *l, char *buf, size_t n)
{
    size_t k = 0;
    buf[0] = 0;
    for (uint8_t i = 0; i < l->n && k < n; i++)
        k += (size_t)snprintf(buf + k, n - k, "%s%s", i ? "," : "", stats_id_name(l->shown[i]));
}

/* ------------------------------------------------------------------------------------------------ the section */
static void on_activate(void *ctx, const profile_activation_t *a, const profile_section_data_t *d)
{
    (void)ctx;
    (void)a;
    stats_layout_t l;
    stats_layout_of(d, &l);
    const bool changed = stats_store_set(&l);
    stats_sub_activated(&s_sub);
    char shown[64];
    layout_text(&l, shown, sizeof shown);
    ESP_LOGI(TAG, "layout %s at %u ms (%s)%s", shown, (unsigned)l.interval_ms, l.from_section ? "section" : "default",
             changed ? "" : ", unchanged");
}

PROFILE_SECTION(stats_section, .name = STATS_SECTION_NAME, .max_bytes = STATS_SECTION_MAX, .order = SECTION_ORDER,
                .on_activate = on_activate);

/* ------------------------------------------------------------------------------------------------ SUBSCRIBE */
/* ctx = the session's low 16 bits << 16 | the interval asked for (at most 60000) */
static void on_answer(void *ctx, int kind, const uint8_t *payload, size_t plen)
{
    const uint32_t v = (uint32_t)(uintptr_t)ctx;
    const uint32_t interval = v & 0xFFFFu;
    const uint32_t session = (v >> 16) == (s_sub.session & 0xFFFFu) ? s_sub.session : s_sub.session + 1;
    stats_sub_answer(&s_sub, session, interval, kind, payload, plen);
    if (kind == M80_KIND_RSP) ESP_LOGI(TAG, "SUBSCRIBE %u ms answered", (unsigned)interval);
    else ESP_LOGW(TAG, "SUBSCRIBE %u ms %s (not retried)", (unsigned)interval, kind < 0 ? "not answered" : "refused");
}

static void stats_tick(m80_link_t *link, uint32_t now_ms)
{
    (void)now_ms;
    if (!stats_sub_tick(&s_sub, appstate_linked())) return;
    stats_layout_t l;
    stats_store_get(&l);
    uint8_t buf[24];
    const int n = stats_subscribe_payload(l.interval_ms, buf, sizeof buf);
    if (!link) link = m80_reg_link();
    if (!link || n < 0) return;
    void *ctx = (void *)(uintptr_t)((s_sub.session & 0xFFFFu) << 16 | (l.interval_ms & 0xFFFFu));
    const int r = m80_link_request(link, M80_CH_SYSTEM, SYSTEM_SUBSCRIBE, buf, (size_t)n, SUBSCRIBE_TIMEOUT_MS,
                                   on_answer, ctx);
    if (r < 0) ESP_LOGW(TAG, "SUBSCRIBE %u ms not sent (%d)", (unsigned)l.interval_ms, r);
    else ESP_LOGI(TAG, "SUBSCRIBE %u ms sent", (unsigned)l.interval_ms);
}
M80_TICK(stats_tick, 1100, stats_tick);

static void stats_hello(m80_link_t *link, const struct m80_hello_req *req)
{
    (void)link;
    (void)req;
    stats_sub_hello(&s_sub);
}
M80_ON_HELLO(stats_hello, 1000, stats_hello);

/* ------------------------------------------------------------------------------------------------ dbg.stats_layout */
static int get_layout(void *ctx, const m80_msg_t *m, m80_reply_t *r)
{
    (void)ctx;
    (void)m;
    stats_layout_t l;
    stats_store_get(&l);
    stats_layout_dbg(&l, &s_sub, &r->w);
    return 0;
}
M80_SETTING(stats_dbg_layout, .key = "dbg.stats_layout", .get = get_layout);
