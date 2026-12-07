/*
 * Shared by the deck host tests: fake core ops that record what the core sends and shows (INPUT, PAGE, toasts; a
 * switch makes the sender's queue "full"), an in-memory card for the icon loader and the clean-up (deck_fs_t: one-pass
 * listings, counted calls, injectable read errors and a hook run inside a read), and helpers to activate sections.
 * Header-only (static functions), so every test file has its own copy and nothing collides in the one host_tests
 * binary.
 */
#pragma once
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "deck_internal.h"
#include "deck_strings.h"
#include "tiny_test.h"

/* ------------------------------------------------------------------------------------------------ core ops */

typedef struct {
    char page[DECK_ID_MAX + 1], button[DECK_ID_MAX + 1];
    deck_ev_t ev;
    uint32_t t, press;
} dt_input_t;

typedef struct {
    int n_inputs, n_pages, n_toasts, locks;
    int refuse_inputs, refuse_pages;  /* the next n INPUT / PAGE are not queued (the queue is full) */
    int refused_inputs, refused_pages;
    dt_input_t inputs[64];
    char pages[32][DECK_ID_MAX + 1];
    struct {
        deck_toast_kind_t kind;
        char text[DECK_TOAST_MAX];
    } toasts[32];
} dt_rec_t;

static dt_rec_t dt_rec __attribute__((unused));

static inline void dt_lock(void *ctx)
{
    (void)ctx;
    dt_rec.locks++;
}
static inline void dt_unlock(void *ctx)
{
    (void)ctx;
    dt_rec.locks--;
}
static inline bool dt_send_input(void *ctx, const char *page, const char *button, deck_ev_t ev, uint32_t t, uint32_t press)
{
    (void)ctx;
    if (dt_rec.refuse_inputs > 0) {
        dt_rec.refuse_inputs--;
        dt_rec.refused_inputs++;
        return false;
    }
    if (dt_rec.n_inputs >= 64) return true;
    dt_input_t *i = &dt_rec.inputs[dt_rec.n_inputs++];
    snprintf(i->page, sizeof i->page, "%s", page);
    snprintf(i->button, sizeof i->button, "%s", button);
    i->ev = ev;
    i->t = t;
    i->press = press;
    return true;
}
static inline bool dt_send_page(void *ctx, const char *page)
{
    (void)ctx;
    if (dt_rec.refuse_pages > 0) {
        dt_rec.refuse_pages--;
        dt_rec.refused_pages++;
        return false;
    }
    if (dt_rec.n_pages < 32) snprintf(dt_rec.pages[dt_rec.n_pages++], DECK_ID_MAX + 1, "%s", page);
    return true;
}
static inline void dt_toast(void *ctx, deck_toast_kind_t kind, const char *text)
{
    (void)ctx;
    if (dt_rec.n_toasts >= 32) return;
    dt_rec.toasts[dt_rec.n_toasts].kind = kind;
    snprintf(dt_rec.toasts[dt_rec.n_toasts].text, DECK_TOAST_MAX, "%s", text);
    dt_rec.n_toasts++;
}

static const deck_ops_t DT_OPS __attribute__((unused)) = {
    .lock = dt_lock, .unlock = dt_unlock, .send_input = dt_send_input, .send_page = dt_send_page, .toast = dt_toast,
};

/** A fresh core with the recording ops, nothing recorded. */
static inline void dt_fresh(void)
{
    memset(&dt_rec, 0, sizeof dt_rec);
    deck_core_init(&DT_OPS);
}

static inline void dt_clear(void) { memset(&dt_rec, 0, sizeof dt_rec); }

static inline void dt_activate(const uint8_t *data, size_t len, uint32_t now)
{
    profile_activation_t a = {.source = PROFILE_SOURCE_SYNC, .has_host = true};
    profile_section_data_t d = {.status = PROFILE_SECTION_PRESENT, .data = data, .len = len};
    deck_core_on_activate(&a, &d, now);
}

static inline void dt_activate_status(profile_section_status_t st, uint32_t now)
{
    profile_activation_t a = {.source = st == PROFILE_SECTION_NONE ? PROFILE_SOURCE_NEUTRAL : PROFILE_SOURCE_CACHE,
                              .has_host = st != PROFILE_SECTION_NONE};
    profile_section_data_t d = {.status = st};
    deck_core_on_activate(&a, &d, now);
}

/* The frame now, and one of its tiles by id ("" = Back). */
static deck_frame_t dt_frame __attribute__((unused));
static inline const deck_tile_t *dt_tile(const char *id)
{
    deck_core_frame(&dt_frame);
    for (int i = 0; i < dt_frame.n; i++)
        if (strcmp(dt_frame.tiles[i].id, id) == 0) return &dt_frame.tiles[i];
    return NULL;
}
static inline uint8_t dt_look(const char *id)
{
    const deck_tile_t *t = dt_tile(id);
    return t ? t->look : 0xFF;
}

/* The centre of a tile of the page shown (screen coordinates). */
static inline void dt_centre(const char *id, int *x, int *y)
{
    const deck_tile_t *t = dt_tile(id);
    *x = *y = -100;
    if (!t) return;
    deck_box_t b;
    deck_tile_box(dt_frame.cols, dt_frame.rows, t->x, t->y, t->w, t->h, &b);
    *x = b.body.x + b.body.w / 2;
    *y = b.body.y + b.body.h / 2;
}

static inline void dt_tap(const char *id, uint32_t t0, uint32_t hold)
{
    int x, y;
    dt_centre(id, &x, &y);
    deck_core_touch_down(x, y, t0);
    deck_core_tick(t0 + hold / 2);
    deck_core_touch_up(x, y, t0 + hold);
}

/* ------------------------------------------------------------------------------------------------ the card */

typedef struct {
    char path[400];
    uint8_t *data;
    size_t len;
    bool dir;
} dt_file_t;

#define DT_FILES 1024
typedef struct {
    int n;
    dt_file_t f[DT_FILES];
    int removed, rmdirs;
    /* calls, for the "one pass" and "bounded step" checks */
    int opens, reads, opendirs, readdirs;
    /* a read of a path containing fail_read fails (NULL: none) */
    const char *fail_read;
    /* run once inside the next read of a path containing hook_path (a concurrent request, a card change) */
    const char *hook_path;
    void (*hook)(void);
} dt_card_t;

static dt_card_t dt_card __attribute__((unused));

static inline void dt_card_reset(void)
{
    for (int i = 0; i < dt_card.n; i++) free(dt_card.f[i].data);
    memset(&dt_card, 0, sizeof dt_card);
}

static inline int dt_find(const char *path)
{
    for (int i = 0; i < dt_card.n; i++)
        if (strcmp(dt_card.f[i].path, path) == 0) return i;
    return -1;
}

static inline void dt_mkdirs(const char *path)
{
    char p[400];
    snprintf(p, sizeof p, "%s", path);
    for (char *s = p + 1; *s; s++) {
        if (*s != '/') continue;
        *s = '\0';
        if (dt_find(p) < 0 && dt_card.n < DT_FILES) {
            dt_file_t *f = &dt_card.f[dt_card.n++];
            memset(f, 0, sizeof *f);
            snprintf(f->path, sizeof f->path, "%s", p);
            f->dir = true;
        }
        *s = '/';
    }
}

static inline void dt_put(const char *path, const uint8_t *data, size_t len)
{
    dt_mkdirs(path);
    int i = dt_find(path);
    if (i < 0 && dt_card.n < DT_FILES) i = dt_card.n++;
    if (i < 0) return;
    dt_file_t *f = &dt_card.f[i];
    free(f->data);
    memset(f, 0, sizeof *f);
    snprintf(f->path, sizeof f->path, "%s", path);
    f->data = malloc(len ? len : 1);
    if (len) memcpy(f->data, data, len);
    f->len = len;
}

static inline void dt_put_dir(const char *path)
{
    char p[410];
    snprintf(p, sizeof p, "%s/", path);
    dt_mkdirs(p);
}

static inline void dt_drop(int i)
{
    free(dt_card.f[i].data);
    memmove(&dt_card.f[i], &dt_card.f[i + 1], sizeof dt_card.f[0] * (size_t)(dt_card.n - i - 1));
    dt_card.n--;
}

/* an open file: its path and the read position (the data is looked up at every read: a file removed or replaced while
 * open reads as an error, like a card that changed) */
typedef struct {
    char path[400];
    size_t pos;
} dt_open_t;

static inline void *dt_open(void *ctx, const char *path, long *size, int *err)
{
    (void)ctx;
    dt_card.opens++;
    int i = dt_find(path);
    if (i < 0) {
        *err = DECK_FS_ABSENT;
        return NULL;
    }
    if (dt_card.f[i].dir) {
        *err = DECK_FS_ERROR;
        return NULL;
    }
    dt_open_t *o = calloc(1, sizeof *o);
    snprintf(o->path, sizeof o->path, "%s", path);
    *size = (long)dt_card.f[i].len;
    return o;
}

static inline long dt_read(void *ctx, void *f, uint8_t *buf, size_t n)
{
    (void)ctx;
    dt_open_t *o = f;
    dt_card.reads++;
    if (dt_card.hook && dt_card.hook_path && strstr(o->path, dt_card.hook_path)) {
        void (*h)(void) = dt_card.hook;
        dt_card.hook = NULL;
        h();
    }
    if (dt_card.fail_read && strstr(o->path, dt_card.fail_read)) return -1;
    int i = dt_find(o->path);
    if (i < 0 || dt_card.f[i].dir) return -1;
    size_t left = dt_card.f[i].len > o->pos ? dt_card.f[i].len - o->pos : 0;
    if (n > left) n = left;
    memcpy(buf, dt_card.f[i].data + o->pos, n);
    o->pos += n;
    return (long)n;
}

static inline void dt_close(void *ctx, void *f)
{
    (void)ctx;
    free(f);
}

/* a listing in one pass: the children of dir in insertion order, as they are at opendir (a snapshot) */
typedef struct {
    int n, at;
    deck_dirent_t e[DT_FILES];
} dt_dir_t;

static inline void *dt_opendir(void *ctx, const char *dir, int *err)
{
    (void)ctx;
    dt_card.opendirs++;
    int d = dt_find(dir);
    if (d < 0 || !dt_card.f[d].dir) {
        *err = d < 0 ? DECK_FS_ABSENT : DECK_FS_ERROR;
        return NULL;
    }
    dt_dir_t *l = calloc(1, sizeof *l);
    size_t dl = strlen(dir);
    for (int i = 0; i < dt_card.n; i++) {
        const char *p = dt_card.f[i].path;
        if (strncmp(p, dir, dl) != 0 || p[dl] != '/' || strchr(p + dl + 1, '/')) continue;
        if (strlen(p + dl + 1) >= DECK_NAME_MAX) continue;
        snprintf(l->e[l->n].name, sizeof l->e[l->n].name, "%s", p + dl + 1);
        l->e[l->n].dir = dt_card.f[i].dir;
        l->n++;
    }
    return l;
}

static inline int dt_readdir(void *ctx, void *d, deck_dirent_t *out)
{
    (void)ctx;
    dt_dir_t *l = d;
    dt_card.readdirs++;
    if (l->at >= l->n) return 0;
    *out = l->e[l->at++];
    return 1;
}

static inline void dt_closedir(void *ctx, void *d)
{
    (void)ctx;
    free(d);
}

static inline bool dt_remove(void *ctx, const char *path)
{
    (void)ctx;
    int i = dt_find(path);
    if (i < 0 || dt_card.f[i].dir) return false;
    dt_drop(i);
    dt_card.removed++;
    return true;
}

static inline bool dt_rmdir(void *ctx, const char *path)
{
    (void)ctx;
    int i = dt_find(path);
    if (i < 0 || !dt_card.f[i].dir) return false;
    size_t l = strlen(path);
    for (int k = 0; k < dt_card.n; k++)
        if (strncmp(dt_card.f[k].path, path, l) == 0 && dt_card.f[k].path[l] == '/') return false; /* not empty */
    dt_drop(i);
    dt_card.rmdirs++;
    return true;
}

static const deck_fs_t DT_FS __attribute__((unused)) = {
    .open = dt_open, .read = dt_read, .close = dt_close, .opendir = dt_opendir, .readdir = dt_readdir,
    .closedir = dt_closedir, .remove = dt_remove, .rmdir = dt_rmdir, .chunk = 512,
};

/* host i's profile directory "/hosts/<32 hex digits>" (the id {i, 0, ..., 0}) */
static inline void dt_host_dir(char *out, size_t n, int i)
{
    snprintf(out, n, "/hosts/%02x000000000000000000000000000000", (unsigned)i);
}

/* host i's cached deck.cbor (NULL data: the profile has none), with a manifest beside it */
static inline void dt_profile(int i, const uint8_t *section, size_t len)
{
    char d[64], p[96];
    dt_host_dir(d, sizeof d, i);
    snprintf(p, sizeof p, "%s/manifest.cbor", d);
    dt_put(p, (const uint8_t *)"m", 1);
    snprintf(p, sizeof p, "%s/deck.cbor", d);
    if (section) dt_put(p, section, len);
}

/* host i's profile forgotten: its directory and everything in it */
static inline void dt_forget(int i)
{
    char d[64];
    dt_host_dir(d, sizeof d, i);
    size_t l = strlen(d);
    for (int k = dt_card.n - 1; k >= 0; k--)
        if (strncmp(dt_card.f[k].path, d, l) == 0 && (dt_card.f[k].path[l] == '/' || dt_card.f[k].path[l] == 0))
            dt_drop(k);
}

static inline void dt_unhex(const char *hex, uint8_t *out, size_t n)
{
    for (size_t i = 0; i < n; i++) {
        unsigned v;
        sscanf(hex + 2 * i, "%2x", &v);
        out[i] = (uint8_t)v;
    }
}
