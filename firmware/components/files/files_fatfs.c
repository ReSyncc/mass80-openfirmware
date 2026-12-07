/*
 * The files core's filesystem (FatFs, directly: listing needs sizes without a stat per entry, and FatFs reports full
 * cards and existing targets precisely) and SHA-256 (mbedTLS). Runs on the files worker task only.
 *
 * The card is mounted by board_sd_mount() through the VFS at BOARD_SD_MOUNT_POINT; FatFs addresses it by drive
 * number ("0:"), which the VFS does not expose, so files_fatfs_init() finds the mounted FatFs drive whose size is
 * the card's -- reading only: booting never writes to the card.
 */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include "files_backend.h"
#include "board.h"
#include "esp_heap_caps.h"
#include "esp_log.h"
#include "esp_vfs_fat.h"
#include "ff.h"
#include "mbedtls/sha256.h"
#include "sdkconfig.h"

/* Names must reach the card exactly as the host sent them (files_path.c only accepts such names). */
#if !defined(CONFIG_FATFS_LFN_HEAP) && !defined(CONFIG_FATFS_LFN_STACK)
#error "files: FatFs long file names are required: CONFIG_FATFS_LFN_HEAP=y (firmware/sdkconfig.defaults; delete firmware/sdkconfig so the defaults apply)"
#endif
#if !defined(CONFIG_FATFS_API_ENCODING_UTF_8)
#error "files: CONFIG_FATFS_API_ENCODING_UTF_8=y is required (firmware/sdkconfig.defaults; delete firmware/sdkconfig so the defaults apply)"
#endif

static const char *TAG = "files.fat";

#define DRV_LEN 2 /* "N:" */

static struct {
    bool found;
    bool counted;          /* free clusters counted since boot (not taken from FSINFO) */
    char drv[DRV_LEN + 1];
    char p1[DRV_LEN + FILES_TREE_PATH_MAX + 1];
    char p2[DRV_LEN + FILES_TREE_PATH_MAX + 1];
    FILINFO fi;
    FF_DIR dir;
    bool dir_open;
} F;

/* "0:" + device path */
static const char *fat_path(char *buf, const char *path)
{
    size_t n = strlen(path);
    if (n > FILES_TREE_PATH_MAX) n = FILES_TREE_PATH_MAX; /* callers never pass longer paths */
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

/* Creating an entry fails with FR_DENIED when no cluster is left for it (a full card or root directory). */
static int map_create(FRESULT r) { return r == FR_DENIED ? FILES_E_NOSPC : map_fr(r); }

/* FAT timestamps are local time (get_fattime() uses the TZ that TIME_SET applied); mktime() undoes that. */
static uint64_t fat_to_unix(WORD fdate, WORD ftime)
{
    unsigned month = (fdate >> 5) & 0x0F, day = fdate & 0x1F;
    if (month < 1 || month > 12 || day == 0) return 0; /* no (valid) timestamp */
    struct tm t = {
        .tm_year = ((fdate >> 9) & 0x7F) + 80, .tm_mon = ((fdate >> 5) & 0x0F) - 1, .tm_mday = fdate & 0x1F,
        .tm_hour = (ftime >> 11) & 0x1F, .tm_min = (ftime >> 5) & 0x3F, .tm_sec = (ftime & 0x1F) * 2, .tm_isdst = -1,
    };
    time_t u = mktime(&t);
    return u < 0 ? 0 : (uint64_t)u;
}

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
    st->mtime = fat_to_unix(F.fi.fdate, F.fi.ftime);
    return FILES_OK;
}

/* FIL holds a sector buffer FatFs hands to the SD driver: keep it in DMA-capable memory. */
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
    if (off > 0xFFFFFFFFull) return FILES_OK; /* beyond any FAT file */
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
    return bw == n ? FILES_OK : FILES_E_NOSPC; /* a short write means the card is full */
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
    if (F.dir_open) return FILES_E_IO; /* the core never nests directory scans */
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
    e->mtime = fat_to_unix(F.fi.fdate, F.fi.ftime);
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
    FRESULT r = f_mkdir(fat_path(F.p1, path));
    if (r == FR_OK && strcmp(path, FILES_STAGING) == 0) f_chmod(F.p1, AM_HID, AM_HID); /* hidden on computers */
    return map_create(r);
}

static int fs_remove(void *ctx, const char *path)
{
    (void)ctx;
    return map_fr(f_unlink(fat_path(F.p1, path)));
}

/* Components of a valid device path ("/" has none). */
static int path_depth(const char *p)
{
    int d = 0;
    for (const char *s = p; *s; s++) d += *s == '/';
    return p[1] ? d : 0;
}

/* The first cluster of the directory at a device path (FILES_E_NOENT, among others, if it is not a directory). */
static int dir_cluster(const char *path, DWORD *cl)
{
    FF_DIR d;
    FRESULT r = f_opendir(&d, fat_path(F.p1, path));
    if (r != FR_OK) return map_fr(r);
    *cl = d.obj.sclust;
    f_closedir(&d);
    return FILES_OK;
}

/* f_rename() moves a directory into its own subtree if asked to, which cuts the subtree off the card (unreachable, its
 * clusters lost). The core refuses `to` inside `from` by name; this refuses it by identity, so that a short-name alias
 * ("/WALLPA~1/x" for "/wallpapers/x") cannot get round it: the directory at from's depth on to's path must not be
 * `from` itself. (A `to` no deeper than `from` cannot be inside it.) */
static int rename_loops(const char *from, const char *to)
{
    int d = path_depth(from);
    if (path_depth(to) <= d) return FILES_OK;
    DWORD cf, ct;
    int e = dir_cluster(from, &cf);
    if (e == FILES_E_NOENT) return FILES_OK; /* a file (FR_NO_PATH): nothing can be inside it */
    if (e) return e;
    char pre[FILES_PATH_MAX + 1];
    size_t i = 0;
    for (int k = 0; to[i]; i++)
        if (to[i] == '/' && ++k == d + 1) break; /* to[0..i): to's first d components */
    memcpy(pre, to, i);
    pre[i] = 0;
    e = dir_cluster(pre, &ct);
    if (e) return e;
    return ct == cf ? FILES_E_LOOP : FILES_OK;
}

static int fs_rename(void *ctx, const char *from, const char *to)
{
    (void)ctx;
    int e = rename_loops(from, to);
    if (e) return e;
    /* a target that is `from` under another case is the same entry: FatFs renames it (f_rename: "same object") */
    return map_create(f_rename(fat_path(F.p1, from), fat_path(F.p2, to)));
}

/* Names compare as FatFs compares long names: each UTF-16 unit upper-cased with ff_wtoupper (ffunicode.c). */
static uint32_t fs_upcase(void *ctx, uint32_t cp)
{
    (void)ctx;
    return (uint32_t)ff_wtoupper((DWORD)cp);
}

static int fs_space(void *ctx, uint64_t *free_bytes, uint32_t *cluster)
{
    (void)ctx;
    FATFS *fs;
    DWORD nclst;
    FRESULT r = f_getfree(F.drv, &nclst, &fs);
    if (r != FR_OK) return map_fr(r);
    if (!F.counted) {
        /* FatFs trusts the free-cluster count in FSINFO, which some tools that write cards (and power losses) leave
         * stale; count once per boot (a scan of the FAT, on this worker task), FatFs keeps it current afterwards */
        F.counted = true;
        fs->free_clst = 0xFFFFFFFF;
        r = f_getfree(F.drv, &nclst, &fs);
        if (r != FR_OK) return map_fr(r);
    }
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
    .upcase = fs_upcase,
};

const files_fs_t *files_fatfs(void) { return &s_fs; }

void files_fatfs_init(void)
{
    uint64_t total = 0, free_bytes = 0;
    if (!board_sd_mounted() || esp_vfs_fat_info(BOARD_SD_MOUNT_POINT, &total, &free_bytes) != ESP_OK) return;
    for (int d = 0; d < FF_VOLUMES && d < 10; d++) {
        char drv[DRV_LEN + 1];
        snprintf(drv, sizeof drv, "%d:", d);
        FATFS *fs;
        DWORD nclst;
        if (f_getfree(drv, &nclst, &fs) != FR_OK) continue; /* not mounted */
#if FF_MAX_SS != FF_MIN_SS
        uint64_t ss = fs->ssize;
#else
        uint64_t ss = FF_MAX_SS;
#endif
        if ((uint64_t)(fs->n_fatent - 2) * fs->csize * ss != total) continue; /* another FAT volume */
        memcpy(F.drv, drv, sizeof drv);
        F.found = true;
        ESP_LOGI(TAG, "SD card is FatFs drive %s", F.drv);
        return;
    }
    ESP_LOGE(TAG, "SD card mounted at %s but not found among the FatFs drives", BOARD_SD_MOUNT_POINT);
}

/* ------------------------------------------------------------------------------------------------ SHA-256 */

/* The ESP32-P4 SHA accelerator hashes runs longer than 512 bytes by DMA, which cannot read every buffer (PSRAM
 * alignment) and is not modelled by emu/; at most 512 bytes per update keep mbedTLS on the CPU-fed block mode. */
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

const files_hash_t *files_sha256(void) { return &s_hash; }
