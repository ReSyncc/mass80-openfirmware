/*
 * imaging on the device (docs/contracts/imaging/README.md "On the device: the Home background", seam S3): the ops
 * behind imaging_core (imaging_internal.h) -- the two PSRAM background buffers, the loader task reading the card, the
 * LVGL image object behind Home and its 250 ms timer, the theme-fw selection -- plus imaging.h and dbg.imaging.
 *
 * Tasks: requests, commits and the timer on the LVGL task (or with the LVGL lock held: dbg.imaging's SET on the link
 * task); loads on imaging's own task ("imaging", priority 2: below the files worker 3, the LVGL task 4 and the link
 * task 5; 4 KB of stack); dbg.imaging's GET on the link task. The core's state has its own mutex (a leaf).
 *
 * Memory: two background buffers in PSRAM, each the whole 460,812-byte file (the 12-byte header in place, then the
 * 460,800 pixel bytes the image draws from), 128-byte aligned so that the card's DMA reads every whole sector straight
 * into them (the ESP32-P4's SDMMC can DMA to PSRAM when the buffer is cache-line aligned; a misaligned read would fall
 * back to one sector per command). Allocated on the first request that needs a load, never freed.
 */
#include <stdlib.h>
#include <string.h>
#include "board_pins.h"
#include "esp_heap_caps.h"
#include "esp_log.h"
#include "esp_lvgl_port.h"
#include "esp_timer.h"
#include "freertos/FreeRTOS.h"
#include "freertos/semphr.h"
#include "freertos/task.h"
#include "imaging.h"
#include "imaging_internal.h"
#include "m80_reg.h"
#include "theme_wallpaper.h"
#include "ui_screen.h"

static const char *TAG = "imaging";

_Static_assert((int)IMAGING_MODE_NONE == (int)IMAGING_BG_NONE &&
                   (int)IMAGING_MODE_WALLPAPER == (int)IMAGING_BG_WALLPAPER &&
                   (int)IMAGING_MODE_ARTWORK == (int)IMAGING_BG_ARTWORK,
               "imaging_internal.h modes differ from imaging.h");
_Static_assert((int)IMAGING_ST_IDLE == (int)IMAGING_IDLE && (int)IMAGING_ST_PENDING == (int)IMAGING_PENDING &&
                   (int)IMAGING_ST_READY == (int)IMAGING_READY && (int)IMAGING_ST_FAILED == (int)IMAGING_FAILED,
               "imaging_internal.h statuses differ from imaging.h");

#define TASK_STACK 4096
#define TASK_PRIO 2
#define BUF_ALIGN 128              /* >= the PSRAM cache line (64 or 128 on the ESP32-P4) */
#define READ_CHUNK (32 * 1024)     /* per read() call: the FatFs volume lock is released between chunks */
#define POLL_MS UI_REFRESH_MS      /* 250 ms */

static SemaphoreHandle_t s_mu;
static TaskHandle_t s_task;
static uint8_t *s_buf[2];          /* PSRAM: the whole file; pixels from + IMAGING_HEADER */
static lv_image_dsc_t s_dsc[2];
static lv_obj_t *s_img, *s_page;   /* the background object and its page (LVGL task) */
static lv_timer_t *s_timer;

/* ------------------------------------------------------------------------------------------------ ops */

/* A descriptor whose pixels changed leaves LVGL's image caches (the contract's lv_image_cache_drop). Both caches are
 * off in this build (CONFIG_LV_CACHE_DEF_SIZE and CONFIG_LV_IMAGE_HEADER_CACHE_DEF_CNT are 0), so this is nothing
 * today; it is the safeguard if they are turned on (they take their own lock: imaging_file_load runs on any task). */
static void cache_drop(const lv_image_dsc_t *dsc)
{
    if (dsc->data && (lv_image_cache_is_enabled() || lv_image_header_cache_is_enabled())) lv_image_cache_drop(dsc);
}

static void lock(void) { xSemaphoreTake(s_mu, portMAX_DELAY); }
static void unlock(void) { xSemaphoreGive(s_mu); }

static uint32_t now_ms(void) { return (uint32_t)(esp_timer_get_time() / 1000); }

static bool alloc(void)
{
    const size_t before = heap_caps_get_free_size(MALLOC_CAP_SPIRAM);
    for (int b = 0; b < 2; b++) s_buf[b] = heap_caps_aligned_alloc(BUF_ALIGN, IMAGING_BG_FILE, MALLOC_CAP_SPIRAM);
    if (!s_buf[0] || !s_buf[1]) {
        heap_caps_free(s_buf[0]);
        heap_caps_free(s_buf[1]);
        s_buf[0] = s_buf[1] = NULL;
        ESP_LOGE(TAG, "no PSRAM for the background buffers (2 x %u bytes, %u free): no image will be shown",
                 (unsigned)IMAGING_BG_FILE, (unsigned)before);
        return false;
    }
    for (int b = 0; b < 2; b++) {
        s_dsc[b] = (lv_image_dsc_t){
            .header = {.magic = LV_IMAGE_HEADER_MAGIC, .cf = LV_COLOR_FORMAT_RGB565, .w = IMAGING_BG_SIDE,
                       .h = IMAGING_BG_SIDE, .stride = IMAGING_BG_SIDE * 2},
            .data_size = IMAGING_BG_PIXELS,
            .data = s_buf[b] + IMAGING_HEADER,
        };
    }
    ESP_LOGI(TAG, "background buffers: 2 x %u bytes of PSRAM (%u -> %u free)", (unsigned)IMAGING_BG_FILE,
             (unsigned)before, (unsigned)heap_caps_get_free_size(MALLOC_CAP_SPIRAM));
    return true;
}

static void wake(void)
{
    if (s_task) xTaskNotifyGive(s_task);
}

static int load(const imaging_file_t *f, int buf, bool (*cancelled)(void *ctx), void *ctx)
{
    char path[sizeof BOARD_SD_MOUNT_POINT + 96];
    imaging_file_path(f, BOARD_SD_MOUNT_POINT, path, sizeof path);
    const int64_t t0 = esp_timer_get_time();
    const int res = imaging_bg_read(path, s_buf[buf], READ_CHUNK, cancelled, ctx);
    char hex[65];
    imaging_hex(f->sha, hex);
    hex[8] = '\0';
    static const char *const RES[] = {"loaded", "failed", "cancelled"};
    ESP_LOGI(TAG, "%s %s/%s... in %lld ms (stack left %u)", RES[res],
             f->dir == IMAGING_DIR_MEDIA ? "media" : "wallpapers", hex,
             (long long)((esp_timer_get_time() - t0) / 1000), (unsigned)uxTaskGetStackHighWaterMark(NULL));
    return res;
}

/* The loader task: a request that commits by itself is settled -- run the timer now rather than within 250 ms. */
static void loaded(void)
{
    if (!s_timer) return;
    if (lvgl_port_lock(0)) {
        lv_timer_ready(s_timer);
        lvgl_port_unlock();
    }
    lvgl_port_task_wake(LVGL_PORT_EVENT_USER, NULL);
}

/* LVGL task: the drawn background changed. One invalidation of the whole page: one full repaint (none while
 * rendering is paused; waking redraws the screen with what is set here). */
static void draw(int buf)
{
    if (!s_img) return;
    if (buf < 0) {
        lv_obj_add_flag(s_img, LV_OBJ_FLAG_HIDDEN);
    } else {
        cache_drop(&s_dsc[buf]); /* the buffer was reloaded since it was last drawn */
        lv_image_set_src(s_img, &s_dsc[buf]);
        lv_obj_remove_flag(s_img, LV_OBJ_FLAG_HIDDEN);
    }
    lv_obj_invalidate(s_page);
}

static void loader_task(void *arg)
{
    (void)arg;
    for (;;) {
        while (imaging_core_work()) {
        }
        ulTaskNotifyTake(pdTRUE, portMAX_DELAY);
    }
}

static void start(void)
{
    if (s_task) return;
    if (xTaskCreate(loader_task, "imaging", TASK_STACK, NULL, TASK_PRIO, &s_task) != pdPASS) {
        s_task = NULL;
        ESP_LOGE(TAG, "no loader task: no image will be shown");
    }
}

static const imaging_ops_t OPS = {
    .lock = lock,
    .unlock = unlock,
    .wp_selected = theme_wallpaper_selected,
    .wp_gen = theme_wallpaper_gen,
    .now_ms = now_ms,
    .alloc = alloc,
    .wake = wake,
    .load = load,
    .loaded = loaded,
    .draw = draw,
    .start = start,
};

/* ------------------------------------------------------------------------------------------------ hooks */

/* Before the UI is built (home-fw's create() may request at once); the loader task starts at M80_PHASE_LINK
 * (imaging_start, imaging_core.c's boot hook) and picks up what was requested before. */
static void imaging_boot(m80_link_t *link)
{
    (void)link;
    s_mu = xSemaphoreCreateMutex();
    imaging_core_init(s_mu ? &OPS : NULL);
    if (!s_mu) ESP_LOGE(TAG, "no mutex: no image will be shown");
}
M80_INIT(imaging_boot, M80_PHASE_SETTINGS, 1000, imaging_boot);

static void poll_cb(lv_timer_t *t)
{
    (void)t;
    imaging_core_poll();
}

static void imaging_ui(m80_link_t *link)
{
    (void)link;
    s_timer = lv_timer_create(poll_cb, POLL_MS, NULL); /* LVGL lock held */
}
M80_INIT(imaging_ui, M80_PHASE_UI, 1000, imaging_ui);

/* ------------------------------------------------------------------------------------------------ imaging.h */

lv_obj_t *imaging_bg_create(lv_obj_t *page)
{
    if (s_img) {
        if (page != s_page) ESP_LOGW(TAG, "imaging_bg_create: called again for another page (ignored)");
        return s_img;
    }
    s_img = lv_image_create(page);
    s_page = page;
    lv_obj_add_flag(s_img, LV_OBJ_FLAG_HIDDEN); /* first: placing a hidden object invalidates nothing */
    lv_obj_remove_flag(s_img, LV_OBJ_FLAG_CLICKABLE);
    lv_obj_remove_flag(s_img, LV_OBJ_FLAG_SCROLLABLE);
    lv_obj_add_flag(s_img, LV_OBJ_FLAG_IGNORE_LAYOUT);
    lv_obj_set_pos(s_img, 0, 0);
    lv_obj_set_size(s_img, IMAGING_BG_SIDE, IMAGING_BG_SIDE);
    if (lv_obj_get_index(s_img) != 0) lv_obj_move_to_index(s_img, 0); /* behind everything Home draws */
    const int buf = imaging_core_drawn_buf(); /* something committed before the object existed */
    if (buf >= 0) {
        lv_image_set_src(s_img, &s_dsc[buf]);
        lv_obj_remove_flag(s_img, LV_OBJ_FLAG_HIDDEN);
    }
    return s_img;
}

void imaging_bg_request(imaging_bg_mode_t mode, const uint8_t sha[32]) { imaging_core_request((int)mode, sha, false); }

imaging_status_t imaging_bg_status(void) { return (imaging_status_t)imaging_core_status(); }

bool imaging_bg_commit(void) { return imaging_core_commit(); }

bool imaging_bg_on_image(void) { return imaging_core_on_image(); }

static void *psram_alloc(size_t n) { return heap_caps_malloc(n ? n : 1, MALLOC_CAP_SPIRAM); }

bool imaging_file_load(const char *path, uint16_t max_w, uint16_t max_h, imaging_img_t *img)
{
    if (!img) return false;
    imaging_hdr_t h;
    uint8_t *buf = img->buf;
    size_t cap = img->cap;
    if (!imaging_file_read(path, max_w, max_h, &h, &buf, &cap, psram_alloc, heap_caps_free)) return false;
    static const lv_color_format_t CF[3] = {LV_COLOR_FORMAT_RGB565, LV_COLOR_FORMAT_RGB565A8, LV_COLOR_FORMAT_A8};
    img->buf = buf;
    img->cap = cap;
    cache_drop(&img->dsc); /* the consumer's descriptor now names other pixels */
    img->dsc = (lv_image_dsc_t){
        .header = {.magic = LV_IMAGE_HEADER_MAGIC, .cf = CF[h.fmt], .w = h.w, .h = h.h,
                   .stride = (uint32_t)h.w * (h.fmt == 2 ? 1 : 2)},
        .data_size = imaging_hdr_pixel_bytes(&h),
        .data = buf,
    };
    return true;
}

void imaging_img_free(imaging_img_t *img)
{
    if (!img) return;
    cache_drop(&img->dsc);
    heap_caps_free(img->buf);
    memset(img, 0, sizeof *img);
}

/* ------------------------------------------------------------------------------------------------ dbg.imaging */

static int get_dbg_imaging(void *ctx, const m80_msg_t *m, m80_reply_t *r)
{
    (void)ctx, (void)m;
    imaging_core_dbg(&r->w);
    return 0;
}

/* The Home page, for the test hook while nothing has created the background (home-fw calls imaging_bg_create from
 * Home's create()): the pager's first page (Home has the lowest order, UI_ORDER_HOME). LVGL lock held. */
static lv_obj_t *find_home_page(lv_obj_t *obj, int depth)
{
    if (lv_obj_check_type(obj, &lv_tileview_class)) return lv_obj_get_child(obj, 0);
    if (depth == 0) return NULL;
    const uint32_t n = lv_obj_get_child_count(obj);
    for (uint32_t i = 0; i < n; i++) {
        lv_obj_t *p = find_home_page(lv_obj_get_child(obj, (int32_t)i), depth - 1);
        if (p) return p;
    }
    return NULL;
}

/* SET {"mode", "sha"?}: request that background and commit it as soon as it is loaded, outside home-fw (imaging-fw's
 * emulator tests). Until home-fw creates the background object, the first SET creates it on the Home page. */
static int set_dbg_imaging(void *ctx, const m80_msg_t *m, m80_cbor_item_t value, m80_reply_t *r)
{
    (void)ctx, (void)m;
    int mode;
    uint8_t sha[32];
    bool has_sha;
    const char *bad = NULL;
    int err = imaging_dbg_parse(value, &mode, sha, &has_sha, &bad);
    if (err) {
        r->err_msg = bad;
        return err;
    }
    if (!lvgl_port_lock(1000)) return M80_ERR_BUSY;
    if (!s_img) {
        lv_obj_t *home = find_home_page(lv_display_get_screen_active(NULL), 3);
        if (home) imaging_bg_create(home);
        else ESP_LOGW(TAG, "dbg.imaging: no Home page to draw on");
    }
    imaging_core_request(mode, has_sha ? sha : NULL, true);
    (void)imaging_core_commit(); /* settled at once (nothing to load); else the timer commits it once loaded */
    lvgl_port_unlock();
    return 0;
}
M80_SETTING(dbg_imaging, .key = "dbg.imaging", .get = get_dbg_imaging, .set = set_dbg_imaging);
