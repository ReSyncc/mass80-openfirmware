/*
 * theme on the device: the ops behind theme_core (theme_internal.h) -- the LVGL lock and ui_theme_apply (the theme
 * seam), the neutral-profile theme id in NVS (namespace "theme", key "neutral"), wallpaper files and the wallpaper
 * cache on the SD card (/cache/wallpapers/), the display state (power_core_state) -- plus the boot hooks, the tick
 * and the test hook dbg.theme_act (docs/contracts/theme/README.md "Seams this contract uses").
 *
 * Tasks: the boot activation runs on the main task at M80_PHASE_SETTINGS, before the UI exists (ui_theme_apply then
 * only sets the table, so the first frame is already themed); every other activation, the tick, dbg.theme_act and
 * the report callbacks on the link task; picks and the picker on the LVGL task.
 */
#include <dirent.h>
#include <errno.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>
#include "board_pins.h"
#include "esp_log.h"
#include "esp_lvgl_port.h"
#include "esp_timer.h"
#include "freertos/FreeRTOS.h"
#include "freertos/semphr.h"
#include "freertos/task.h"
#include "m80_reg.h"
#include "nvs.h"
#include "power_core.h"
#include "theme_internal.h"

static const char *TAG = "theme";

#define NVS_NS "theme"
#define NVS_KEY "neutral"
#define WP_DIR BOARD_SD_MOUNT_POINT "/cache/wallpapers"
#define CARD_PATH_MAX 300

static SemaphoreHandle_t s_mu;
static volatile bool s_ui_ready; /* the UI is built: applying takes the LVGL lock from now on */

/* ------------------------------------------------------------------------------------------------ ops */

static void lock(void)
{
    if (s_mu) xSemaphoreTakeRecursive(s_mu, portMAX_DELAY);
}
static void unlock(void)
{
    if (s_mu) xSemaphoreGiveRecursive(s_mu);
}
/* Before the UI exists only the main task runs theme code (the boot activation): no lock is needed, or possible. */
static void apply_lock(void)
{
    if (s_ui_ready) lvgl_port_lock(0);
}
static void apply_unlock(void)
{
    if (s_ui_ready) lvgl_port_unlock();
}

static bool nvs_load(char *buf, size_t n)
{
    nvs_handle_t h;
    if (nvs_open(NVS_NS, NVS_READONLY, &h) != ESP_OK) return false; /* never stored */
    size_t len = 0;
    bool ok = false;
    if (nvs_get_str(h, NVS_KEY, NULL, &len) == ESP_OK && len > 0 && len < 4096) {
        char *tmp = malloc(len);
        if (tmp && nvs_get_str(h, NVS_KEY, tmp, &len) == ESP_OK) {
            size_t l = strnlen(tmp, n - 1); /* a longer id (not a built-in anyway) is reported cut */
            memcpy(buf, tmp, l);
            buf[l] = '\0';
            ok = true;
        }
        free(tmp);
    }
    nvs_close(h);
    return ok;
}

/* A no-computer pick of a built-in, on the LVGL task with the LVGL lock held (theme_core_pick): the write stalls the
 * UI for as long as it takes, which the log line reports (the emulator's flash model completes erases and programs at
 * once, so there it is the NVS code path alone; real NOR flash adds program and, when NVS reclaims a page, erase
 * time). */
static bool nvs_store(const char *id)
{
    const int64_t t0 = esp_timer_get_time();
    nvs_handle_t h;
    esp_err_t err = nvs_open(NVS_NS, NVS_READWRITE, &h);
    if (err == ESP_OK) {
        err = nvs_set_str(h, NVS_KEY, id);
        if (err == ESP_OK) err = nvs_commit(h);
        nvs_close(h);
    }
    if (err != ESP_OK) {
        ESP_LOGW(TAG, "neutral-profile theme not stored: %s", esp_err_to_name(err));
        return false;
    }
    ESP_LOGI(TAG, "neutral-profile theme stored: %s (%lld us on %s)", id, (long long)(esp_timer_get_time() - t0),
             pcTaskGetName(NULL));
    return true;
}

static bool display_lit(void)
{
    power_state_t s = power_core_state();
    return s == POWER_ON || s == POWER_DIM;
}

static void wp_path(char *out, size_t n, const uint8_t sha[32])
{
    static const char *const D = "0123456789abcdef";
    char hex[65];
    for (int i = 0; i < 32; i++) hex[2 * i] = D[sha[i] >> 4], hex[2 * i + 1] = D[sha[i] & 15];
    hex[64] = '\0';
    snprintf(out, n, "%s/%s", WP_DIR, hex);
}

/* /cache/wallpapers/<hex> exists and is a 480 x 480 fmt 0 image file (header and exact length). */
static bool wp_usable(const uint8_t sha[32])
{
    char path[sizeof WP_DIR + 66];
    wp_path(path, sizeof path, sha);
    struct stat st;
    if (stat(path, &st) != 0 || S_ISDIR(st.st_mode)) return false;
    FILE *f = fopen(path, "rb");
    if (!f) return false;
    uint8_t hdr[THEME_IMAGE_HEADER];
    bool ok = fread(hdr, 1, sizeof hdr, f) == sizeof hdr;
    fclose(f);
    theme_image_t im;
    return ok && theme_image_check(hdr, sizeof hdr, (uint64_t)st.st_size, &im) && theme_image_is_wallpaper(&im);
}

static size_t cache_list(size_t skip, theme_cache_name_t *names, size_t max)
{
    DIR *d = opendir(WP_DIR);
    if (!d) return 0;
    size_t seen = 0, n = 0;
    struct dirent *e;
    while (n < max && (e = readdir(d)) != NULL) {
        if (e->d_type == DT_DIR) continue;
        size_t l = strlen(e->d_name);
        if (l == 0 || l >= THEME_CACHE_NAME_MAX) continue; /* not listed (and so not counted) */
        if (seen++ < skip) continue;
        memcpy(names[n++], e->d_name, l + 1);
    }
    closedir(d);
    return n;
}

static bool cache_remove(const char *name)
{
    char path[sizeof WP_DIR + THEME_CACHE_NAME_MAX + 2];
    snprintf(path, sizeof path, "%s/%s", WP_DIR, name);
    bool ok = unlink(path) == 0;
    if (ok) ESP_LOGI(TAG, "wallpaper cache: removed %s", name);
    else ESP_LOGW(TAG, "wallpaper cache: could not remove %s (errno %d)", name, errno);
    return ok;
}

static const theme_ops_t OPS = {
    .lock = lock,
    .unlock = unlock,
    .apply_lock = apply_lock,
    .apply_unlock = apply_unlock,
    .apply = ui_theme_apply,
    .current = ui_theme_current,
    .nvs_load = nvs_load,
    .nvs_store = nvs_store,
    .sd_changed = sd_changed,
    .sd_pending = sd_pending,
    .display_lit = display_lit,
    .wp_usable = wp_usable,
    .each_section = profile_each_section,
    .cache_list = cache_list,
    .cache_remove = cache_remove,
};

/* ------------------------------------------------------------------------------------------------ hooks */

/* NVS is open; before profile_boot (M80_PHASE_SETTINGS 900), which delivers the neutral activation. */
static void theme_boot(m80_link_t *link)
{
    (void)link;
    s_mu = xSemaphoreCreateRecursiveMutex();
    theme_core_init(&OPS);
    theme_core_load_stored();
    theme_snapshot_t s;
    theme_core_snapshot(&s);
    if (s.stored_present) ESP_LOGI(TAG, "neutral-profile theme: %s", s.stored);
}
M80_INIT(theme_boot, M80_PHASE_SETTINGS, 800, theme_boot);

static void theme_ui_ready(m80_link_t *link)
{
    (void)link;
    s_ui_ready = true;
}
M80_INIT(theme_ui_ready, M80_PHASE_UI, 10, theme_ui_ready);

static void theme_tick(m80_link_t *link, uint32_t now_ms)
{
    (void)link;
    theme_core_tick(now_ms);
}
M80_TICK(theme_tick, 1000, theme_tick);

/* ------------------------------------------------------------------------------------------------ dbg.theme_act */

static uint8_t s_file[THEME_SECTION_MAX];

/* The file at `path` on the card as the profile component would hand it over. */
static profile_section_status_t read_section(const char *path, profile_section_data_t *d)
{
    char full[CARD_PATH_MAX];
    snprintf(full, sizeof full, "%s%s", BOARD_SD_MOUNT_POINT, path);
    struct stat st;
    if (stat(full, &st) != 0) return errno == ENOENT ? PROFILE_SECTION_ABSENT : PROFILE_SECTION_UNREADABLE;
    if (S_ISDIR(st.st_mode)) return PROFILE_SECTION_UNREADABLE; /* not readable as a file */
    if (st.st_size > THEME_SECTION_MAX) return PROFILE_SECTION_TOO_LARGE;
    FILE *f = fopen(full, "rb");
    if (!f) return PROFILE_SECTION_UNREADABLE;
    size_t n = fread(s_file, 1, (size_t)st.st_size, f);
    bool bad = ferror(f) || n != (size_t)st.st_size;
    fclose(f);
    if (bad) return PROFILE_SECTION_UNREADABLE;
    d->data = s_file;
    d->len = n;
    return PROFILE_SECTION_PRESENT;
}

static int set_theme_act(void *ctx, const m80_msg_t *m, m80_cbor_item_t value, m80_reply_t *r)
{
    (void)ctx;
    (void)m;
    static const char *const SRC[] = {"neutral", "cache", "sync"};
    static const char *const ST[] = {"none", "absent", "present", "too_large", "unreadable"};
    profile_source_t src;
    char path[256]; /* a device path: at most 255 bytes */
    bool has_path;
    const char *bad = NULL;
    int err = theme_act_parse(value, &src, path, sizeof path, &has_path, &bad);
    if (err) {
        r->err_msg = bad;
        return err;
    }
    profile_activation_t a = {.source = src, .has_host = src != PROFILE_SOURCE_NEUTRAL};
    profile_section_data_t d = {.status = PROFILE_SECTION_NONE};
    if (src != PROFILE_SOURCE_NEUTRAL) d.status = has_path ? read_section(path, &d) : PROFILE_SECTION_ABSENT;
    theme_core_on_activate(&a, &d); /* exactly as the profile component calls it */
    ESP_LOGI(TAG, "dbg.theme_act: %s %s -> %s", SRC[src], has_path ? path : "-", ST[d.status]);
    return 0;
}
M80_SETTING(dbg_theme_act, .key = "dbg.theme_act", .set = set_theme_act);
