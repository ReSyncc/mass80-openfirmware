/*
 * Image files (imaging_file.c): the header check against the theme contract's fixtures (docs/contracts/theme/
 * fixtures/image_fmt0/1/2.json, as imaging_fixtures.h) and the acceptance list of docs/contracts/imaging/README.md
 * ("Header check host tests"), the read behind imaging_file_load and the background loader's read -- on real files
 * in a temporary directory.
 */
#define _POSIX_C_SOURCE 200809L
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>
#include "imaging_fixtures.h"
#include "imaging_internal.h"
#include "tiny_test.h"

static char g_dir[256];

static const char *tmp_dir(void)
{
    if (!g_dir[0]) {
        const char *t = getenv("TMPDIR");
        snprintf(g_dir, sizeof g_dir, "%s/imaging-host-%ld", t && *t ? t : "/tmp", (long)getpid());
        mkdir(g_dir, 0700);
    }
    return g_dir;
}

/* Write n bytes to <tmp>/<name>; the path in a static buffer (one at a time). */
static const char *put(const char *name, const uint8_t *data, size_t n)
{
    static char path[512];
    snprintf(path, sizeof path, "%s/%s", tmp_dir(), name);
    FILE *f = fopen(path, "wb");
    if (!f) return path;
    if (n) fwrite(data, 1, n, f);
    fclose(f);
    return path;
}

static uint8_t *image(uint16_t w, uint16_t h, uint8_t fmt, size_t *len)
{
    static const uint8_t per[3] = {2, 3, 1};
    *len = IMAGING_HEADER + (size_t)w * h * per[fmt > 2 ? 0 : fmt];
    uint8_t *b = calloc(1, *len + 1);
    memcpy(b, "M80I", 4);
    b[4] = (uint8_t)w, b[5] = (uint8_t)(w >> 8), b[6] = (uint8_t)h, b[7] = (uint8_t)(h >> 8), b[8] = fmt;
    for (size_t i = IMAGING_HEADER; i < *len; i++) b[i] = (uint8_t)(i * 7 + 3);
    return b;
}

static uint32_t expand565(uint16_t v)
{
    uint32_t r = v >> 11, g = (v >> 5) & 63, b = v & 31;
    return ((r << 3 | r >> 2) << 16) | ((g << 2 | g >> 4) << 8) | (b << 3 | b >> 2);
}

static void test_header_rules_on_the_fixtures(void)
{
    CHECK_EQ_INT(IMAGING_FX_IMAGE_COUNT, 3);
    for (int i = 0; i < IMAGING_FX_IMAGE_COUNT; i++) {
        const imaging_fx_image_t *f = &IMAGING_FX_IMAGES[i];
        CHECK_EQ_INT(f->fmt, i);
        imaging_hdr_t h;
        CHECK(imaging_hdr_parse(f->file, f->len, f->len, &h));
        CHECK_EQ_INT(h.w, f->w);
        CHECK_EQ_INT(h.h, f->h);
        CHECK_EQ_INT(h.fmt, f->fmt);
        CHECK_EQ_INT(IMAGING_HEADER + imaging_hdr_pixel_bytes(&h), f->len);
        CHECK(!imaging_hdr_parse(f->file, f->len, f->len - 1, &h));
        CHECK(!imaging_hdr_parse(f->file, f->len, f->len + 1, &h));
        CHECK(!imaging_hdr_parse(f->file, 11, f->len, &h));
        CHECK(!imaging_hdr_parse(NULL, 0, 0, &h));
    }
}

/* README "Acceptance tests", firmware: the fixtures pass imaging_file_check with their w, h, fmt; wrong magic, one
 * byte short or long, w 0 and 481, fmt 3 and a valid 4 x 4 file checked as 480 x 480 fail. */
static void test_file_check(void)
{
    for (int i = 0; i < IMAGING_FX_IMAGE_COUNT; i++) {
        const imaging_fx_image_t *f = &IMAGING_FX_IMAGES[i];
        const char *p = put(f->name, f->file, f->len);
        CHECK(imaging_file_check(p, f->w, f->h, f->fmt));
        CHECK(!imaging_file_check(p, 480, 480, f->fmt));        /* a valid 4 x 4 file checked as 480 x 480 */
        CHECK(!imaging_file_check(p, f->w, f->h, (uint8_t)((f->fmt + 1) % 3)));
        CHECK(!imaging_file_check(p, (uint16_t)(f->w + 1), f->h, f->fmt));
        CHECK(!imaging_file_check(p, f->w, (uint16_t)(f->h - 1), f->fmt));
        p = put("short", f->file, f->len - 1);                    /* one byte short */
        CHECK(!imaging_file_check(p, f->w, f->h, f->fmt));
        uint8_t big[64];
        memcpy(big, f->file, f->len);
        big[f->len] = 0;
        p = put("long", big, f->len + 1);                         /* one byte long */
        CHECK(!imaging_file_check(p, f->w, f->h, f->fmt));
        memcpy(big, f->file, f->len);
        big[0] = 'm';                                             /* wrong magic */
        p = put("magic", big, f->len);
        CHECK(!imaging_file_check(p, f->w, f->h, f->fmt));
        memcpy(big, f->file, f->len);
        big[8] = 3;                                               /* fmt 3 */
        p = put("fmt3", big, f->len);
        CHECK(!imaging_file_check(p, f->w, f->h, 3));
        CHECK(!imaging_file_check(p, f->w, f->h, f->fmt));
    }
    size_t n;
    uint8_t *b = image(0, 4, 0, &n);                              /* w 0 (a 12-byte file: the length fits) */
    CHECK(!imaging_file_check(put("w0", b, n), 0, 4, 0));
    free(b);
    b = image(481, 4, 0, &n);                                     /* w 481, at its exact length */
    CHECK(!imaging_file_check(put("w481", b, n), 481, 4, 0));
    free(b);
    b = image(4, 481, 2, &n);                                     /* h 481 */
    CHECK(!imaging_file_check(put("h481", b, n), 4, 481, 2));
    free(b);
    b = image(480, 480, 0, &n);                                   /* the largest sides are fine */
    CHECK(imaging_file_check(put("w480", b, n), 480, 480, 0));
    free(b);
    char missing[300];
    snprintf(missing, sizeof missing, "%s/nothing-here", tmp_dir());
    CHECK(!imaging_file_check(missing, 4, 4, 0));
    CHECK(!imaging_file_check(tmp_dir(), 4, 4, 0));               /* a directory */
    CHECK(!imaging_file_check(NULL, 4, 4, 0));
    CHECK(!imaging_file_check(put("empty", NULL, 0), 4, 4, 0));
}

static int g_allocs, g_frees;
static size_t g_alloc_limit = (size_t)-1;
static void *t_alloc(size_t n)
{
    if (n > g_alloc_limit) return NULL;
    g_allocs++;
    return malloc(n);
}
static void t_free(void *p)
{
    if (p) g_frees++;
    free(p);
}

static void test_file_read(void)
{
    for (int i = 0; i < IMAGING_FX_IMAGE_COUNT; i++) {
        const imaging_fx_image_t *f = &IMAGING_FX_IMAGES[i];
        const char *p = put(f->name, f->file, f->len);
        imaging_hdr_t h = {0};
        uint8_t *buf = NULL;
        size_t cap = 0;
        g_allocs = g_frees = 0;
        CHECK(imaging_file_read(p, 4, 4, &h, &buf, &cap, t_alloc, t_free));
        CHECK_EQ_INT(h.w, 4);
        CHECK_EQ_INT(h.h, 4);
        CHECK_EQ_INT(h.fmt, f->fmt);
        CHECK_EQ_INT(cap, f->len - IMAGING_HEADER);
        CHECK_EQ_INT(g_allocs, 1);
        CHECK_MEM(buf, cap, f->file + IMAGING_HEADER, f->len - IMAGING_HEADER);
        for (unsigned px = 0; px < 16; px++) { /* the pixels the fixture decodes to */
            if (f->rgb888) CHECK_EQ_INT(expand565((uint16_t)(buf[2 * px] | buf[2 * px + 1] << 8)), f->rgb888[px]);
            if (f->alpha) CHECK_EQ_INT(buf[(f->fmt == 1 ? 32 : 0) + px], f->alpha[px]);
        }
        uint8_t *same = buf;
        CHECK(imaging_file_read(p, 480, 480, &h, &buf, &cap, t_alloc, t_free)); /* reused: large enough */
        CHECK(buf == same);
        CHECK_EQ_INT(g_allocs, 1);
        imaging_hdr_t h2 = {9, 9, 9};
        CHECK(!imaging_file_read(p, 3, 4, &h2, &buf, &cap, t_alloc, t_free)); /* wider than allowed */
        CHECK(!imaging_file_read(p, 4, 3, &h2, &buf, &cap, t_alloc, t_free));
        CHECK(buf == same && h2.w == 9 && h2.fmt == 9);
        free(buf);
    }
    /* a larger file replaces a small buffer (the old one freed); no memory or a missing file change nothing */
    size_t n;
    uint8_t *b = image(20, 10, 1, &n);
    const char *p = put("bigger", b, n);
    uint8_t *buf = malloc(16);
    size_t cap = 16;
    imaging_hdr_t h = {0};
    g_allocs = g_frees = 0;
    g_alloc_limit = 100;
    CHECK(!imaging_file_read(p, 480, 480, &h, &buf, &cap, t_alloc, t_free));
    CHECK_EQ_INT(cap, 16);
    CHECK_EQ_INT(h.w, 0);
    g_alloc_limit = (size_t)-1;
    uint8_t *old = buf;
    CHECK(imaging_file_read(p, 480, 480, &h, &buf, &cap, t_alloc, t_free));
    CHECK(buf != old);
    CHECK_EQ_INT(cap, 20 * 10 * 3);
    CHECK_EQ_INT(g_frees, 1);
    CHECK_MEM(buf, cap, b + IMAGING_HEADER, n - IMAGING_HEADER);
    char missing[300];
    snprintf(missing, sizeof missing, "%s/nothing-here", tmp_dir());
    uint8_t *keep = buf;
    CHECK(!imaging_file_read(missing, 480, 480, &h, &buf, &cap, t_alloc, t_free));
    CHECK(buf == keep && cap == 20 * 10 * 3);
    CHECK(imaging_file_read(p, 480, 480, &h, &buf, &cap, NULL, NULL)); /* reusing needs no allocator */
    CHECK(buf == keep && cap == 20 * 10 * 3);
    free(buf);
    free(b);
}

static int g_asked;
static bool cancel_after(void *ctx)
{
    g_asked++;
    return g_asked >= *(int *)ctx;
}

static void test_background_read(void)
{
    size_t n;
    uint8_t *b = image(480, 480, 0, &n);
    CHECK_EQ_INT(n, IMAGING_BG_FILE);
    CHECK_EQ_INT(n, 460812);
    uint8_t *dst = malloc(IMAGING_BG_FILE);
    const char *p = put("bg", b, n);
    memset(dst, 0, IMAGING_BG_FILE);
    CHECK_EQ_INT(imaging_bg_read(p, dst, 32 * 1024, NULL, NULL), IMAGING_LOAD_OK);
    CHECK_MEM(dst, IMAGING_BG_FILE, b, n);
    memset(dst, 0, IMAGING_BG_FILE);
    CHECK_EQ_INT(imaging_bg_read(p, dst, 512, NULL, NULL), IMAGING_LOAD_OK); /* any multiple of a sector */
    CHECK_MEM(dst, IMAGING_BG_FILE, b, n);
    /* cancelled after the 3rd chunk: asked after each, never after the last */
    int after = 3;
    g_asked = 0;
    CHECK_EQ_INT(imaging_bg_read(p, dst, 32 * 1024, cancel_after, &after), IMAGING_LOAD_CANCELLED);
    CHECK_EQ_INT(g_asked, 3);
    after = 1000;
    g_asked = 0;
    CHECK_EQ_INT(imaging_bg_read(p, dst, 32 * 1024, cancel_after, &after), IMAGING_LOAD_OK);
    CHECK_EQ_INT(g_asked, 14); /* 15 chunks of 32 KiB (the last one 2,060 bytes) */
    CHECK_EQ_INT(imaging_bg_read(p, dst, 100, NULL, NULL), IMAGING_LOAD_FAILED); /* not a sector multiple */
    CHECK_EQ_INT(imaging_bg_read(p, NULL, 32 * 1024, NULL, NULL), IMAGING_LOAD_FAILED);
    /* one byte short (460,811), one long, a fmt 1 file, 479 wide, wrong magic, missing: FAILED */
    CHECK_EQ_INT(imaging_bg_read(put("short", b, n - 1), dst, 32 * 1024, NULL, NULL), IMAGING_LOAD_FAILED);
    uint8_t *l = malloc(n + 1);
    memcpy(l, b, n);
    l[n] = 0;
    CHECK_EQ_INT(imaging_bg_read(put("long", l, n + 1), dst, 32 * 1024, NULL, NULL), IMAGING_LOAD_FAILED);
    free(l);
    size_t n1;
    uint8_t *f1 = image(480, 480, 1, &n1);
    CHECK_EQ_INT(imaging_bg_read(put("fmt1", f1, n1), dst, 32 * 1024, NULL, NULL), IMAGING_LOAD_FAILED);
    f1[8] = 0; /* fmt 0 header on the fmt 1 length */
    CHECK_EQ_INT(imaging_bg_read(put("fmt1b", f1, n), dst, 32 * 1024, NULL, NULL), IMAGING_LOAD_OK);
    f1[8] = 1; /* fmt 1 header on the background length: the length rule fails */
    CHECK_EQ_INT(imaging_bg_read(put("fmt1c", f1, n), dst, 32 * 1024, NULL, NULL), IMAGING_LOAD_FAILED);
    free(f1);
    b[4] = 0xdf; /* 479 wide */
    CHECK_EQ_INT(imaging_bg_read(put("w479", b, n), dst, 32 * 1024, NULL, NULL), IMAGING_LOAD_FAILED);
    b[4] = 0xe0;
    b[1] = 'x';
    CHECK_EQ_INT(imaging_bg_read(put("magic", b, n), dst, 32 * 1024, NULL, NULL), IMAGING_LOAD_FAILED);
    char missing[300];
    snprintf(missing, sizeof missing, "%s/nothing-here", tmp_dir());
    CHECK_EQ_INT(imaging_bg_read(missing, dst, 32 * 1024, NULL, NULL), IMAGING_LOAD_FAILED);
    CHECK_EQ_INT(imaging_bg_read(tmp_dir(), dst, 32 * 1024, NULL, NULL), IMAGING_LOAD_FAILED);
    free(dst);
    free(b);
}

static void test_paths_and_hex(void)
{
    imaging_file_t f = {.has = true, .dir = IMAGING_DIR_WALLPAPERS};
    for (int i = 0; i < 32; i++) f.sha[i] = (uint8_t)(0xA0 + i);
    char hex[65], path[160];
    imaging_hex(f.sha, hex);
    CHECK_STR(hex, "a0a1a2a3a4a5a6a7a8a9aaabacadaeafb0b1b2b3b4b5b6b7b8b9babbbcbdbebf");
    imaging_file_path(&f, "/sdcard", path, sizeof path);
    CHECK_STR(path, "/sdcard/cache/wallpapers/a0a1a2a3a4a5a6a7a8a9aaabacadaeafb0b1b2b3b4b5b6b7b8b9babbbcbdbebf");
    f.dir = IMAGING_DIR_MEDIA;
    imaging_file_path(&f, "", path, sizeof path);
    CHECK_STR(path, "/cache/media/a0a1a2a3a4a5a6a7a8a9aaabacadaeafb0b1b2b3b4b5b6b7b8b9babbbcbdbebf");
}

static void cleanup(void)
{
    static const char *const NAMES[] = {"image_fmt0", "image_fmt1", "image_fmt2", "short", "long", "magic", "fmt3",
                                        "w0", "w481", "h481", "w480", "empty", "bigger", "bg", "fmt1", "fmt1b",
                                        "fmt1c", "w479"};
    char p[512];
    for (size_t i = 0; i < sizeof NAMES / sizeof NAMES[0]; i++) {
        snprintf(p, sizeof p, "%s/%s", tmp_dir(), NAMES[i]);
        unlink(p);
    }
    rmdir(tmp_dir());
}

TT_SUITE(run_imaging_file_tests, 1000)
{
    RUN(test_header_rules_on_the_fixtures);
    RUN(test_file_check);
    RUN(test_file_read);
    RUN(test_background_read);
    RUN(test_paths_and_hex);
    cleanup();
}
