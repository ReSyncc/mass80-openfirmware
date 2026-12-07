/*
 * media on the device (docs/contracts/media/README.md "On the device: the media widget"): the ops under media_core
 * (media_core.h) -- the lock, the clocks, the link state, the two cover images in PSRAM (imaging_file_load, seam S3),
 * the background check (imaging_file_check), COMMANDs over the link, the failed toast (sd_toast), the card's
 * /cache/media/ -- and the registrations: the clean-up at start, the HELLO hook, the link tick, GET dbg.media and the
 * widget's diagnostics GET dbg.media_ui.
 *
 * Tasks: the boot hook on the main task (M80_PHASE_SETTINGS: the card is mounted, the link is not open yet); STATE,
 * HELLO, the tick, the COMMAND answers and both GETs on the link task (card I/O included: one 14,124-byte cover read
 * and two header reads per STATE with artwork, the clean-up's deletions after a new track); the widget on the LVGL task
 * (media_widget.c), which never touches the card. The core's lock is a leaf (a static FreeRTOS mutex).
 *
 * Memory: the two cover images, 2 x 14,112 bytes of PSRAM, allocated by imaging_file_load on their first load and
 * reused (never freed); nothing else outside static RAM.
 */
#include <dirent.h>
#include <stdio.h>
#include <string.h>
#include <sys/time.h>
#include <unistd.h>
#include "appstate.h"
#include "board.h"
#include "board_pins.h"
#include "esp_log.h"
#include "esp_timer.h"
#include "freertos/FreeRTOS.h"
#include "freertos/semphr.h"
#include "hello_codec.h"
#include "imaging.h"
#include "m80_reg.h"
#include "media_core.h"
#include "media_esp.h"
#include "sd_rows.h"

static const char *TAG = "media";

#define CACHE_DIR BOARD_SD_MOUNT_POINT "/cache/media"

static SemaphoreHandle_t s_mu;
static StaticSemaphore_t s_mu_buf;
static imaging_img_t s_cover[2]; /* written by the link task (a load), read by the LVGL task (the pinned one) */

/* ------------------------------------------------------------------------------------------------ ops */

static void lock(void)
{
    if (s_mu) xSemaphoreTake(s_mu, portMAX_DELAY);
}

static void unlock(void)
{
    if (s_mu) xSemaphoreGive(s_mu);
}

void media_esp_now(media_clock_t *c)
{
    struct timeval tv;
    gettimeofday(&tv, NULL);
    c->mono_ms = (uint64_t)(esp_timer_get_time() / 1000);
    c->wall_ms = tv.tv_sec > 0 ? (uint64_t)tv.tv_sec * 1000u + (uint64_t)(tv.tv_usec / 1000) : 0;
    c->wall_valid = appstate_time_valid() && tv.tv_sec > 0;
}

static bool linked(void) { return appstate_linked(); }

static void path_of(const uint8_t sha[MEDIA_HASH], char *out, size_t n)
{
    static const char HEX[] = "0123456789abcdef";
    char hex[2 * MEDIA_HASH + 1];
    for (int i = 0; i < MEDIA_HASH; i++) hex[2 * i] = HEX[sha[i] >> 4], hex[2 * i + 1] = HEX[sha[i] & 15];
    hex[2 * MEDIA_HASH] = '\0';
    snprintf(out, n, "%s/%s", CACHE_DIR, hex);
}

static bool cover_load(const uint8_t sha[MEDIA_HASH], int buf)
{
    char p[sizeof CACHE_DIR + 2 * MEDIA_HASH + 2];
    path_of(sha, p, sizeof p);
    /* exactly 84 x 84 fmt 0 (channel.md "Device rules"); the load itself takes anything up to 84 x 84 */
    if (!imaging_file_check(p, MEDIA_COVER_SIDE, MEDIA_COVER_SIDE, 0)) return false;
    return imaging_file_load(p, MEDIA_COVER_SIDE, MEDIA_COVER_SIDE, &s_cover[buf & 1]);
}

static bool bg_check(const uint8_t sha[MEDIA_HASH])
{
    char p[sizeof CACHE_DIR + 2 * MEDIA_HASH + 2];
    path_of(sha, p, sizeof p);
    return imaging_file_check(p, MEDIA_BG_SIDE, MEDIA_BG_SIDE, 0);
}

static void on_answer(void *ctx, int kind, const uint8_t *payload, size_t plen)
{
    media_core_answer((int)(intptr_t)ctx, kind, payload, plen); /* (link task) */
}

static int request(const uint8_t *payload, size_t n, uint32_t timeout_ms, int slot)
{
    m80_link_t *l = m80_reg_link();
    if (!l) return -1;
    return m80_link_request(l, MEDIA_CHAN, MEDIA_M_COMMAND, payload, n, timeout_ms, on_answer, (void *)(intptr_t)slot);
}

static void toast(const char *text) { sd_toast(SD_TOAST_FAILED, text); }

static int cache_scan(bool (*fn)(void *ctx, const char *name), void *ctx)
{
    if (!board_sd_mounted()) return -1;
    DIR *d = opendir(CACHE_DIR);
    if (!d) return -1;
    int n = 0;
    for (struct dirent *e; (e = readdir(d)) != NULL;) {
        if (e->d_type == DT_DIR) continue; /* (a folder inside is not ours: left alone) */
        n++;
        if (!fn(ctx, e->d_name)) break;
    }
    closedir(d);
    return n;
}

static bool cache_remove(const char *name)
{
    char p[sizeof CACHE_DIR + 258];
    snprintf(p, sizeof p, "%s/%s", CACHE_DIR, name);
    return unlink(p) == 0;
}

static const media_ops_t OPS = {
    .lock = lock,
    .unlock = unlock,
    .now = media_esp_now,
    .linked = linked,
    .cover_load = cover_load,
    .bg_check = bg_check,
    .request = request,
    .toast = toast,
    .cache_scan = cache_scan,
    .cache_remove = cache_remove,
};

const lv_image_dsc_t *media_esp_cover(int buf)
{
    if (buf < 0 || buf > 1 || !s_cover[buf].buf) return NULL;
    return &s_cover[buf].dsc;
}

/* ------------------------------------------------------------------------------------------------ hooks */

/* At start, once the card is mounted and before the link (README "Cache clean-up", decision M6): the folder is
 * emptied, so nothing of an earlier session is ever shown. */
static void media_boot(m80_link_t *link)
{
    (void)link;
    s_mu = xSemaphoreCreateMutexStatic(&s_mu_buf);
    media_core_init(&OPS);
    const int64_t t0 = esp_timer_get_time();
    const int n = media_core_cache_clear();
    if (n > 0)
        ESP_LOGI(TAG, "/cache/media emptied at start: %d file%s deleted in %lld ms", n, n == 1 ? "" : "s",
                 (long long)((esp_timer_get_time() - t0) / 1000));
}
M80_INIT(media_boot, M80_PHASE_SETTINGS, 1000, media_boot);

/* Every HELLO (a new session, another computer): this computer's state goes (no widget until the next STATE). */
static void media_hello(m80_link_t *link, const struct m80_hello_req *req)
{
    (void)link, (void)req;
    media_core_hello();
}
M80_ON_HELLO(media_hello, 1000, media_hello);

/* The link task, at most every M80_TICK_MS: the link lost (15 s without a frame) discards the state; queued
 * COMMANDs go out; a clean-up owed after a new track runs. */
static void media_tick(m80_link_t *link, uint32_t now_ms)
{
    (void)link, (void)now_ms;
    media_core_tick();
}
M80_TICK(media_tick, 1000, media_tick);

static int get_dbg_media(void *ctx, const m80_msg_t *m, m80_reply_t *r)
{
    (void)ctx, (void)m;
    media_core_dbg(&r->w);
    return 0;
}
M80_SETTING(dbg_media, .key = "dbg.media", .get = get_dbg_media);

static int get_dbg_media_ui(void *ctx, const m80_msg_t *m, m80_reply_t *r)
{
    (void)ctx, (void)m;
    media_core_ui_dbg(&r->w);
    return 0;
}
M80_SETTING(dbg_media_ui, .key = "dbg.media_ui", .get = get_dbg_media_ui);
