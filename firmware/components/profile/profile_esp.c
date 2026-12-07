/*
 * profile on the device: the environment of the portable core (profile_internal.h) -- the SD card through FatFs, SHA-256
 * through mbedTLS, the wall clock (valid once TIME_SET arrived), a mutex for profile_active() -- installed before the
 * boot activation, and the boot recovery of interrupted profile replacements, which runs once the card is mounted and
 * before the link task handles anything (so before the first host activation). ESP-IDF only.
 *
 * The card is used from the link task (channel 7, activations) and, at boot, from the main task; the files component
 * uses it from its own worker at the same time. FatFs serialises the two per volume (FF_FS_REENTRANT); this file has
 * its own buffers and file objects, never the files component's.
 *
 * Test builds (every build but the hardware profile, and the test profile): SET dbg.profile {"halt_at": k} stops the
 * next COMMIT after its k-th mutating step -- the link task logs "test hook: COMMIT halted after step k" and waits
 * for a reset -- so the emulator tests cut the power at every step of a replacement.
 */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/time.h>
#include <time.h>
#include "appstate.h"
#include "board.h"
#include "boot_stage.h"
#include "esp_heap_caps.h"
#include "esp_log.h"
#include "esp_timer.h"
#include "esp_vfs_fat.h"
#include "ff.h"
#include "freertos/FreeRTOS.h"
#include "freertos/semphr.h"
#include "freertos/task.h"
#include "m80_reg.h"
#include "mbedtls/sha256.h"
#include "profile_internal.h"
#include "sdkconfig.h"

#if !defined(CONFIG_FATFS_LFN_HEAP) && !defined(CONFIG_FATFS_LFN_STACK)
#error "profile: FatFs long file names are required (CONFIG_FATFS_LFN_HEAP=y, firmware/sdkconfig.defaults)"
#endif

#if !defined(CONFIG_M80_LINK_TRANSPORT_USB_CDC) || defined(CONFIG_M80_SAFEMODE_DEBUG)
#define PROFILE_TEST_HOOKS 1
#else
#define PROFILE_TEST_HOOKS 0
#endif

static const char *TAG = "profile";

/* ------------------------------------------------------------------------------------------------ FatFs */

#define DRV_LEN 2 /* "N:" */

static struct {
    bool found;
    char drv[DRV_LEN + 1];
    char p1[DRV_LEN + FILES_TREE_PATH_MAX + 1];
    char p2[DRV_LEN + FILES_TREE_PATH_MAX + 1];
    FILINFO fi;
    FF_DIR dir;
    bool dir_open;
} F;

static const char *fat_path(char *buf, const char *path)
{
    size_t n = strlen(path);
    if (n > FILES_TREE_PATH_MAX) n = FILES_TREE_PATH_MAX; /* the store never passes longer paths */
    memcpy(buf, F.drv, DRV_LEN);
    memcpy(buf + DRV_LEN, path, n);
    buf[DRV_LEN + n] = 0;
    return buf;
}

static int map_fr(FRESULT r)
{
    switch (r) {
    case FR_OK: return FILES_OK;
    case FR_NO_FILE:
    case FR_NO_PATH: return FILES_E_NOENT;
    case FR_EXIST: return FILES_E_EXIST;
    case FR_DENIED: return FILES_E_DENIED;
    case FR_INVALID_NAME: return FILES_E_INVAL;
    case FR_NOT_READY:
    case FR_NOT_ENABLED:
    case FR_NO_FILESYSTEM:
    case FR_INVALID_DRIVE: return FILES_E_NOMEDIA;
    default: return FILES_E_IO;
    }
}

/* Creating an entry fails with FR_DENIED when no cluster is left for it. */
static int map_create(FRESULT r) { return r == FR_DENIED ? FILES_E_NOSPC : map_fr(r); }

static int fs_mounted(void *ctx)
{
    (void)ctx;
    return board_sd_mounted() && F.found ? FILES_OK : FILES_E_NOMEDIA;
}

static int fs_stat(void *ctx, const char *path, files_stat_t *st)
{
    (void)ctx;
    FRESULT r = f_stat(fat_path(F.p1, path), &F.fi);
    if (r != FR_OK) return map_fr(r);
    st->dir = (F.fi.fattrib & AM_DIR) != 0;
    st->size = st->dir ? 0 : (uint64_t)F.fi.fsize;
    st->mtime = 0;
    return FILES_OK;
}

/* FIL holds the sector buffer FatFs hands to the SD driver: DMA-capable memory. */
static FIL *fil_alloc(void)
{
    FIL *f = heap_caps_malloc(sizeof(FIL), MALLOC_CAP_DMA | MALLOC_CAP_INTERNAL | MALLOC_CAP_CACHE_ALIGNED);
    return f ? f : malloc(sizeof(FIL));
}

static int fs_open_read(void *ctx, const char *path, void **out, uint64_t *size)
{
    (void)ctx;
    FIL *f = fil_alloc();
    if (!f) return FILES_E_IO;
    FRESULT r = f_open(f, fat_path(F.p1, path), FA_READ);
    if (r != FR_OK) {
        free(f);
        return map_fr(r);
    }
    *size = f_size(f);
    *out = f;
    return FILES_OK;
}

static int fs_open_write(void *ctx, const char *path, void **out)
{
    (void)ctx;
    FIL *f = fil_alloc();
    if (!f) return FILES_E_IO;
    FRESULT r = f_open(f, fat_path(F.p1, path), FA_WRITE | FA_CREATE_ALWAYS);
    if (r != FR_OK) {
        free(f);
        return map_create(r);
    }
    *out = f;
    return FILES_OK;
}

static int fs_read(void *ctx, void *fh, uint64_t off, uint8_t *buf, size_t n, size_t *got)
{
    (void)ctx;
    FIL *f = fh;
    *got = 0;
    if (off > 0xFFFFFFFFull) return FILES_OK;
    if (f_tell(f) != (FSIZE_t)off) {
        FRESULT r = f_lseek(f, (FSIZE_t)off);
        if (r != FR_OK) return map_fr(r);
    }
    UINT br = 0;
    FRESULT r = f_read(f, buf, (UINT)n, &br);
    if (r != FR_OK) return map_fr(r);
    *got = br;
    return FILES_OK;
}

static int fs_write(void *ctx, void *fh, const uint8_t *buf, size_t n)
{
    (void)ctx;
    UINT bw = 0;
    FRESULT r = f_write((FIL *)fh, buf, (UINT)n, &bw);
    if (r != FR_OK) return map_fr(r);
    return bw == n ? FILES_OK : FILES_E_NOSPC; /* a short write: the card is full */
}

static int fs_close(void *ctx, void *fh)
{
    (void)ctx;
    FRESULT r = f_close((FIL *)fh);
    free(fh);
    return map_fr(r);
}

static int fs_opendir(void *ctx, const char *path, void **d)
{
    (void)ctx;
    if (F.dir_open) return FILES_E_IO; /* the store never nests directory scans */
    FRESULT r = f_opendir(&F.dir, fat_path(F.p1, path));
    if (r != FR_OK) return map_fr(r);
    F.dir_open = true;
    *d = &F.dir;
    return FILES_OK;
}

static int fs_readdir(void *ctx, void *d, files_dirent_t *e)
{
    (void)ctx;
    FRESULT r = f_readdir((FF_DIR *)d, &F.fi);
    if (r != FR_OK) return map_fr(r);
    if (F.fi.fname[0] == 0) return 0;
    size_t n = strnlen(F.fi.fname, sizeof F.fi.fname);
    if (n > FILES_NAME_MAX) n = FILES_NAME_MAX;
    memcpy(e->name, F.fi.fname, n);
    e->name[n] = 0;
    e->dir = (F.fi.fattrib & AM_DIR) != 0;
    e->size = e->dir ? 0 : (uint64_t)F.fi.fsize;
    e->mtime = 0;
    return 1;
}

static void fs_closedir(void *ctx, void *d)
{
    (void)ctx;
    f_closedir((FF_DIR *)d);
    F.dir_open = false;
}

static int fs_mkdir(void *ctx, const char *path)
{
    (void)ctx;
    return map_create(f_mkdir(fat_path(F.p1, path)));
}

static int fs_remove(void *ctx, const char *path)
{
    (void)ctx;
    return map_fr(f_unlink(fat_path(F.p1, path)));
}

static int fs_rename(void *ctx, const char *from, const char *to)
{
    (void)ctx;
    return map_create(f_rename(fat_path(F.p1, from), fat_path(F.p2, to)));
}

static int fs_space(void *ctx, uint64_t *free_bytes, uint32_t *cluster)
{
    (void)ctx;
    FATFS *fs;
    DWORD nclst;
    FRESULT r = f_getfree(F.drv, &nclst, &fs);
    if (r != FR_OK) return map_fr(r);
#if FF_MAX_SS != FF_MIN_SS
    uint32_t ss = fs->ssize;
#else
    uint32_t ss = FF_MAX_SS;
#endif
    *cluster = (uint32_t)fs->csize * ss;
    *free_bytes = (uint64_t)nclst * *cluster;
    return FILES_OK;
}

static const files_fs_t s_fs = {
    .mounted = fs_mounted, .stat = fs_stat, .open_read = fs_open_read, .open_write = fs_open_write,
    .read = fs_read, .write = fs_write, .close = fs_close, .opendir = fs_opendir, .readdir = fs_readdir,
    .closedir = fs_closedir, .mkdir = fs_mkdir, .remove = fs_remove, .rename = fs_rename, .space = fs_space,
};

/* The FatFs drive of the card mounted at BOARD_SD_MOUNT_POINT (the VFS does not expose it): the mounted volume whose
 * size is the card's -- reading only. */
static void fat_find_drive(void)
{
    uint64_t total = 0, free_bytes = 0;
    if (!board_sd_mounted() || esp_vfs_fat_info(BOARD_SD_MOUNT_POINT, &total, &free_bytes) != ESP_OK) return;
    for (int d = 0; d < FF_VOLUMES && d < 10; d++) {
        char drv[DRV_LEN + 1];
        snprintf(drv, sizeof drv, "%d:", d);
        FATFS *fs;
        DWORD nclst;
        if (f_getfree(drv, &nclst, &fs) != FR_OK) continue;
#if FF_MAX_SS != FF_MIN_SS
        uint64_t ss = fs->ssize;
#else
        uint64_t ss = FF_MAX_SS;
#endif
        if ((uint64_t)(fs->n_fatent - 2) * fs->csize * ss != total) continue;
        memcpy(F.drv, drv, sizeof drv);
        F.found = true;
        return;
    }
    ESP_LOGE(TAG, "SD card mounted at %s but not found among the FatFs drives", BOARD_SD_MOUNT_POINT);
}

/* ------------------------------------------------------------------------------------------------ SHA-256 */

/* At most 512 bytes per update: the ESP32-P4 SHA accelerator feeds longer runs by DMA, which cannot read every buffer
 * and which emu/ does not model (as in the files component). */
#define SHA_SLICE 512

static mbedtls_sha256_context s_sha;

static void sha_start(void *ctx)
{
    mbedtls_sha256_init(ctx);
    mbedtls_sha256_starts(ctx, 0);
}

static void sha_update(void *ctx, const uint8_t *d, size_t n)
{
    while (n) {
        size_t k = n > SHA_SLICE ? SHA_SLICE : n;
        mbedtls_sha256_update(ctx, d, k);
        d += k;
        n -= k;
    }
}

static void sha_finish(void *ctx, uint8_t out[32])
{
    mbedtls_sha256_finish(ctx, out);
    mbedtls_sha256_free(ctx);
}

static const files_hash_t s_hash = { .ctx = &s_sha, .start = sha_start, .update = sha_update, .finish = sha_finish };

/* ------------------------------------------------------------------------------------------------ env */

static StaticSemaphore_t s_mu_buf;
static SemaphoreHandle_t s_mu;

static void env_lock(void *ctx)
{
    (void)ctx;
    if (s_mu) xSemaphoreTake(s_mu, portMAX_DELAY);
}

static void env_unlock(void *ctx)
{
    (void)ctx;
    if (s_mu) xSemaphoreGive(s_mu);
}

static bool env_clock_valid(void *ctx)
{
    (void)ctx;
    return appstate_time_valid();
}

static uint64_t env_now_s(void *ctx)
{
    (void)ctx;
    struct timeval tv;
    gettimeofday(&tv, NULL);
    return tv.tv_sec > 0 ? (uint64_t)tv.tv_sec : 0;
}

/* dbg.profile is read on the link task, which runs every COMMIT and activation: its stack's high-water mark. */
static uint32_t env_stack_free(void *ctx)
{
    (void)ctx;
    return (uint32_t)uxTaskGetStackHighWaterMark(NULL); /* bytes (ESP-IDF stacks are counted in bytes) */
}

/* The boot activation is the start-up stage "profile" (components/boot): the start-up screen's ring shows it. */
static void env_boot_stage(void *ctx, bool done)
{
    (void)ctx;
    if (done) boot_stage_done(BOOT_STAGE_PROFILE);
    else boot_stage_start(BOOT_STAGE_PROFILE);
}

#if PROFILE_TEST_HOOKS
static void env_halt(void *ctx, unsigned step)
{
    (void)ctx;
    ESP_LOGW(TAG, "test hook: COMMIT halted after step %u (waiting for a reset)", step);
    for (;;) vTaskDelay(portMAX_DELAY);
}
#endif

/* Before the boot activation (profile_boot, M80_PHASE_SETTINGS 900). */
static void profile_esp_env(m80_link_t *link)
{
    (void)link;
    s_mu = xSemaphoreCreateMutexStatic(&s_mu_buf);
    const profile_env_t env = {
        .fs = &s_fs, .hash = &s_hash, .clock_valid = env_clock_valid, .now_s = env_now_s,
        .lock = env_lock, .unlock = env_unlock, .stack_free = env_stack_free, .boot_stage = env_boot_stage,
#if PROFILE_TEST_HOOKS
        .halt = env_halt,
#endif
    };
    profile_global_install(&env);
}
M80_INIT(profile_esp_env, M80_PHASE_SETTINGS, 100, profile_esp_env);

/* The card is mounted, the link task not started: finish or roll back interrupted replacements, clear staging. */
static void profile_esp_link(m80_link_t *link)
{
    (void)link;
    fat_find_drive();
    profile_core_t *c = profile_global();
    if (!profile_store_present(&c->store)) {
        ESP_LOGI(TAG, "no SD card: neutral profile only");
        return;
    }
    const int64_t t0 = esp_timer_get_time();
    profile_core_recover(c);
    const int n = profile_store_scan(&c->store, c->scan, PROFILE_SCAN_MAX);
    ESP_LOGI(TAG, "%d cached profile(s) on the card (boot check %lld ms)", n < 0 ? 0 : n,
             (long long)((esp_timer_get_time() - t0) / 1000));
}
M80_INIT(profile_esp_link, M80_PHASE_LINK, 500, profile_esp_link);
