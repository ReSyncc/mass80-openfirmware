/*
 * A fake device under media_core for the host tests: settable clocks and link state, image files by hash (cover /
 * background usable or not), captured COMMAND requests and toasts, a /cache/media/ folder as a list of names in
 * directory order. Each test file includes it (static: one instance per file) and calls fake_setup().
 */
#pragma once
#include <stdio.h>
#include <string.h>
#include "m80_cbor.h"
#include "media_core.h"

#define FAKE_FILES 96
#define FAKE_REQS 16
#define FAKE_TOASTS 16

static __attribute__((unused)) struct {
    media_clock_t clock;
    bool linked;
    /* image files by hash: usable as a cover / as a background */
    int n_files;
    struct { uint8_t sha[MEDIA_HASH]; bool cover, bg; } file[16];
    int cover_loads[2];          /* loads into each buffer */
    int last_load_buf;
    /* COMMAND requests */
    int n_reqs;
    struct { uint8_t payload[64]; size_t n; int slot; uint32_t timeout; } req[FAKE_REQS];
    bool refuse_requests;
    /* toasts */
    int n_toasts;
    char toast[FAKE_TOASTS][96];
    /* the cache folder */
    bool no_folder;
    int n_dir;
    char dir[FAKE_FILES][72];
    int removes;
} F;

static inline void fake_lock(void) {}
static inline void fake_unlock(void) {}
static inline void fake_now(media_clock_t *c) { *c = F.clock; }
static inline bool fake_linked(void) { return F.linked; }

static inline int fake_file(const uint8_t sha[MEDIA_HASH])
{
    for (int i = 0; i < F.n_files; i++)
        if (memcmp(F.file[i].sha, sha, MEDIA_HASH) == 0) return i;
    return -1;
}

static inline bool fake_cover_load(const uint8_t sha[MEDIA_HASH], int buf)
{
    F.cover_loads[buf & 1]++;
    F.last_load_buf = buf;
    const int i = fake_file(sha);
    return i >= 0 && F.file[i].cover;
}

static inline bool fake_bg_check(const uint8_t sha[MEDIA_HASH])
{
    const int i = fake_file(sha);
    return i >= 0 && F.file[i].bg;
}

static inline int fake_request(const uint8_t *payload, size_t n, uint32_t timeout_ms, int slot)
{
    if (F.refuse_requests || F.n_reqs >= FAKE_REQS || n > sizeof F.req[0].payload) return -1;
    memcpy(F.req[F.n_reqs].payload, payload, n);
    F.req[F.n_reqs].n = n;
    F.req[F.n_reqs].slot = slot;
    F.req[F.n_reqs].timeout = timeout_ms;
    return 0x100 + F.n_reqs++;
}

static inline void fake_toast(const char *text)
{
    if (F.n_toasts < FAKE_TOASTS) snprintf(F.toast[F.n_toasts++], sizeof F.toast[0], "%s", text);
}

static inline int fake_scan(bool (*fn)(void *ctx, const char *name), void *ctx)
{
    if (F.no_folder) return -1;
    int n = 0;
    for (int i = 0; i < F.n_dir; i++) {
        n++;
        if (!fn(ctx, F.dir[i])) break;
    }
    return n;
}

static inline bool fake_remove(const char *name)
{
    for (int i = 0; i < F.n_dir; i++) {
        if (strcmp(F.dir[i], name) == 0) {
            memmove(F.dir[i], F.dir[i + 1], (size_t)(F.n_dir - i - 1) * sizeof F.dir[0]);
            F.n_dir--;
            F.removes++;
            return true;
        }
    }
    return false;
}

static __attribute__((unused)) const media_ops_t FAKE_OPS = {
    .lock = fake_lock, .unlock = fake_unlock, .now = fake_now, .linked = fake_linked,
    .cover_load = fake_cover_load, .bg_check = fake_bg_check, .request = fake_request, .toast = fake_toast,
    .cache_scan = fake_scan, .cache_remove = fake_remove,
};

static inline void fake_setup(void)
{
    memset(&F, 0, sizeof F);
    F.linked = true;
    F.clock.mono_ms = 100000;
    F.last_load_buf = -1;
    media_core_init(&FAKE_OPS);
}

static inline void fake_add_file(const uint8_t sha[MEDIA_HASH], bool cover, bool bg)
{
    memcpy(F.file[F.n_files].sha, sha, MEDIA_HASH);
    F.file[F.n_files].cover = cover;
    F.file[F.n_files].bg = bg;
    F.n_files++;
}

static inline void fake_hex(const uint8_t sha[MEDIA_HASH], char out[2 * MEDIA_HASH + 1])
{
    static const char HEX[] = "0123456789abcdef";
    for (int i = 0; i < MEDIA_HASH; i++) out[2 * i] = HEX[sha[i] >> 4], out[2 * i + 1] = HEX[sha[i] & 15];
    out[2 * MEDIA_HASH] = '\0';
}

static inline void fake_dir_add(const char *name)
{
    snprintf(F.dir[F.n_dir++], sizeof F.dir[0], "%s", name);
}

static inline bool fake_dir_has(const char *name)
{
    for (int i = 0; i < F.n_dir; i++)
        if (strcmp(F.dir[i], name) == 0) return true;
    return false;
}

/* ---- payloads: a map written key by key ---- */
typedef struct {
    uint8_t buf[1024];
    m80_cbor_writer_t w;
} pl_t;

static inline void pl_begin(pl_t *p)
{
    m80_cbor_writer_init(&p->w, p->buf, sizeof p->buf);
    m80_cbor_map_begin(&p->w);
}

static inline m80_cbor_item_t pl_end(pl_t *p)
{
    m80_cbor_map_end(&p->w);
    m80_cbor_item_t it = {0};
    const int n = m80_cbor_writer_finish(&p->w);
    if (n > 0) m80_cbor_parse(p->buf, (size_t)n, &it);
    return it;
}

static inline m80_cbor_item_t item_of(const uint8_t *b, size_t n)
{
    m80_cbor_item_t it = {0};
    m80_cbor_parse(b, n, &it);
    return it;
}
