/*
 * The Home background's state machine (docs/contracts/imaging/README.md "On the device: the Home background", seam
 * S3): requests, the loader's jobs, the two background buffers (front: drawn; back: being loaded), commits, the
 * wallpaper selection polling and dbg.imaging. Every side effect is an op (imaging_internal.h); portable, host-tested
 * (test_host/test_imaging_core.c).
 *
 * Rules kept here:
 *  - A request resolves to a file (WALLPAPER: theme-fw's selection; ARTWORK: /cache/media/<sha>) or to nothing (NONE,
 *    no selection, no sha): nothing is FAILED at once. The file drawn now is READY at once (no load: names are content
 *    hashes). Anything else is PENDING and becomes one job for the loader task, which reads it into the back buffer.
 *  - The same request again is a no-op. A newer request replaces the job: a load in progress is cancelled at its next
 *    chunk, or discarded when it ends; only the last request can become READY.
 *  - Commit (LVGL task) makes the last request the drawn background when it is READY (swap the buffers, show the
 *    front one) or FAILED (hide the image), once; nothing while PENDING or when it is already drawn.
 *  - The buffers are allocated on the first request that needs a load and never freed; if that fails every request
 *    ends FAILED and alloc_failed stays set.
 *  - In WALLPAPER mode the poll follows theme_wallpaper_gen(): a changed selection is a new request, which commits by
 *    itself once the wallpaper request has been drawn (a rotation step). dbg.imaging's requests commit by themselves.
 */
#include <string.h>
#include "imaging_internal.h"
#include "m80_reg.h"

const imaging_ops_t IMAGING_OPS_DEFAULT = {0};

static struct {
    const imaging_ops_t *ops;
    /* the last request */
    bool requested;
    int mode;
    bool art_has;                 /* ARTWORK: the sha asked for (what "the same request" compares) */
    uint8_t art_sha[32];
    uint32_t id;                  /* bumped by every request, a selection change included */
    imaging_file_t file;          /* what it resolved to */
    int status;
    bool in_front;                /* READY: the file is in the front buffer (drawn); else it is in the back buffer */
    bool auto_commit;             /* commits by itself once not PENDING */
    bool committed;               /* drawn at least once (a later selection change commits by itself) */
    uint32_t wp_gen_seen;
    /* buffers */
    bool allocated, alloc_failed;
    int front;
    imaging_file_t shown;         /* drawn now (has false: the image is hidden) */
    /* the loader */
    bool job_pending, loading;
    uint32_t job_id;
    imaging_file_t job_file;
    /* counters */
    uint32_t loads, failures, commits;
    bool has_load_ms;
    uint32_t load_ms;
} S;

static const imaging_ops_t *ops(void) { return S.ops ? S.ops : &IMAGING_OPS_DEFAULT; }
static void lock(void)
{
    if (ops()->lock) ops()->lock();
}
static void unlock(void)
{
    if (ops()->unlock) ops()->unlock();
}

void imaging_core_init(const imaging_ops_t *o)
{
    memset(&S, 0, sizeof S);
    S.ops = o ? o : &IMAGING_OPS_DEFAULT;
}

/* Boot hook: once, when the link is set up (after the UI: home-fw's create() and first requests may already have run;
 * their job waits for the loader, which runs it as soon as it starts). The ops are installed at M80_PHASE_SETTINGS. */
static void imaging_start(m80_link_t *link)
{
    (void)link;
    if (ops()->start) ops()->start();
}
M80_INIT(imaging_start, M80_PHASE_LINK, 1000, imaging_start);

static bool same_file(const imaging_file_t *a, const imaging_file_t *b)
{
    if (a->has != b->has) return false;
    return !a->has || (a->dir == b->dir && memcmp(a->sha, b->sha, 32) == 0);
}

/* The current request is what is drawn (nothing more to commit). Lock held. */
static bool drawn(void)
{
    if (!S.requested) return true;
    if (S.status == IMAGING_ST_READY) return S.in_front;
    if (S.status == IMAGING_ST_FAILED) return !S.shown.has;
    return false;
}

/* Make f the current request's file and start on it (lock held). */
static void begin(const imaging_file_t *f)
{
    S.id++;
    S.file = *f;
    S.in_front = false;
    S.job_pending = false; /* a job of an older request is dropped; a load in progress is cancelled */
    if (!f->has) {
        S.status = IMAGING_ST_FAILED;
    } else if (S.shown.has && same_file(&S.shown, f)) {
        S.status = IMAGING_ST_READY; /* drawn now: nothing to load */
        S.in_front = true;
    } else {
        if (!S.allocated && !S.alloc_failed) {
            S.allocated = ops()->alloc && ops()->alloc();
            S.alloc_failed = !S.allocated;
        }
        if (S.alloc_failed) {
            S.status = IMAGING_ST_FAILED;
        } else {
            S.status = IMAGING_ST_PENDING;
            S.job_pending = true;
            S.job_id = S.id;
            S.job_file = *f;
            if (ops()->wake) ops()->wake();
        }
    }
}

static imaging_file_t selection_file(bool has, const uint8_t sha[32])
{
    imaging_file_t f = {.has = has, .dir = IMAGING_DIR_WALLPAPERS};
    if (has) memcpy(f.sha, sha, 32);
    return f;
}

void imaging_core_request(int mode, const uint8_t sha[32], bool auto_commit)
{
    if (mode != IMAGING_MODE_WALLPAPER && mode != IMAGING_MODE_ARTWORK) mode = IMAGING_MODE_NONE;
    uint32_t gen = 0;
    bool sel = false;
    uint8_t wsha[32] = {0};
    if (mode == IMAGING_MODE_WALLPAPER) { /* the generation first: a change after it is seen by the next poll */
        if (ops()->wp_gen) gen = ops()->wp_gen();
        if (ops()->wp_selected) sel = ops()->wp_selected(wsha);
    }
    const bool art_has = mode == IMAGING_MODE_ARTWORK && sha != NULL;
    lock();
    const bool same = S.requested && S.mode == mode &&
                      (mode != IMAGING_MODE_ARTWORK || (S.art_has == art_has && (!art_has ||
                                                                                  memcmp(S.art_sha, sha, 32) == 0)));
    if (same) { /* a no-op; a dbg.imaging request still commits it */
        S.auto_commit = S.auto_commit || auto_commit;
        unlock();
        return;
    }
    imaging_file_t f = {0};
    if (mode == IMAGING_MODE_WALLPAPER) {
        f = selection_file(sel, wsha);
        S.wp_gen_seen = gen;
    } else if (art_has) {
        f.has = true;
        f.dir = IMAGING_DIR_MEDIA;
        memcpy(f.sha, sha, 32);
    }
    S.requested = true;
    S.mode = mode;
    S.art_has = art_has;
    if (art_has) memcpy(S.art_sha, sha, 32);
    else memset(S.art_sha, 0, sizeof S.art_sha);
    S.auto_commit = auto_commit;
    S.committed = false;
    begin(&f);
    unlock();
}

int imaging_core_status(void)
{
    lock();
    int st = S.requested ? S.status : IMAGING_ST_IDLE;
    unlock();
    return st;
}

bool imaging_core_commit(void)
{
    int buf = -2; /* -2: nothing to draw; -1: hide; 0/1: show that buffer */
    lock();
    if (S.requested && S.status == IMAGING_ST_READY) {
        if (!S.in_front) { /* loaded into the back buffer, which no load is writing now: swap */
            S.front ^= 1;
            S.in_front = true;
            S.shown = S.file;
            buf = S.front;
        }
        S.committed = true;
    } else if (S.requested && S.status == IMAGING_ST_FAILED) {
        if (S.shown.has) {
            memset(&S.shown, 0, sizeof S.shown);
            buf = -1;
        }
        S.committed = true;
    }
    if (buf != -2) S.commits++;
    unlock();
    if (buf != -2 && ops()->draw) ops()->draw(buf);
    return buf != -2;
}

bool imaging_core_on_image(void)
{
    lock();
    bool on = S.shown.has;
    unlock();
    return on;
}

int imaging_core_drawn_buf(void)
{
    lock();
    int b = S.shown.has ? S.front : -1;
    unlock();
    return b;
}

void imaging_core_poll(void)
{
    lock();
    const bool wallpaper = S.requested && S.mode == IMAGING_MODE_WALLPAPER;
    unlock();
    uint32_t gen = 0;
    bool sel = false;
    uint8_t wsha[32] = {0};
    if (wallpaper) {
        if (ops()->wp_gen) gen = ops()->wp_gen();
        if (ops()->wp_selected) sel = ops()->wp_selected(wsha);
    }
    lock();
    if (wallpaper && S.requested && S.mode == IMAGING_MODE_WALLPAPER && gen != S.wp_gen_seen) {
        S.wp_gen_seen = gen;
        const imaging_file_t f = selection_file(sel, wsha);
        if (!same_file(&f, &S.file)) { /* the selection changed: a rotation step, an activation, a skipped entry */
            const bool by_itself = S.auto_commit || S.committed;
            begin(&f);
            S.auto_commit = by_itself;
            S.committed = false;
        }
    }
    const bool due = S.requested && S.auto_commit && S.status != IMAGING_ST_PENDING && !drawn();
    unlock();
    if (due) imaging_core_commit();
}

static bool cancelled(void *ctx)
{
    const uint32_t id = *(const uint32_t *)ctx;
    lock();
    bool c = S.id != id;
    unlock();
    return c;
}

bool imaging_core_work(void)
{
    lock();
    if (!S.job_pending) {
        unlock();
        return false;
    }
    S.job_pending = false;
    S.loading = true;
    S.loads++;
    uint32_t id = S.job_id;
    const imaging_file_t f = S.job_file;
    const int back = S.front ^ 1; /* fixed while a request is PENDING: commits swap only READY loads */
    unlock();

    const uint32_t t0 = ops()->now_ms ? ops()->now_ms() : 0;
    const int res = ops()->load ? ops()->load(&f, back, cancelled, &id) : IMAGING_LOAD_FAILED;
    const uint32_t t1 = ops()->now_ms ? ops()->now_ms() : 0;

    lock();
    S.loading = false;
    if (res != IMAGING_LOAD_CANCELLED) {
        S.has_load_ms = true;
        S.load_ms = t1 - t0;
        if (res != IMAGING_LOAD_OK) S.failures++;
    }
    bool kick = false;
    if (S.id == id && S.status == IMAGING_ST_PENDING) { /* still the last request (else discarded) */
        S.status = res == IMAGING_LOAD_OK ? IMAGING_ST_READY : IMAGING_ST_FAILED;
        S.in_front = false;
        kick = S.auto_commit;
    }
    unlock();
    if (kick && ops()->loaded) ops()->loaded();
    return true;
}

void imaging_core_snapshot(imaging_snapshot_t *s)
{
    lock();
    *s = (imaging_snapshot_t){
        .requested = S.requested,
        .mode = S.requested ? S.mode : IMAGING_MODE_NONE,
        .status = S.requested ? S.status : IMAGING_ST_IDLE,
        .file = S.file,
        .shown = S.shown,
        .auto_commit = S.auto_commit,
        .allocated = S.allocated,
        .alloc_failed = S.alloc_failed,
        .front = S.front,
        .job_pending = S.job_pending,
        .loading = S.loading,
        .loads = S.loads,
        .failures = S.failures,
        .commits = S.commits,
        .has_load_ms = S.has_load_ms,
        .load_ms = S.load_ms,
    };
    unlock();
}

/* ------------------------------------------------------------------------------------------------ dbg.imaging */

static const char *const MODE_NAME[] = {"none", "wallpaper", "artwork"};
static const char *const STATUS_NAME[] = {"idle", "pending", "ready", "failed"};

static void put_file(m80_cbor_writer_t *w, const char *key, const imaging_file_t *f)
{
    m80_cbor_put_text(w, key);
    if (f->has) {
        char hex[65];
        imaging_hex(f->sha, hex);
        m80_cbor_put_text(w, hex);
    } else {
        m80_cbor_put_null(w);
    }
}

void imaging_core_dbg(m80_cbor_writer_t *w)
{
    imaging_snapshot_t s;
    imaging_core_snapshot(&s);
    m80_cbor_map_begin(w);
    m80_cbor_kv_text(w, "mode", MODE_NAME[s.mode]);
    put_file(w, "sha", &s.file);
    m80_cbor_kv_text(w, "status", STATUS_NAME[s.status]);
    put_file(w, "shown", &s.shown);
    m80_cbor_kv_bool(w, "on_image", s.shown.has);
    m80_cbor_kv_uint(w, "loads", s.loads);
    m80_cbor_kv_uint(w, "failures", s.failures);
    m80_cbor_kv_uint(w, "commits", s.commits);
    m80_cbor_kv_bool(w, "alloc_failed", s.alloc_failed);
    m80_cbor_put_text(w, "load_ms");
    if (s.has_load_ms) m80_cbor_put_uint(w, s.load_ms);
    else m80_cbor_put_null(w);
    m80_cbor_map_end(w);
}

static int hexval(char c)
{
    if (c >= '0' && c <= '9') return c - '0';
    if (c >= 'a' && c <= 'f') return c - 'a' + 10;
    if (c >= 'A' && c <= 'F') return c - 'A' + 10;
    return -1;
}

int imaging_dbg_parse(m80_cbor_item_t value, int *mode, uint8_t sha[32], bool *has_sha, const char **bad)
{
    m80_cbor_item_t v;
    char text[16];
    *has_sha = false;
    if (m80_cbor_type(value) != M80_CBOR_MAP) {
        *bad = "value";
        return M80_ERR_BAD_PAYLOAD;
    }
    *mode = -1;
    if (m80_cbor_map_get(value, "mode", &v) && m80_cbor_get_text_buf(v, text, sizeof text))
        for (int i = 0; i < 3; i++)
            if (strcmp(text, MODE_NAME[i]) == 0) *mode = i;
    if (*mode < 0) {
        *bad = "mode";
        return M80_ERR_BAD_PAYLOAD;
    }
    if (m80_cbor_map_get(value, "sha", &v)) {
        const char *s;
        size_t n;
        if (!m80_cbor_get_text(v, &s, &n) || n != 64) {
            *bad = "sha";
            return M80_ERR_BAD_PAYLOAD;
        }
        for (int i = 0; i < 32; i++) {
            const int hi = hexval(s[2 * i]), lo = hexval(s[2 * i + 1]);
            if (hi < 0 || lo < 0) {
                *bad = "sha";
                return M80_ERR_BAD_PAYLOAD;
            }
            sha[i] = (uint8_t)(hi << 4 | lo);
        }
        *has_sha = true;
    }
    if (*mode == IMAGING_MODE_ARTWORK && !*has_sha) {
        *bad = "sha";
        return M80_ERR_BAD_PAYLOAD;
    }
    return 0;
}
