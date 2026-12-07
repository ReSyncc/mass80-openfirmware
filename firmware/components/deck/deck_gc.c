/*
 * The icon cache clean-up (docs/contracts/deck/README.md "Icons", "Clean-up on the device"): after every COMMIT,
 * FORGET and eviction (on_store_changed) keep exactly the files that some cached profile's deck.cbor
 * (/hosts/<id>/deck.cbor), or a staged /hosts/<id>/.incoming/deck.cbor (a sync uploads its icons after staging its
 * section and before its COMMIT), names; remove every other file under /cache/icons/ and the subdirectories left
 * empty. A file named by a STATE_SET only is not kept. Portable C over deck_fs_t (host-tested:
 * test_host/test_deck_gc.c).
 *
 * A state machine in bounded steps (deck_internal.h has the rules and why the removals are the link task's):
 *
 *   HOSTS          list /hosts once                                    worker
 *   LIVE           one /hosts/<id>/deck.cbor per step -> kept set      worker
 *   STAGED_HOSTS   the frame count (the mark), then list /hosts again  worker
 *   STAGED         one /hosts/<id>/.incoming/deck.cbor per step        worker  (then: the kept set sorted)
 *   TOP            list /cache/icons: stray files, the subdirectories  worker
 *   SUB            list one /cache/icons/<hh> per step -> candidates   worker
 *   REMOVE         a few candidates per step, within a time budget     link task; frames since the mark and a
 *                                                                      section staged by the session's computer:
 *                                                                      back to STAGED_HOSTS (a rescan), then REMOVE
 *
 * The cached profiles are read from their directories, not through profile_each_section (link task only, 512-byte
 * reads): every /hosts/<32 hex digits>/deck.cbor counts, which keeps at least what profile_each_section would (a
 * directory without a valid manifest is removed by the profile component's boot recovery). A deck.cbor larger than
 * the section limit is never drawn and keeps nothing, as before.
 *
 * Shared state (the lists) belongs to whoever owns the phase: the worker in the reading phases, the link task in
 * REMOVE; deck_gc_request (link task) resets it under the lock. The worker does its card I/O into local lists without
 * the lock and merges them under it only if no request came in meanwhile (the generation is unchanged).
 */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "deck_internal.h"

enum { P_IDLE = 0, P_HOSTS, P_LIVE, P_STAGED_HOSTS, P_STAGED, P_TOP, P_SUB, P_REMOVE };
enum { C_ICON = 0, C_FILE, C_DIR };

#define PATH_MAX_LEN 400 /* /cache/icons/<sub>/ and up to three nested names of DECK_NAME_MAX */
#define NEST_MAX 4       /* directory depth below /cache/icons/ that is emptied (as before: <hh>/ and three more) */

typedef struct {
    uint32_t off;        /* the path, in the pool */
    uint8_t kind;        /* C_ICON (an icon's name in its own <hh>: kept when the kept set names it), C_FILE, C_DIR */
    uint8_t sha[DECK_SHA_LEN];
} cand_t;

/* a growable array of elem-byte elements, from the card's allocator */
typedef struct {
    uint8_t *p;
    size_t n, cap, elem;
} vec_t;

struct deck_gc {
    deck_gc_env_t env;
    uint8_t phase;
    bool rescan;          /* the staged sections are being read again: back to REMOVE afterwards */
    uint32_t gen;         /* bumps at every request: a worker step of an older one is dropped */
    uint32_t mark;        /* rx_count before the staged sections were last read */
    uint32_t t0;
    vec_t names;          /* deck_dirent_t: /hosts entries (HOSTS..STAGED), /cache/icons subdirectories (SUB) */
    size_t at;            /* the next of them */
    vec_t keep;           /* uint8_t[32]: the kept set (sorted from the end of STAGED) */
    vec_t cand;           /* cand_t, in removal order (a directory after what is in it) */
    vec_t pool;           /* char: the candidates' paths */
    size_t ci;            /* the next candidate */
    deck_gc_stats_t st;
};

/* ------------------------------------------------------------------------------------------------ helpers */

static void *xalloc(const deck_fs_t *fs, size_t n) { return fs && fs->alloc ? fs->alloc(n) : malloc(n); }
static void xfree(const deck_fs_t *fs, void *p)
{
    if (!p) return;
    if (fs && fs->free) fs->free(p);
    else free(p);
}

static void vec_init(vec_t *v, size_t elem) { *v = (vec_t){.elem = elem}; }

static void vec_free(const deck_fs_t *fs, vec_t *v)
{
    xfree(fs, v->p);
    vec_init(v, v->elem);
}

/* Room for k more elements; false without memory (the vector is unchanged). */
static bool vec_room(const deck_fs_t *fs, vec_t *v, size_t k)
{
    if (v->n + k <= v->cap) return true;
    size_t cap = v->cap ? v->cap : 16;
    while (cap < v->n + k) cap *= 2;
    uint8_t *p = xalloc(fs, cap * v->elem);
    if (!p) return false;
    if (v->n) memcpy(p, v->p, v->n * v->elem);
    xfree(fs, v->p);
    v->p = p;
    v->cap = cap;
    return true;
}

static bool vec_push(const deck_fs_t *fs, vec_t *v, const void *e)
{
    if (!vec_room(fs, v, 1)) return false;
    memcpy(v->p + v->n * v->elem, e, v->elem);
    v->n++;
    return true;
}

/* Append all of src to dst; false without memory. */
static bool vec_append(const deck_fs_t *fs, vec_t *dst, const vec_t *src)
{
    if (!src->n) return true;
    if (!vec_room(fs, dst, src->n)) return false;
    memcpy(dst->p + dst->n * dst->elem, src->p, src->n * src->elem);
    dst->n += src->n;
    return true;
}

static void *vec_at(const vec_t *v, size_t i) { return v->p + i * v->elem; }

static void lock(deck_gc_t *g)
{
    if (g->env.lock) g->env.lock(g->env.ctx);
}
static void unlock(deck_gc_t *g)
{
    if (g->env.unlock) g->env.unlock(g->env.ctx);
}
static uint32_t now(deck_gc_t *g) { return g->env.now_ms ? g->env.now_ms() : 0; }
static uint32_t rx(deck_gc_t *g) { return g->env.rx_count ? g->env.rx_count(g->env.ctx) : 0; }

static int hexval(char c)
{
    if (c >= '0' && c <= '9') return c - '0';
    if (c >= 'a' && c <= 'f') return c - 'a' + 10;
    if (c >= 'A' && c <= 'F') return c - 'A' + 10;
    return -1;
}

/* name: exactly 2 * len hex digits -> out */
static bool unhex(const char *name, uint8_t *out, size_t len)
{
    if (strlen(name) != 2 * len) return false;
    for (size_t i = 0; i < len; i++) {
        int a = hexval(name[2 * i]), b = hexval(name[2 * i + 1]);
        if (a < 0 || b < 0) return false;
        out[i] = (uint8_t)(a << 4 | b);
    }
    return true;
}

static int sha_cmp(const void *a, const void *b) { return memcmp(a, b, DECK_SHA_LEN); }

/* Sorted, without repeats. */
static void keep_sort(vec_t *k)
{
    if (k->n < 2) return;
    qsort(k->p, k->n, DECK_SHA_LEN, sha_cmp);
    size_t w = 1;
    for (size_t r = 1; r < k->n; r++)
        if (memcmp(vec_at(k, r), vec_at(k, w - 1), DECK_SHA_LEN) != 0) memmove(vec_at(k, w++), vec_at(k, r), DECK_SHA_LEN);
    k->n = w;
}

static bool kept(const deck_gc_t *g, const uint8_t sha[DECK_SHA_LEN])
{
    return g->keep.n && bsearch(sha, g->keep.p, g->keep.n, DECK_SHA_LEN, sha_cmp) != NULL;
}

/* The whole of dir (one linear pass) into out (deck_dirent_t). 0, or DECK_FS_ABSENT, DECK_FS_ERROR (also: no memory). */
static int list(const deck_fs_t *fs, const char *dir, vec_t *out)
{
    if (!fs->opendir || !fs->readdir) return DECK_FS_ABSENT;
    int err = DECK_FS_ERROR;
    void *d = fs->opendir(fs->ctx, dir, &err);
    if (!d) return err == DECK_FS_ABSENT ? DECK_FS_ABSENT : DECK_FS_ERROR;
    int res = 0;
    for (;;) {
        deck_dirent_t e;
        int r = fs->readdir(fs->ctx, d, &e);
        if (r == 0) break;
        if (r < 0 || !vec_push(fs, out, &e)) {
            res = DECK_FS_ERROR;
            break;
        }
    }
    if (fs->closedir) fs->closedir(fs->ctx, d);
    return res;
}

static bool host_dir(const deck_dirent_t *e)
{
    uint8_t id[16];
    return e->dir && unhex(e->name, id, sizeof id);
}

/* Free every list; back to idle. Lock held. */
static void stop(deck_gc_t *g)
{
    const deck_fs_t *fs = g->env.fs;
    vec_free(fs, &g->names);
    vec_free(fs, &g->keep);
    vec_free(fs, &g->cand);
    vec_free(fs, &g->pool);
    g->at = g->ci = 0;
    g->rescan = false;
    g->phase = P_IDLE;
    g->st.pending = 0;
}

static void finish(deck_gc_t *g)
{
    g->st.runs++;
    g->st.last_ms = now(g) - g->t0;
    stop(g);
}

static void abort_run(deck_gc_t *g)
{
    g->st.aborted++;
    stop(g);
}

/* ------------------------------------------------------------------------------------------------ the API */

deck_gc_t *deck_gc_new(const deck_gc_env_t *env)
{
    if (!env) return NULL;
    deck_gc_t *g = xalloc(env->fs, sizeof *g);
    if (!g) return NULL;
    memset(g, 0, sizeof *g);
    g->env = *env;
    if (!g->env.step_max) g->env.step_max = DECK_GC_STEP_MAX;
    vec_init(&g->names, sizeof(deck_dirent_t));
    vec_init(&g->keep, DECK_SHA_LEN);
    vec_init(&g->cand, sizeof(cand_t));
    vec_init(&g->pool, 1);
    return g;
}

void deck_gc_delete(deck_gc_t *g)
{
    if (!g) return;
    stop(g);
    xfree(g->env.fs, g);
}

const char *deck_gc_state_name(uint8_t st)
{
    static const char *const N[] = {"idle", "reading", "removing"};
    return st < 3 ? N[st] : "idle";
}

void deck_gc_request(deck_gc_t *g)
{
    if (!g) return;
    lock(g);
    g->st.requests++;
    if (g->phase != P_IDLE) g->st.restarts++;
    stop(g);
    g->gen++;
    g->st.sections = 0;
    g->t0 = now(g);
    g->phase = g->env.fs ? P_HOSTS : P_IDLE;
    unlock(g);
}

void deck_gc_stats(deck_gc_t *g, deck_gc_stats_t *out)
{
    memset(out, 0, sizeof *out);
    if (!g) return;
    lock(g);
    *out = g->st;
    out->state = g->phase == P_IDLE ? DECK_GC_IDLE : g->phase == P_REMOVE ? DECK_GC_REMOVING : DECK_GC_READING;
    unlock(g);
}

/* ------------------------------------------------------------------------------------------------ the worker */

typedef struct {
    deck_gc_t *g;
    uint32_t gen;
} stale_t;

/* asked between a section's reads: a request since this step began makes the rest of it useless */
static bool stale(void *ctx)
{
    stale_t *s = ctx;
    lock(s->g);
    bool r = s->g->gen != s->gen;
    unlock(s->g);
    return r;
}

typedef struct {
    const deck_fs_t *fs;
    vec_t *v;
    bool oom;
} icons_t;

static void add_icon(void *ctx, const uint8_t sha[DECK_SHA_LEN])
{
    icons_t *t = ctx;
    if (!t->oom && !vec_push(t->fs, t->v, sha)) t->oom = true;
}

/* One section into out (hashes). 0 (also: absent, or above the limit), or -1: a read error or no memory. */
static int read_section(deck_gc_t *g, const char *path, uint32_t gen, vec_t *out)
{
    const deck_fs_t *fs = g->env.fs;
    uint8_t *buf;
    size_t len;
    stale_t s = {g, gen};
    int r = deck_fs_read_file(fs, path, 1, DECK_SECTION_MAX, &buf, &len, stale, &s);
    if (r == DECK_READ_ABSENT || r == DECK_READ_SIZE || r == DECK_READ_CANCELLED) return 0;
    if (r != DECK_READ_OK) return -1;
    icons_t t = {fs, out, false};
    deck_section_icons(buf, len, add_icon, &t); /* (not CBOR with pages: nothing named, as before) */
    xfree(fs, buf);
    return t.oom ? -1 : 0;
}

/* What a SUB step found, to be classified against the kept set under the lock. */
typedef struct {
    vec_t cand, pool;
    bool oom;
} found_t;

static void found_add(const deck_fs_t *fs, found_t *f, uint8_t kind, const char *path, const uint8_t *sha)
{
    if (f->oom) return;
    cand_t c = {.off = (uint32_t)f->pool.n, .kind = kind};
    if (sha) memcpy(c.sha, sha, DECK_SHA_LEN);
    size_t n = strlen(path) + 1;
    if (!vec_room(fs, &f->pool, n)) {
        f->oom = true;
        return;
    }
    memcpy(f->pool.p + f->pool.n, path, n);
    f->pool.n += n;
    if (!vec_push(fs, &f->cand, &c)) f->oom = true;
}

/* Everything under dir (a directory below /cache/icons/<hh>/ or deeper) as files then the directory itself; false on a
 * read error. */
static bool nested(const deck_fs_t *fs, const char *dir, int depth, found_t *f)
{
    vec_t e;
    vec_init(&e, sizeof(deck_dirent_t));
    int r = list(fs, dir, &e);
    bool ok = r == 0 || r == DECK_FS_ABSENT;
    for (size_t i = 0; ok && i < e.n && !f->oom; i++) {
        const deck_dirent_t *d = vec_at(&e, i);
        char path[PATH_MAX_LEN];
        if (snprintf(path, sizeof path, "%s/%s", dir, d->name) >= (int)sizeof path) continue; /* (cannot be named) */
        if (!d->dir) found_add(fs, f, C_FILE, path, NULL);
        else if (depth < NEST_MAX) ok = nested(fs, path, depth + 1, f);
    }
    vec_free(fs, &e);
    if (ok) found_add(fs, f, C_DIR, dir, NULL);
    return ok;
}

/* The worker's step for the current phase. Returns false only when there was nothing to do. */
bool deck_gc_work(deck_gc_t *g)
{
    if (!g) return false;
    const deck_fs_t *fs = g->env.fs;
    lock(g);
    const uint8_t ph = g->phase;
    const uint32_t gen = g->gen;
    const bool more = g->at < g->names.n;
    deck_dirent_t name = {{0}, false};
    if (more) name = *(deck_dirent_t *)vec_at(&g->names, g->at);
    if (ph == P_IDLE || ph == P_REMOVE) {
        unlock(g);
        return false;
    }
    /* the end of a per-name phase: no card I/O */
    if (!more && (ph == P_LIVE || ph == P_STAGED || ph == P_SUB)) {
        if (ph == P_LIVE) {
            g->phase = P_STAGED_HOSTS;
        } else if (ph == P_STAGED) {
            keep_sort(&g->keep);
            g->phase = g->rescan ? P_REMOVE : P_TOP;
            g->rescan = false;
        } else if (g->cand.n) {
            g->phase = P_REMOVE;
            g->ci = 0;
            g->st.pending = (uint32_t)g->cand.n;
        } else {
            finish(g); /* nothing to remove */
        }
        g->st.work_steps++;
        unlock(g);
        return true;
    }
    unlock(g);

    /* card I/O into local lists, no lock held */
    int res = 0;
    uint32_t mark = 0;
    vec_t names, icons;
    vec_init(&names, sizeof(deck_dirent_t));
    vec_init(&icons, DECK_SHA_LEN);
    found_t found;
    vec_init(&found.cand, sizeof(cand_t));
    vec_init(&found.pool, 1);
    found.oom = false;
    int top_res = 0;
    char path[PATH_MAX_LEN];
    switch (ph) {
    case P_HOSTS:
    case P_STAGED_HOSTS: {
        if (ph == P_STAGED_HOSTS) mark = rx(g); /* first: any frame from here on makes a removal wait for a rescan */
        vec_t all;
        vec_init(&all, sizeof(deck_dirent_t));
        int r = list(fs, "/hosts", &all);
        if (r == DECK_FS_ERROR) res = -1;
        for (size_t i = 0; !res && i < all.n; i++)
            if (host_dir(vec_at(&all, i)) && !vec_push(fs, &names, vec_at(&all, i))) res = -1;
        vec_free(fs, &all);
        break;
    }
    case P_LIVE:
    case P_STAGED:
        snprintf(path, sizeof path, ph == P_LIVE ? "/hosts/%s/%s.cbor" : "/hosts/%s/.incoming/%s.cbor", name.name,
                 DECK_SECTION_NAME);
        res = read_section(g, path, gen, &icons);
        break;
    case P_TOP: {
        vec_t all;
        vec_init(&all, sizeof(deck_dirent_t));
        top_res = list(fs, DECK_ICONS_DIR, &all);
        if (top_res == DECK_FS_ERROR) res = -1;
        for (size_t i = 0; !res && i < all.n; i++) {
            const deck_dirent_t *e = vec_at(&all, i);
            if (e->dir) {
                if (!vec_push(fs, &names, e)) res = -1;
            } else {
                snprintf(path, sizeof path, "%s/%s", DECK_ICONS_DIR, e->name); /* never an icon's path */
                found_add(fs, &found, C_FILE, path, NULL);
            }
        }
        vec_free(fs, &all);
        if (found.oom) res = -1;
        break;
    }
    case P_SUB: {
        char dir[PATH_MAX_LEN];
        snprintf(dir, sizeof dir, "%s/%s", DECK_ICONS_DIR, name.name);
        uint8_t hh;
        const bool sub_ok = unhex(name.name, &hh, 1);
        vec_t all;
        vec_init(&all, sizeof(deck_dirent_t));
        int r = list(fs, dir, &all);
        if (r == DECK_FS_ERROR) res = -1;
        for (size_t i = 0; !res && i < all.n && !found.oom; i++) {
            const deck_dirent_t *e = vec_at(&all, i);
            if (snprintf(path, sizeof path, "%s/%s", dir, e->name) >= (int)sizeof path) continue;
            uint8_t sha[DECK_SHA_LEN];
            if (e->dir) {
                if (!nested(fs, path, 2, &found)) res = -1;
            } else if (sub_ok && unhex(e->name, sha, DECK_SHA_LEN) && sha[0] == hh) {
                found_add(fs, &found, C_ICON, path, sha);
            } else {
                found_add(fs, &found, C_FILE, path, NULL);
            }
        }
        vec_free(fs, &all);
        if (found.oom) res = -1;
        if (!res && r == 0) found_add(fs, &found, C_DIR, dir, NULL); /* dropped below if a file in it is kept */
        if (found.oom) res = -1;
        break;
    }
    default:
        break;
    }

    /* merge, unless a request came in meanwhile */
    lock(g);
    if (g->gen != gen) {
        unlock(g);
    } else if (res) {
        abort_run(g);
        unlock(g);
    } else {
        switch (ph) {
        case P_HOSTS:
        case P_STAGED_HOSTS:
            vec_free(fs, &g->names);
            g->names = names;
            vec_init(&names, sizeof(deck_dirent_t));
            g->at = 0;
            if (ph == P_STAGED_HOSTS) g->mark = mark;
            g->phase = ph == P_HOSTS ? P_LIVE : P_STAGED;
            break;
        case P_LIVE:
        case P_STAGED:
            if (!vec_append(fs, &g->keep, &icons)) res = -1;
            g->st.sections++;
            g->at++;
            break;
        case P_TOP:
        case P_SUB: {
            /* the candidates against the kept set (sorted by now); a subdirectory with a kept file stays */
            size_t kept_n = 0;
            for (size_t i = 0; !res && i < found.cand.n; i++) {
                cand_t c = *(cand_t *)vec_at(&found.cand, i);
                if (c.kind == C_ICON && kept(g, c.sha)) {
                    kept_n++;
                    continue;
                }
                if (c.kind == C_DIR && i == found.cand.n - 1 && ph == P_SUB && kept_n) continue;
                const char *p = (const char *)found.pool.p + c.off;
                const size_t n = strlen(p) + 1;
                c.off = (uint32_t)g->pool.n;
                if (!vec_room(fs, &g->pool, n) || !vec_push(fs, &g->cand, &c)) {
                    res = -1;
                    break;
                }
                memcpy(g->pool.p + g->pool.n, p, n);
                g->pool.n += n;
            }
            if (ph == P_TOP) {
                vec_free(fs, &g->names);
                g->names = names;
                vec_init(&names, sizeof(deck_dirent_t));
                g->at = 0;
                if (top_res == DECK_FS_ABSENT) g->names.n = 0; /* no cache: nothing to do */
                g->phase = P_SUB;
            } else {
                g->at++;
            }
            break;
        }
        default:
            break;
        }
        if (res) abort_run(g);
        else g->st.work_steps++;
        unlock(g);
    }
    vec_free(fs, &names);
    vec_free(fs, &icons);
    vec_free(fs, &found.cand);
    vec_free(fs, &found.pool);
    return true;
}

/* ------------------------------------------------------------------------------------------------ the link task */

uint32_t deck_gc_link_step(deck_gc_t *g, bool *wake)
{
    if (!g) return 0;
    lock(g);
    const bool due = g->phase == P_REMOVE;
    const uint32_t mark = g->mark;
    unlock(g); /* REMOVE is this task's: the worker leaves the lists alone, and requests come from this task too */
    if (!due) return 0;
    const uint32_t now_rx = rx(g);
    if (now_rx != mark) {
        /* frames since the staged sections were read. Nothing staged by the session's computer now: nothing those
         * frames did can be hurt by a removal (and nothing is dispatched until this step ends) -- go on from here.
         * Else read the staged sections again before any removal. (The check is card I/O: no lock held.) */
        const bool clear = g->env.session_staged && g->env.session_staged(g->env.ctx) == 0;
        lock(g);
        if (clear) {
            g->mark = now_rx;
            g->st.checks++;
            unlock(g);
        } else {
            g->phase = P_STAGED_HOSTS;
            g->rescan = true;
            g->st.rescans++;
            unlock(g);
            if (wake) *wake = true;
            return 0;
        }
    }
    const deck_fs_t *fs = g->env.fs;
    const uint32_t t0 = now(g);
    uint32_t removed = 0;
    for (unsigned n = 0; g->ci < g->cand.n && n < g->env.step_max; n++) {
        if (n && g->env.step_ms && now(g) - t0 >= g->env.step_ms) break;
        const cand_t *c = vec_at(&g->cand, g->ci++);
        const char *path = (const char *)g->pool.p + c->off;
        if (c->kind == C_DIR) {
            if (fs->rmdir) fs->rmdir(fs->ctx, path); /* (fails harmlessly if something is in it now) */
        } else if (!(c->kind == C_ICON && kept(g, c->sha)) && fs->remove && fs->remove(fs->ctx, path)) {
            removed++;
        }
    }
    const uint32_t dt = now(g) - t0;
    lock(g);
    g->st.removed += removed;
    g->st.link_steps++;
    if (dt > g->st.max_link_step_ms) g->st.max_link_step_ms = dt;
    if (g->ci >= g->cand.n) finish(g);
    else g->st.pending = (uint32_t)(g->cand.n - g->ci);
    unlock(g);
    return removed;
}

/* ------------------------------------------------------------------------------------------------ all at once */

uint32_t deck_gc_run(const deck_fs_t *fs)
{
    if (!fs) return 0;
    const deck_gc_env_t env = {.fs = fs};
    deck_gc_t *g = deck_gc_new(&env);
    if (!g) return 0;
    deck_gc_request(g);
    uint32_t removed = 0;
    for (;;) {
        bool wake = false;
        const bool did = deck_gc_work(g);
        removed += deck_gc_link_step(g, &wake);
        deck_gc_stats_t st;
        deck_gc_stats(g, &st);
        if (!did && st.state == DECK_GC_IDLE) break;
    }
    deck_gc_delete(g);
    return removed;
}
