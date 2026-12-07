/*
 * Image files on the card (docs/contracts/theme/README.md "Image files"; docs/contracts/imaging/README.md seam S3):
 * the header rules, imaging_file_check, the read behind imaging_file_load and the background loader's read. POSIX
 * file calls only (open / fstat / read), so the same code runs on the device (ESP-IDF's VFS over FatFs) and in the host
 * tests (test_host/test_imaging_file.c). Portable: no ESP-IDF, no LVGL.
 */
#define _POSIX_C_SOURCE 200809L
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>
#include "imaging_internal.h"

static uint16_t rd16(const uint8_t *p) { return (uint16_t)(p[0] | (p[1] << 8)); }

size_t imaging_hdr_pixel_bytes(const imaging_hdr_t *h)
{
    static const uint8_t per_px[3] = {2, 3, 1};
    return h->fmt > 2 ? 0 : (size_t)h->w * h->h * per_px[h->fmt];
}

bool imaging_hdr_parse(const uint8_t *hdr, size_t n, uint64_t file_len, imaging_hdr_t *out)
{
    if (!hdr || n < IMAGING_HEADER || memcmp(hdr, "M80I", 4) != 0) return false;
    imaging_hdr_t h = {.w = rd16(hdr + 4), .h = rd16(hdr + 6), .fmt = hdr[8]}; /* bytes 9-11 reserved, ignored */
    if (h.w < 1 || h.w > IMAGING_SIDE_MAX || h.h < 1 || h.h > IMAGING_SIDE_MAX || h.fmt > 2) return false;
    if (file_len != IMAGING_HEADER + (uint64_t)imaging_hdr_pixel_bytes(&h)) return false;
    if (out) *out = h;
    return true;
}

/* n bytes from fd into dst, through short reads; false on an error or the end of the file. */
static bool read_all(int fd, uint8_t *dst, size_t n)
{
    while (n > 0) {
        ssize_t r = read(fd, dst, n);
        if (r < 0 && errno == EINTR) continue;
        if (r <= 0) return false;
        dst += r;
        n -= (size_t)r;
    }
    return true;
}

/* Open path as a regular file: the descriptor and its length, or -1. */
static int open_file(const char *path, uint64_t *len)
{
    if (!path) return -1;
    int fd = open(path, O_RDONLY);
    if (fd < 0) return -1;
    struct stat st;
    if (fstat(fd, &st) != 0 || !S_ISREG(st.st_mode) || st.st_size < 0) {
        close(fd);
        return -1;
    }
    *len = (uint64_t)st.st_size;
    return fd;
}

/* Open path and check its header: the descriptor (positioned after the header) and the header, or -1. */
static int open_image(const char *path, imaging_hdr_t *h)
{
    uint64_t len;
    int fd = open_file(path, &len);
    if (fd < 0) return -1;
    uint8_t hdr[IMAGING_HEADER];
    if (!read_all(fd, hdr, sizeof hdr) || !imaging_hdr_parse(hdr, sizeof hdr, len, h)) {
        close(fd);
        return -1;
    }
    return fd;
}

bool imaging_file_check(const char *path, uint16_t w, uint16_t h, uint8_t fmt)
{
    imaging_hdr_t hd;
    int fd = open_image(path, &hd);
    if (fd < 0) return false;
    close(fd);
    return hd.w == w && hd.h == h && hd.fmt == fmt;
}

bool imaging_file_read(const char *path, uint16_t max_w, uint16_t max_h, imaging_hdr_t *hdr, uint8_t **buf,
                       size_t *cap, void *(*alloc_fn)(size_t n), void (*free_fn)(void *p))
{
    if (!hdr || !buf || !cap) return false;
    imaging_hdr_t h;
    int fd = open_image(path, &h);
    if (fd < 0) return false;
    if (h.w > max_w || h.h > max_h) {
        close(fd);
        return false;
    }
    const size_t need = imaging_hdr_pixel_bytes(&h);
    uint8_t *dst = *buf;
    const bool fresh = !dst || *cap < need;
    if (fresh) {
        dst = alloc_fn ? alloc_fn(need) : NULL;
        if (!dst) {
            close(fd);
            return false;
        }
    }
    const bool ok = read_all(fd, dst, need);
    close(fd);
    if (!ok) {
        if (fresh && free_fn) free_fn(dst);
        return false;
    }
    if (fresh) {
        if (*buf && free_fn) free_fn(*buf);
        *buf = dst;
        *cap = need;
    }
    *hdr = h;
    return true;
}

int imaging_bg_read(const char *path, uint8_t *dst, size_t chunk, bool (*cancelled)(void *ctx), void *ctx)
{
    if (!dst || chunk < 512) return IMAGING_LOAD_FAILED;
    uint64_t len;
    int fd = open_file(path, &len);
    if (fd < 0) return IMAGING_LOAD_FAILED;
    int res = IMAGING_LOAD_OK;
    if (len != IMAGING_BG_FILE) res = IMAGING_LOAD_FAILED;
    for (size_t off = 0; res == IMAGING_LOAD_OK && off < IMAGING_BG_FILE;) {
        const size_t n = IMAGING_BG_FILE - off < chunk ? IMAGING_BG_FILE - off : chunk;
        if (!read_all(fd, dst + off, n)) {
            res = IMAGING_LOAD_FAILED;
            break;
        }
        if (off == 0) { /* the header, before reading on: magic, sides and fmt as a background needs them */
            imaging_hdr_t h;
            if (!imaging_hdr_parse(dst, n, len, &h) || h.w != IMAGING_BG_SIDE || h.h != IMAGING_BG_SIDE ||
                h.fmt != 0) {
                res = IMAGING_LOAD_FAILED;
                break;
            }
        }
        off += n;
        if (off < IMAGING_BG_FILE && cancelled && cancelled(ctx)) res = IMAGING_LOAD_CANCELLED;
    }
    close(fd);
    return res;
}

void imaging_hex(const uint8_t sha[32], char out[65])
{
    static const char D[] = "0123456789abcdef";
    for (int i = 0; i < 32; i++) {
        out[2 * i] = D[sha[i] >> 4];
        out[2 * i + 1] = D[sha[i] & 15];
    }
    out[64] = '\0';
}

void imaging_file_path(const imaging_file_t *f, const char *root, char *out, size_t n)
{
    char hex[65];
    imaging_hex(f->sha, hex);
    snprintf(out, n, "%s/cache/%s/%s", root ? root : "", f->dir == IMAGING_DIR_MEDIA ? "media" : "wallpapers", hex);
}
