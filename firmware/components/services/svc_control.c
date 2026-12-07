/* control channel (0): handshake, liveness, time, info, settings, reboot. SET/GET dispatch to the keys registered
 * with M80_SETTING (m80_reg.h) by this file, settings.c, services.c, the ui component and any feature. */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/time.h>
#include <time.h>
#include "services.h"
#include "appstate.h"
#include "board.h"
#include "hello_codec.h"
#include "m80_reg.h"
#include "safemode.h"
#include "esp_app_desc.h"
#include "esp_heap_caps.h"
#include "esp_log.h"
#include "esp_mac.h"
#include "esp_system.h"
#include "esp_timer.h"

static const char *TAG = "svc.control";

enum { M_HELLO = 1, M_PING = 2, M_TIME_SET = 3, M_INFO = 4, M_REBOOT = 5, M_SET = 6, M_GET = 7, M_OPEN = 16, M_CLOSE = 17 };

static const char *fw_version(void) { return esp_app_get_description()->version; }
const char *services_fw_version(void) { return fw_version(); }

/* The build profile (firmware/build.sh): test = hw + the crash-injection hooks, hw = USB CDC link, else the emulator. */
#if CONFIG_M80_SAFEMODE_DEBUG
#define BUILD_PROFILE "test"
#elif CONFIG_M80_LINK_TRANSPORT_USB_CDC
#define BUILD_PROFILE "hw"
#else
#define BUILD_PROFILE "emu"
#endif

/* "<first 16 hex digits of the ELF SHA-256 in the app descriptor>-<profile>". esp_app_get_elf_sha256() keeps only
 * CONFIG_APP_RETRIEVE_LEN_ELF_SHA (9) digits, so the descriptor is read directly -- through a volatile pointer: the
 * value is patched into the image by esptool after the build, the compiler only ever saw zeros. */
const char *services_build(void)
{
    static char s_build[16 + 1 + sizeof BUILD_PROFILE];
    if (!s_build[0]) {
        static const char hex[] = "0123456789abcdef";
        const volatile uint8_t *sha = (const volatile uint8_t *)esp_app_get_description()->app_elf_sha256;
        char b[sizeof s_build];
        for (int i = 0; i < 8; i++) {
            const uint8_t x = sha[i];
            b[2 * i] = hex[x >> 4];
            b[2 * i + 1] = hex[x & 0xF];
        }
        b[16] = '-';
        memcpy(b + 17, BUILD_PROFILE, sizeof BUILD_PROFILE);
        memcpy(s_build, b, sizeof s_build);   /* the same bytes whoever gets here first */
    }
    return s_build;
}

/* ---------------------------------------------------------------- HELLO */
static int on_hello(const m80_msg_t *m, m80_reply_t *r)
{
    m80_hello_req_t q;
    if (!m80_hello_parse(m->body, &q)) return M80_ERR_BAD_PAYLOAD;
    /* max_frame = min(host, device), never below 256 (m80_link_set_peer_max_frame clamps) */
    m80_link_set_peer_max_frame(m->link, q.has_max_frame && q.max_frame < M80_MAX_FRAME ? (uint32_t)q.max_frame
                                                                                         : M80_MAX_FRAME);
    /* a new host session must never be answered from the previous session's duplicate cache */
    m80_link_dedupe_clear(m->link);
    appstate_set_host(q.host, q.host_ver, q.has_host_id ? q.host_id : NULL, q.host_name);
    ESP_LOGI(TAG, "HELLO from %s %s (proto %u, max_frame %u%s%s)", q.host, q.host_ver, (unsigned)q.proto,
             (unsigned)(q.has_max_frame ? q.max_frame : M80_MAX_FRAME), q.host_name[0] ? ", name " : "", q.host_name);
    m80_reg_run_hello(m->link, &q); /* features reset per-session state (M80_ON_HELLO) */

    uint8_t mac[6] = { 0 };
    esp_read_mac(mac, ESP_MAC_BASE);
    const char *caps[M80_REG_MAX_CAPS]; /* of the active channel registrations, ascending channel id */
    const size_t ncaps = m80_reg_caps(caps, M80_REG_MAX_CAPS);
    const m80_hello_rsp_t rsp = {
        .fw = M80FW_NAME, .fw_ver = fw_version(), .device_id = mac, .device_id_len = sizeof mac,
        .max_frame = M80_MAX_FRAME, .caps = caps, .ncaps = ncaps,
        .boot_id = settings_boot_id(), .build = services_build(),
    };
    m80_hello_write_rsp(&r->w, &rsp);
    return 0;
}

/* ---------------------------------------------------------------- TIME_SET */

/* The clock (components/clock, docs/contracts/clock/ seam CK2), by weak reference: services does not depend on clock.
 * Absent, TIME_SET and INFO are as before. */
extern void clock_on_time_set(int64_t before_us, bool before_valid, int64_t set_us, const char *tz)
    __attribute__((weak));
extern void clock_info(m80_cbor_writer_t *w) __attribute__((weak));

/* POSIX TZ for a fixed offset east of UTC (POSIX signs are inverted: UTC-8 is "XXX8"). */
static void tz_from_minutes(char *out, size_t n, int64_t tz_min)
{
    int64_t a = tz_min < 0 ? -tz_min : tz_min;
    snprintf(out, n, "LOC%c%d:%02d", tz_min > 0 ? '-' : '+', (int)(a / 60), (int)(a % 60));
}

/* A POSIX TZ string starts with a std name of >= 3 letters, or a quoted name ("<+0530>", "<-03>"), followed
 * directly by an offset ("CET-1CEST,M3.5.0,M10.5.0/3", "EST5EDT", "UTC0", "<+0530>-5:30"). IANA names
 * ("Europe/Berlin", "Etc/GMT+8") have '/' or '_' right after the first word and are not understood by newlib
 * (they would silently become UTC), so they are rejected and the device falls back to tz_min. */
static bool posix_tz_plausible(const char *tz)
{
    size_t i = 0;
    if (tz[0] == '<') {
        for (i = 1; (tz[i] >= 'A' && tz[i] <= 'Z') || (tz[i] >= 'a' && tz[i] <= 'z') || (tz[i] >= '0' && tz[i] <= '9') ||
                    tz[i] == '+' || tz[i] == '-'; i++) {}
        if (tz[i] != '>' || i < 4) return false; /* newlib wants 3..10 characters between the brackets */
        i++;
    } else {
        while ((tz[i] >= 'A' && tz[i] <= 'Z') || (tz[i] >= 'a' && tz[i] <= 'z')) i++;
        if (i < 3) return false;
    }
    return (tz[i] == '+' || tz[i] == '-' || (tz[i] >= '0' && tz[i] <= '9')) && strlen(tz) < 60;
}

/* Current local offset east of UTC in minutes, as newlib computes it from TZ. */
static int utc_offset_min(void)
{
    time_t now = time(NULL);
    struct tm lt, gt;
    localtime_r(&now, &lt);
    gmtime_r(&now, &gt);
    int days = lt.tm_yday - gt.tm_yday;
    if (lt.tm_year != gt.tm_year) days = lt.tm_year > gt.tm_year ? 1 : -1;
    return days * 1440 + (lt.tm_hour - gt.tm_hour) * 60 + (lt.tm_min - gt.tm_min);
}

static void apply_tz(const char *tz)
{
    setenv("TZ", tz, 1);
    tzset();
}

static int on_time_set(const m80_msg_t *m, m80_reply_t *r)
{
    m80_cbor_item_t v;
    uint64_t unix_ms;
    int64_t tz_min = 0;
    char tz[64] = "";
    if (m80_cbor_type(m->body) != M80_CBOR_MAP || !m80_cbor_map_get(m->body, "unix_ms", &v) ||
        !m80_cbor_get_uint(v, &unix_ms)) {
        r->err_msg = "unix_ms required";
        return M80_ERR_BAD_PAYLOAD;
    }
    if (m80_cbor_map_get(m->body, "tz_min", &v) && (!m80_cbor_get_int(v, &tz_min) || tz_min < -24 * 60 || tz_min > 24 * 60)) {
        r->err_msg = "bad tz_min";
        return M80_ERR_BAD_PAYLOAD;
    }
    if (m80_cbor_map_get(m->body, "tz", &v)) m80_cbor_get_text_buf(v, tz, sizeof tz);

    /* the wall clock just before it is set, for the clock's skew (CK1 clock_on_time_set) */
    struct timeval before;
    gettimeofday(&before, NULL);
    const bool before_valid = appstate_time_valid();
    struct timeval tv = { .tv_sec = (time_t)(unix_ms / 1000), .tv_usec = (suseconds_t)((unix_ms % 1000) * 1000) };
    settimeofday(&tv, NULL);
    bool use_rule = posix_tz_plausible(tz);
    if (use_rule) {
        apply_tz(tz);
        /* newlib falls back to UTC on strings it cannot parse; trust tz_min instead if it disagrees */
        if (utc_offset_min() == 0 && tz_min != 0) use_rule = false;
    }
    if (!use_rule) {
        tz_from_minutes(tz, sizeof tz, tz_min);
        apply_tz(tz);
    }
    appstate_set_time_valid();
    if (clock_on_time_set)
        clock_on_time_set((int64_t)before.tv_sec * 1000000 + before.tv_usec, before_valid, (int64_t)unix_ms * 1000, tz);
    ESP_LOGI(TAG, "time set: %llu ms, TZ=%s", (unsigned long long)unix_ms, tz);
    m80_cbor_map_begin(&r->w);
    m80_cbor_map_end(&r->w);
    return 0;
}

/* ---------------------------------------------------------------- INFO / REBOOT */
static int on_info(m80_reply_t *r)
{
    uint64_t sd_total, sd_free;
    board_sd_usage(&sd_total, &sd_free);
    m80_cbor_map_begin(&r->w);
    m80_cbor_kv_uint(&r->w, "uptime_ms", (uint64_t)(esp_timer_get_time() / 1000));
    m80_cbor_kv_uint(&r->w, "heap_free", heap_caps_get_free_size(MALLOC_CAP_INTERNAL));
    m80_cbor_kv_uint(&r->w, "psram_free", heap_caps_get_free_size(MALLOC_CAP_SPIRAM));
    m80_cbor_kv_uint(&r->w, "sd_total", sd_total);
    m80_cbor_kv_uint(&r->w, "sd_free", sd_free);
    m80_cbor_kv_uint(&r->w, "brightness", settings_brightness());
    m80_cbor_kv_uint(&r->w, "boot_id", settings_boot_id());
    /* safe mode (docs/contracts/safemode): consecutive unconfirmed boots (incl. this one until it is confirmed after
     * 30 s), and why the chip last reset */
    m80_cbor_kv_uint(&r->w, "boot_count", safemode_boot_count());
    m80_cbor_kv_text(&r->w, "reset_reason", safemode_reset_reason());
    /* the M-Panel trigger's samples and arming (docs/contracts/hw-align): "panel": {"early", "late", "seen", "armed"} */
    safemode_info_panel(&r->w);
    /* the clock's entry "clock" (docs/contracts/clock/ channel.md; weak: absent, INFO has none) */
    if (clock_info) clock_info(&r->w);
    /* which image runs: "<16 hex digits of the ELF SHA-256>-<profile>" (docs/protocol/chan-0-control.md) */
    m80_cbor_kv_text(&r->w, "build", services_build());
    /* extras (hosts ignore unknown keys) */
    m80_cbor_kv_text(&r->w, "fw_ver", fw_version());
    m80_cbor_kv_uint(&r->w, "pogo", appstate_pogo());
    m80_cbor_map_end(&r->w);
    return 0;
}

static safemode_restart_t s_reboot_mode;
/* The start-up screen's restart look (components/boot), by weak reference: services does not depend on boot. */
extern void boot_restarting(safemode_restart_t mode, uint32_t wait_ms) __attribute__((weak));

static void reboot_cb(void *arg)
{
    (void)arg;
    safemode_restart(s_reboot_mode); /* marks the restart as the firmware's own, then esp_restart() */
}

static int on_reboot(const m80_msg_t *m, m80_reply_t *r)
{
    char mode[16] = "normal";
    m80_cbor_item_t v;
    if (m80_cbor_type(m->body) == M80_CBOR_MAP && m80_cbor_map_get(m->body, "mode", &v) &&
        !m80_cbor_get_text_buf(v, mode, sizeof mode))
        return M80_ERR_BAD_PAYLOAD;
    safemode_restart_t want;
    if (strcmp(mode, "normal") == 0) want = SAFEMODE_RESTART_NORMAL;
    else if (strcmp(mode, "safe") == 0) want = SAFEMODE_RESTART_SAFE;             /* safe mode at the next boot */
    else if (strcmp(mode, "bootloader") == 0) want = SAFEMODE_RESTART_BOOTLOADER; /* flash mode (safemode.h) */
    else {
        r->err_msg = "mode must be \"normal\", \"safe\" or \"bootloader\"";
        return M80_ERR_BAD_PAYLOAD;
    }
    /* reply first, restart shortly after so the RSP leaves the transport. A retried REBOOT (same seq) is answered
     * from the link's duplicate cache; any other REBOOT while one is pending is acknowledged without scheduling a
     * second restart (the first one's mode stands). */
    static esp_timer_handle_t t;
    static bool pending;
    if (!pending) {
        if (!t) {
            const esp_timer_create_args_t args = { .callback = reboot_cb, .name = "reboot" };
            if (esp_timer_create(&args, &t) != ESP_OK) return M80_ERR_INTERNAL;
        }
        s_reboot_mode = want;
        if (esp_timer_start_once(t, 200 * 1000) != ESP_OK) return M80_ERR_INTERNAL;
        pending = true;
        ESP_LOGW(TAG, "reboot requested by host (mode %s)", mode);
        /* the restart look now, while the reply leaves (components/boot; weak: absent, nothing is shown) */
        if (boot_restarting) boot_restarting(want, 0);
    }
    m80_cbor_map_begin(&r->w);
    m80_cbor_map_end(&r->w);
    return 0;
}

/* ---------------------------------------------------------------- GET/SET keys owned by the control service */
static int get_fw_ver(void *ctx, const m80_msg_t *m, m80_reply_t *r)
{
    (void)ctx;
    (void)m;
    m80_cbor_put_text(&r->w, fw_version());
    return 0;
}
M80_SETTING(fw_ver, .key = "fw_ver", .get = get_fw_ver);

static int get_pogo(void *ctx, const m80_msg_t *m, m80_reply_t *r)
{
    (void)ctx;
    (void)m;
    m80_cbor_put_uint(&r->w, appstate_pogo());
    return 0;
}
M80_SETTING(pogo, .key = "pogo", .get = get_pogo);

static int get_host_id(void *ctx, const m80_msg_t *m, m80_reply_t *r)
{
    (void)ctx;
    (void)m;
    uint8_t id[APPSTATE_HOST_ID_LEN];
    if (appstate_get_host_id(id)) m80_cbor_put_bytes(&r->w, id, sizeof id);
    else m80_cbor_put_null(&r->w); /* the last HELLO carried no host_id */
    return 0;
}
M80_SETTING(link_host_id, .key = "link.host_id", .get = get_host_id);

static int get_host_name(void *ctx, const m80_msg_t *m, m80_reply_t *r)
{
    (void)ctx;
    (void)m;
    char name[64];
    appstate_get_host_name(name, sizeof name);
    m80_cbor_put_text(&r->w, name);
    return 0;
}
M80_SETTING(link_host_name, .key = "link.host_name", .get = get_host_name);

static int get_dbg_backlight(void *ctx, const m80_msg_t *m, m80_reply_t *r)
{
    (void)ctx;
    (void)m;
    m80_cbor_put_uint(&r->w, board_backlight_duty());
    return 0;
}
M80_SETTING(dbg_backlight, .key = "dbg.backlight", .get = get_dbg_backlight);

static int get_dbg_link(void *ctx, const m80_msg_t *m, m80_reply_t *r)
{
    (void)ctx;
    const m80_link_stats_t *ls = &m->link->stats;
    char host[32], ver[24];
    appstate_get_host(host, sizeof host, ver, sizeof ver);
    m80_cbor_map_begin(&r->w);
    m80_cbor_kv_bool(&r->w, "linked", appstate_linked());
    m80_cbor_kv_text(&r->w, "host", host);
    m80_cbor_kv_uint(&r->w, "rx", ls->rx_frames);
    m80_cbor_kv_uint(&r->w, "dropped", ls->rx_dropped);
    m80_cbor_kv_uint(&r->w, "tx", ls->tx_frames);
    m80_cbor_kv_uint(&r->w, "replayed", ls->rx_replayed);
    m80_cbor_kv_uint(&r->w, "boot_id", settings_boot_id());
    m80_cbor_kv_uint(&r->w, "boot_count", settings_boot_count());
    m80_cbor_map_end(&r->w);
    return 0;
}
M80_SETTING(dbg_link, .key = "dbg.link", .get = get_dbg_link);

static int get_dbg_time(void *ctx, const m80_msg_t *m, m80_reply_t *r)
{
    (void)ctx;
    (void)m;
    struct timeval tv;
    gettimeofday(&tv, NULL);
    const char *tz = getenv("TZ");
    m80_cbor_map_begin(&r->w);
    m80_cbor_kv_bool(&r->w, "valid", appstate_time_valid());
    m80_cbor_kv_uint(&r->w, "unix_ms", (uint64_t)tv.tv_sec * 1000 + (uint64_t)tv.tv_usec / 1000);
    m80_cbor_kv_text(&r->w, "tz", tz ? tz : "");
    m80_cbor_map_end(&r->w);
    return 0;
}
M80_SETTING(dbg_time, .key = "dbg.time", .get = get_dbg_time);

/* ---------------------------------------------------------------- dispatch */
static int control_handler(void *ctx, const m80_msg_t *m, m80_reply_t *r)
{
    (void)ctx;
    if (m->kind != M80_KIND_REQ) return 0; /* the host sends no control EVTs in v1 */
    switch (m->method) {
    case M_HELLO: return on_hello(m, r);
    case M_PING:
        if (m->plen) m80_cbor_put_raw(&r->w, m->payload, m->plen);
        return 0;
    case M_TIME_SET: return on_time_set(m, r);
    case M_INFO: return on_info(r);
    case M_REBOOT: return on_reboot(m, r);
    case M_SET: return m80_reg_set(m, r); /* keys: M80_SETTING registrations (m80_reg.h) */
    case M_GET: return m80_reg_get(m, r);
    case M_OPEN:
    case M_CLOSE:
        r->err_msg = "plugins not supported yet";
        return M80_ERR_UNSUPPORTED;
    default:
        return M80_ERR_UNKNOWN_METHOD;
    }
}
M80_CHANNEL(control, .chan = M80_CH_CONTROL, .name = "control", .handler = control_handler);
