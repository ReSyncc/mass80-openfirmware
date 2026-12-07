/* system (1) channel, the files (2) / plugins (3) placeholders, and attaching every registered channel. */
#include "services.h"
#include "appstate.h"
#include "m80_reg.h"
#include "stats_codec.h"
#include "esp_log.h"
#include "esp_timer.h"

static const char *TAG = "svc";

enum { SYS_STATS = 1, SYS_SUBSCRIBE = 2 };

static int system_handler(void *ctx, const m80_msg_t *m, m80_reply_t *r)
{
    (void)ctx;
    if (m->method != SYS_STATS) return M80_ERR_UNKNOWN_METHOD; /* SUBSCRIBE is device->host only */
    m80_stats_t s;
    if (!m80_stats_parse(m->body, &s)) return M80_ERR_BAD_PAYLOAD;
    appstate_set_stats(&s);
    if (m->kind == M80_KIND_REQ) { /* STATS is normally an EVT; acknowledge if sent as a REQ */
        m80_cbor_map_begin(&r->w);
        m80_cbor_map_end(&r->w);
    }
    return 0;
}
M80_CHANNEL(system, .chan = M80_CH_SYSTEM, .name = "system", .handler = system_handler, .cap = "stats");

/* files (2) and plugins (3): the channels exist, nothing is implemented yet. DEFAULT registrations: the component
 * implementing one replaces its stub with a plain M80_CHANNEL, without an edit here. */
static int unsupported_handler(void *ctx, const m80_msg_t *m, m80_reply_t *r)
{
    (void)m;
    r->err_msg = (const char *)ctx;
    return M80_ERR_UNSUPPORTED;
}
M80_CHANNEL_DEFAULT(files_stub, .chan = M80_CH_FILES, .name = "files (stub)", .handler = unsupported_handler,
                    .ctx = (void *)"files channel not implemented yet");
M80_CHANNEL_DEFAULT(plugins_stub, .chan = M80_CH_PLUGINS, .name = "plugins (stub)", .handler = unsupported_handler,
                    .ctx = (void *)"plugins channel not implemented yet");

/* GET dbg.stats: the last system.STATS as received, with its generation (0 = none yet). */
static int get_dbg_stats(void *ctx, const m80_msg_t *m, m80_reply_t *r)
{
    (void)ctx;
    (void)m;
    m80_stats_t s;
    uint32_t gen = appstate_get_stats(&s);
    m80_cbor_map_begin(&r->w);
    m80_cbor_kv_uint(&r->w, "gen", gen);
    m80_cbor_put_text(&r->w, "raw");
    m80_stats_write(&s, &r->w);
    m80_cbor_map_end(&r->w);
    return 0;
}
M80_SETTING(dbg_stats, .key = "dbg.stats", .get = get_dbg_stats);

void services_on_rx(void *ctx, const m80_hdr_t *h)
{
    (void)ctx;
    (void)h;
    appstate_note_rx();
}

void services_poll(void *ctx, m80_link_t *link)
{
    (void)ctx;
    m80_reg_tick(link, (uint32_t)(esp_timer_get_time() / 1000));
}

static void log_conflict(void *ctx, const char *msg)
{
    (void)ctx;
    ESP_LOGE(TAG, "registry conflict: %s", msg);
}

void services_register(m80_link_t *link)
{
    m80_reg_conflicts(log_conflict, NULL);
    m80_reg_attach(link);
    char names[192];
    m80_reg_channel_names(names, sizeof names);
    ESP_LOGI(TAG, "channels registered: %s", names);
}
