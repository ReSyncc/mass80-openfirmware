/*
 * The Home background's state machine (imaging_core.c) with fake ops: a fake loader and clock, theme-fw's selection
 * as two variables, draws and wakes counted. docs/contracts/imaging/README.md "Acceptance tests", firmware: "Request
 * state machine host tests" -- request -> PENDING -> READY -> commit (true, one invalidation); the same request again
 * is a no-op; a second request while loading discards the first; FAILED and NONE commit as no image; commit while
 * PENDING does nothing; rotation loads and commits by itself only in WALLPAPER mode -- plus the buffers, the PSRAM
 * failure and dbg.imaging.
 */
#include <string.h>
#include "imaging_internal.h"
#include "m80_reg.h"
#include "tiny_test.h"

/* ------------------------------------------------------------------------------------------------ fakes */

static struct {
    int depth, max_depth;          /* lock nesting */
    bool wp_has;
    uint8_t wp_sha[32];
    uint32_t wp_gen;
    uint32_t now;
    bool alloc_ok;
    int allocs, wakes, loads, loaded, draws, starts;
    int last_draw;
    imaging_file_t last_file;
    int last_buf;
    int load_result;
    bool ignore_cancel;
    void (*mid_load)(void);        /* runs inside the load, as if another task requested meanwhile */
    bool unlocked_calls;           /* every load / draw / loaded / wp call ran without the lock */
} F;

static void f_lock(void)
{
    F.depth++;
    if (F.depth > F.max_depth) F.max_depth = F.depth;
}
static void f_unlock(void) { F.depth--; }
static void unlocked(void)
{
    if (F.depth != 0) F.unlocked_calls = false;
}
static bool f_wp_selected(uint8_t sha[32])
{
    unlocked();
    if (F.wp_has) memcpy(sha, F.wp_sha, 32);
    return F.wp_has;
}
static uint32_t f_wp_gen(void)
{
    unlocked();
    return F.wp_gen;
}
static uint32_t f_now(void) { return F.now; }
static bool f_alloc(void)
{
    F.allocs++;
    return F.alloc_ok;
}
static void f_wake(void) { F.wakes++; }
static int f_load(const imaging_file_t *f, int buf, bool (*cancelled)(void *ctx), void *ctx)
{
    unlocked();
    F.loads++;
    F.last_file = *f;
    F.last_buf = buf;
    F.now += 37;
    if (F.mid_load) {
        void (*m)(void) = F.mid_load;
        F.mid_load = NULL;
        m();
    }
    if (!F.ignore_cancel && cancelled(ctx)) return IMAGING_LOAD_CANCELLED;
    return F.load_result;
}
static void f_loaded(void)
{
    unlocked();
    F.loaded++;
}
static void f_draw(int buf)
{
    unlocked();
    F.draws++;
    F.last_draw = buf;
}
static void f_start(void) { F.starts++; }

static const imaging_ops_t FAKE = {
    .lock = f_lock, .unlock = f_unlock, .wp_selected = f_wp_selected, .wp_gen = f_wp_gen, .now_ms = f_now,
    .alloc = f_alloc, .wake = f_wake, .load = f_load, .loaded = f_loaded, .draw = f_draw, .start = f_start,
};

static void setup(void)
{
    memset(&F, 0, sizeof F);
    F.alloc_ok = true;
    F.unlocked_calls = true;
    F.last_draw = -9;
    F.load_result = IMAGING_LOAD_OK;
    imaging_core_init(&FAKE);
}

static const uint8_t *sha(int i)
{
    static uint8_t s[8][32];
    memset(s[i], 0xA0 + i, 32);
    return s[i];
}

static bool is_file(const imaging_file_t *f, int dir, int i)
{
    return f->has && f->dir == dir && memcmp(f->sha, sha(i), 32) == 0;
}

static imaging_snapshot_t snap(void)
{
    imaging_snapshot_t s;
    imaging_core_snapshot(&s);
    return s;
}

static bool shown_is(int dir, int i)
{
    imaging_snapshot_t s = snap();
    return is_file(&s.shown, dir, i);
}

/* Request artwork i, load it and commit it: the drawn background. */
static void show_artwork(int i)
{
    imaging_core_request(IMAGING_MODE_ARTWORK, sha(i), false);
    while (imaging_core_work()) {
    }
    imaging_core_commit();
}

/* ------------------------------------------------------------------------------------------------ tests */

static void test_idle_before_the_first_request(void)
{
    setup();
    CHECK_EQ_INT(imaging_core_status(), IMAGING_ST_IDLE);
    CHECK(!imaging_core_commit());
    CHECK(!imaging_core_on_image());
    CHECK_EQ_INT(imaging_core_drawn_buf(), -1);
    CHECK(!imaging_core_work());
    imaging_core_poll();
    CHECK_EQ_INT(F.draws + F.loads + F.wakes + F.allocs, 0);
}

static void test_request_pending_ready_commit(void)
{
    setup();
    imaging_core_request(IMAGING_MODE_ARTWORK, sha(1), false);
    CHECK_EQ_INT(imaging_core_status(), IMAGING_ST_PENDING);
    CHECK_EQ_INT(F.allocs, 1);
    CHECK_EQ_INT(F.wakes, 1);
    CHECK(!imaging_core_commit());                               /* PENDING: nothing */
    CHECK_EQ_INT(F.draws, 0);
    CHECK(imaging_core_work());
    CHECK(!imaging_core_work());                                 /* one job */
    CHECK_EQ_INT(F.loads, 1);
    CHECK(is_file(&F.last_file, IMAGING_DIR_MEDIA, 1));
    CHECK_EQ_INT(F.last_buf, 1);                                 /* the back buffer */
    CHECK_EQ_INT(imaging_core_status(), IMAGING_ST_READY);
    CHECK(!imaging_core_on_image());                             /* loaded, not drawn yet */
    CHECK_EQ_INT(F.loaded, 0);                                   /* imaging_bg_request: commits only by commit */
    imaging_core_poll();
    CHECK_EQ_INT(F.draws, 0);
    CHECK(imaging_core_commit());                                /* true, one invalidation */
    CHECK_EQ_INT(F.draws, 1);
    CHECK_EQ_INT(F.last_draw, 1);
    CHECK(imaging_core_on_image());
    CHECK_EQ_INT(imaging_core_drawn_buf(), 1);
    CHECK_EQ_INT(imaging_core_status(), IMAGING_ST_READY);       /* READY: committed */
    CHECK(!imaging_core_commit());                               /* already drawn */
    CHECK_EQ_INT(F.draws, 1);
    imaging_snapshot_t s = snap();
    CHECK(is_file(&s.shown, IMAGING_DIR_MEDIA, 1));
    CHECK_EQ_INT(s.commits, 1);
    CHECK_EQ_INT(s.loads, 1);
    CHECK_EQ_INT(s.failures, 0);
    CHECK(s.has_load_ms);
    CHECK_EQ_INT(s.load_ms, 37);
    CHECK_EQ_INT(F.depth, 0);
    CHECK_EQ_INT(F.max_depth, 1);                                /* the lock is a leaf: never nested */
    CHECK(F.unlocked_calls);
}

static void test_same_request_again_is_a_no_op(void)
{
    setup();
    show_artwork(1);
    imaging_core_request(IMAGING_MODE_ARTWORK, sha(1), false);
    CHECK_EQ_INT(F.wakes, 1);
    CHECK_EQ_INT(imaging_core_status(), IMAGING_ST_READY);
    CHECK(!imaging_core_work());
    CHECK(!imaging_core_commit());
    /* while loading too: the job stays the same, no second load */
    imaging_core_request(IMAGING_MODE_ARTWORK, sha(2), false);
    imaging_core_request(IMAGING_MODE_ARTWORK, sha(2), false);
    CHECK_EQ_INT(F.wakes, 2);
    CHECK(imaging_core_work());
    CHECK(!imaging_core_work());
    CHECK_EQ_INT(F.loads, 2);
    /* WALLPAPER: the same mode again (theme-fw's selection is followed by the poll, not by re-requests) */
    F.wp_has = true;
    memcpy(F.wp_sha, sha(3), 32);
    imaging_core_request(IMAGING_MODE_WALLPAPER, NULL, false);
    CHECK_EQ_INT(F.wakes, 3);
    memcpy(F.wp_sha, sha(4), 32);                                /* (gen unchanged) */
    imaging_core_request(IMAGING_MODE_WALLPAPER, sha(6), false); /* sha ignored */
    CHECK_EQ_INT(F.wakes, 3);
    /* NONE again */
    imaging_core_request(IMAGING_MODE_NONE, NULL, false);
    imaging_core_commit();
    int draws = F.draws;
    imaging_core_request(IMAGING_MODE_NONE, NULL, false);
    CHECK(!imaging_core_commit());
    CHECK_EQ_INT(F.draws, draws);
}

static void request_b(void) { imaging_core_request(IMAGING_MODE_ARTWORK, sha(2), false); }

static void test_second_request_while_loading_discards_the_first(void)
{
    /* the load in progress sees it is replaced at its next chunk: cancelled */
    setup();
    imaging_core_request(IMAGING_MODE_ARTWORK, sha(1), false);
    F.mid_load = request_b;
    CHECK(imaging_core_work());
    CHECK_EQ_INT(imaging_core_status(), IMAGING_ST_PENDING);     /* B's */
    CHECK(!imaging_core_commit());
    imaging_snapshot_t s = snap();
    CHECK_EQ_INT(s.loads, 1);
    CHECK_EQ_INT(s.failures, 0);
    CHECK(!s.has_load_ms);                                       /* a cancelled load has no duration */
    CHECK(imaging_core_work());
    CHECK(is_file(&F.last_file, IMAGING_DIR_MEDIA, 2));
    CHECK_EQ_INT(F.last_buf, 1);
    CHECK(imaging_core_commit());
    CHECK_EQ_INT(F.draws, 1);                                    /* A was never drawn */
    CHECK(shown_is(IMAGING_DIR_MEDIA, 2));
    /* a load that ends anyway is discarded: only the last request can become READY */
    setup();
    imaging_core_request(IMAGING_MODE_ARTWORK, sha(1), false);
    F.mid_load = request_b;
    F.ignore_cancel = true;
    CHECK(imaging_core_work());
    CHECK_EQ_INT(imaging_core_status(), IMAGING_ST_PENDING);
    CHECK(!imaging_core_commit());
    CHECK(imaging_core_work());
    CHECK_EQ_INT(imaging_core_status(), IMAGING_ST_READY);
    CHECK(imaging_core_commit());
    CHECK(shown_is(IMAGING_DIR_MEDIA, 2));
    CHECK_EQ_INT(F.draws, 1);
    /* a request made before the loader picked the job up replaces the job: one load */
    setup();
    imaging_core_request(IMAGING_MODE_ARTWORK, sha(1), false);
    imaging_core_request(IMAGING_MODE_ARTWORK, sha(2), false);
    CHECK(imaging_core_work());
    CHECK(!imaging_core_work());
    CHECK_EQ_INT(F.loads, 1);
    CHECK(is_file(&F.last_file, IMAGING_DIR_MEDIA, 2));
}

static void test_failed_commits_as_no_image(void)
{
    setup();
    show_artwork(1);
    F.load_result = IMAGING_LOAD_FAILED;                         /* missing, invalid, read error */
    imaging_core_request(IMAGING_MODE_ARTWORK, sha(2), false);
    CHECK(imaging_core_work());
    CHECK_EQ_INT(imaging_core_status(), IMAGING_ST_FAILED);
    CHECK(imaging_core_on_image());                              /* not committed yet */
    CHECK(imaging_core_commit());
    CHECK_EQ_INT(F.last_draw, -1);                               /* hidden */
    CHECK(!imaging_core_on_image());
    CHECK(!imaging_core_commit());
    imaging_snapshot_t s = snap();
    CHECK_EQ_INT(s.failures, 1);
    CHECK_EQ_INT(s.commits, 2);
    CHECK(!s.shown.has);
    CHECK(s.file.has);                                           /* the requested file, though it failed */
    /* FAILED with nothing drawn: nothing to commit */
    imaging_core_request(IMAGING_MODE_ARTWORK, sha(3), false);
    CHECK(imaging_core_work());
    CHECK(!imaging_core_commit());
    CHECK_EQ_INT(snap().commits, 2);
}

static void test_none_commits_as_no_image(void)
{
    setup();
    show_artwork(1);
    imaging_core_request(IMAGING_MODE_NONE, NULL, false);
    CHECK_EQ_INT(imaging_core_status(), IMAGING_ST_FAILED);      /* at once: no load */
    CHECK_EQ_INT(F.wakes, 1);
    CHECK(imaging_core_commit());
    CHECK_EQ_INT(F.last_draw, -1);
    CHECK(!imaging_core_on_image());
    CHECK(!snap().file.has);
    /* ARTWORK without a sha is nothing too */
    imaging_core_request(IMAGING_MODE_ARTWORK, NULL, false);
    CHECK_EQ_INT(imaging_core_status(), IMAGING_ST_FAILED);
    CHECK(!imaging_core_commit());
    /* an unknown mode is NONE */
    imaging_core_request(7, NULL, false);
    CHECK_EQ_INT(snap().mode, IMAGING_MODE_NONE);
}

static void test_commit_while_pending_does_nothing(void)
{
    setup();
    show_artwork(1);
    imaging_core_request(IMAGING_MODE_ARTWORK, sha(2), false);
    CHECK(!imaging_core_commit());
    CHECK(!imaging_core_commit());
    CHECK_EQ_INT(F.draws, 1);
    CHECK(shown_is(IMAGING_DIR_MEDIA, 1));         /* the old image stays */
    CHECK(imaging_core_on_image());
}

static void test_the_drawn_file_needs_no_load(void)
{
    setup();
    show_artwork(1);
    imaging_core_request(IMAGING_MODE_NONE, NULL, false);        /* not committed */
    imaging_core_request(IMAGING_MODE_ARTWORK, sha(1), false);   /* what is drawn: READY at once */
    CHECK_EQ_INT(imaging_core_status(), IMAGING_ST_READY);
    CHECK_EQ_INT(F.wakes, 1);
    CHECK(!imaging_core_work());
    CHECK(!imaging_core_commit());                               /* already drawn */
    CHECK_EQ_INT(F.draws, 1);
    /* a load in progress for something else is discarded and does not touch the drawn buffer */
    imaging_core_request(IMAGING_MODE_ARTWORK, sha(2), false);
    F.mid_load = NULL;
    imaging_core_request(IMAGING_MODE_ARTWORK, sha(1), false);
    CHECK(!imaging_core_work());                                 /* the job was dropped */
    CHECK_EQ_INT(imaging_core_status(), IMAGING_ST_READY);
    CHECK_EQ_INT(F.loads, 1);
}

static void test_buffers_alternate(void)
{
    setup();
    show_artwork(1);
    CHECK_EQ_INT(F.last_buf, 1);
    CHECK_EQ_INT(F.last_draw, 1);
    show_artwork(2);
    CHECK_EQ_INT(F.last_buf, 0);
    CHECK_EQ_INT(F.last_draw, 0);
    imaging_core_request(IMAGING_MODE_NONE, NULL, false);
    imaging_core_commit();
    show_artwork(3);                                             /* front stays 0 while hidden: loads into 1 */
    CHECK_EQ_INT(F.last_buf, 1);
    CHECK_EQ_INT(F.last_draw, 1);
    CHECK_EQ_INT(F.allocs, 1);                                   /* allocated once */
}

static void test_rotation_commits_by_itself_only_in_wallpaper_mode(void)
{
    setup();
    F.wp_has = true;
    memcpy(F.wp_sha, sha(1), 32);
    F.wp_gen = 5;
    imaging_core_request(IMAGING_MODE_WALLPAPER, NULL, false);   /* home-fw's request */
    { imaging_snapshot_t s0 = snap(); CHECK(is_file(&s0.file, IMAGING_DIR_WALLPAPERS, 1)); }
    CHECK(imaging_core_work());
    imaging_core_poll();
    CHECK_EQ_INT(F.draws, 0);                                    /* only home-fw commits its request */
    CHECK(imaging_core_commit());
    CHECK_EQ_INT(F.draws, 1);
    imaging_core_poll();                                         /* nothing changed: nothing happens */
    CHECK_EQ_INT(F.wakes, 1);
    CHECK_EQ_INT(F.draws, 1);
    /* a rotation step: gen changes with a new selection; loads and commits by itself */
    F.wp_gen = 6;
    memcpy(F.wp_sha, sha(2), 32);
    imaging_core_poll();
    CHECK_EQ_INT(F.wakes, 2);
    CHECK_EQ_INT(imaging_core_status(), IMAGING_ST_PENDING);
    CHECK(imaging_core_work());
    CHECK(is_file(&F.last_file, IMAGING_DIR_WALLPAPERS, 2));
    CHECK_EQ_INT(F.loaded, 1);                                   /* the loader nudges the timer */
    imaging_core_poll();
    CHECK_EQ_INT(F.draws, 2);
    CHECK(shown_is(IMAGING_DIR_WALLPAPERS, 2));
    imaging_core_poll();
    CHECK_EQ_INT(F.draws, 2);                                    /* once */
    /* gen changes with the same selection (an activation of the same first entry): nothing to load */
    F.wp_gen = 7;
    imaging_core_poll();
    CHECK_EQ_INT(F.wakes, 2);
    /* the selection goes away: no image, by itself */
    F.wp_gen = 8;
    F.wp_has = false;
    imaging_core_poll();
    CHECK_EQ_INT(F.draws, 3);
    CHECK_EQ_INT(F.last_draw, -1);
    /* and comes back: loads and shows by itself */
    F.wp_gen = 9;
    F.wp_has = true;
    memcpy(F.wp_sha, sha(3), 32);
    imaging_core_poll();
    CHECK(imaging_core_work());
    imaging_core_poll();
    CHECK_EQ_INT(F.draws, 4);
    CHECK(shown_is(IMAGING_DIR_WALLPAPERS, 3));
    /* ARTWORK mode: a selection change loads and commits nothing */
    show_artwork(4);
    int wakes = F.wakes, draws = F.draws, loads = F.loads;
    F.wp_gen = 10;
    memcpy(F.wp_sha, sha(5), 32);
    imaging_core_poll();
    CHECK(!imaging_core_work());
    imaging_core_poll();
    CHECK_EQ_INT(F.wakes, wakes);
    CHECK_EQ_INT(F.draws, draws);
    CHECK_EQ_INT(F.loads, loads);
    CHECK(shown_is(IMAGING_DIR_MEDIA, 4));
    /* NONE mode likewise */
    imaging_core_request(IMAGING_MODE_NONE, NULL, false);
    imaging_core_commit();
    F.wp_gen = 11;
    imaging_core_poll();
    CHECK(!imaging_core_work());
    CHECK(F.unlocked_calls);
}

static void test_selection_change_before_home_commits_waits_for_home(void)
{
    setup();
    F.wp_has = true;
    memcpy(F.wp_sha, sha(1), 32);
    imaging_core_request(IMAGING_MODE_WALLPAPER, NULL, false);
    F.wp_gen = 1;
    memcpy(F.wp_sha, sha(2), 32);
    imaging_core_poll();                                         /* replaces the job: the new selection */
    CHECK(imaging_core_work());
    CHECK(!imaging_core_work());
    CHECK(is_file(&F.last_file, IMAGING_DIR_WALLPAPERS, 2));
    imaging_core_poll();
    CHECK_EQ_INT(F.draws, 0);                                    /* still home-fw's to commit */
    CHECK_EQ_INT(F.loaded, 0);
    CHECK(imaging_core_commit());
    CHECK(shown_is(IMAGING_DIR_WALLPAPERS, 2));
}

static void test_wallpaper_without_selection(void)
{
    setup();
    imaging_core_request(IMAGING_MODE_WALLPAPER, NULL, true);    /* dbg.imaging: commits by itself */
    CHECK_EQ_INT(imaging_core_status(), IMAGING_ST_FAILED);
    CHECK_EQ_INT(F.allocs, 0);                                   /* nothing loaded yet: no buffers */
    CHECK(!imaging_core_commit());
    F.wp_gen = 1;                                                /* a profile with a wallpaper is activated */
    F.wp_has = true;
    memcpy(F.wp_sha, sha(1), 32);
    imaging_core_poll();
    CHECK_EQ_INT(F.allocs, 1);
    CHECK(imaging_core_work());
    CHECK_EQ_INT(F.loaded, 1);
    imaging_core_poll();
    CHECK_EQ_INT(F.draws, 1);
    CHECK(imaging_core_on_image());
}

static void test_dbg_requests_commit_by_themselves(void)
{
    setup();
    imaging_core_request(IMAGING_MODE_ARTWORK, sha(1), true);
    CHECK(!imaging_core_commit());
    CHECK(imaging_core_work());
    CHECK_EQ_INT(F.loaded, 1);
    imaging_core_poll();
    CHECK_EQ_INT(F.draws, 1);
    CHECK(imaging_core_on_image());
    /* a failing one hides the image by itself too */
    F.load_result = IMAGING_LOAD_FAILED;
    imaging_core_request(IMAGING_MODE_ARTWORK, sha(2), true);
    CHECK(imaging_core_work());
    imaging_core_poll();
    CHECK_EQ_INT(F.draws, 2);
    CHECK_EQ_INT(F.last_draw, -1);
    /* home-fw's request READY but not committed, then the same request through dbg.imaging: committed by itself */
    F.load_result = IMAGING_LOAD_OK;
    imaging_core_request(IMAGING_MODE_ARTWORK, sha(3), false);
    CHECK(imaging_core_work());
    imaging_core_poll();
    CHECK_EQ_INT(F.draws, 2);
    imaging_core_request(IMAGING_MODE_ARTWORK, sha(3), true);
    imaging_core_poll();
    CHECK_EQ_INT(F.draws, 3);
}

static void test_no_psram(void)
{
    setup();
    F.alloc_ok = false;
    imaging_core_request(IMAGING_MODE_ARTWORK, sha(1), false);
    CHECK_EQ_INT(imaging_core_status(), IMAGING_ST_FAILED);
    CHECK(snap().alloc_failed);
    CHECK_EQ_INT(F.wakes, 0);
    imaging_core_request(IMAGING_MODE_ARTWORK, sha(2), false);
    CHECK_EQ_INT(imaging_core_status(), IMAGING_ST_FAILED);
    F.wp_has = true;
    memcpy(F.wp_sha, sha(3), 32);
    imaging_core_request(IMAGING_MODE_WALLPAPER, NULL, false);
    CHECK_EQ_INT(imaging_core_status(), IMAGING_ST_FAILED);
    CHECK_EQ_INT(F.allocs, 1);                                   /* tried once */
    CHECK(!imaging_core_work());
    CHECK(!imaging_core_commit());
    CHECK(!imaging_core_on_image());
}

static void test_default_ops_do_nothing(void)
{
    imaging_core_init(NULL);
    imaging_core_request(IMAGING_MODE_ARTWORK, sha(1), false);
    CHECK_EQ_INT(imaging_core_status(), IMAGING_ST_FAILED);      /* no allocator: no buffers */
    CHECK(snap().alloc_failed);
    imaging_core_request(IMAGING_MODE_WALLPAPER, NULL, false);   /* no selection */
    CHECK_EQ_INT(imaging_core_status(), IMAGING_ST_FAILED);
    CHECK(!imaging_core_work());
    imaging_core_poll();
    CHECK(!imaging_core_commit());
}

static void test_start_hook(void)
{
    const m80_reg_hook_t *h = m80_reg_hook("imaging_start");
    CHECK(h != NULL);
    CHECK_EQ_INT(h->kind, M80_PHASE_LINK);
    setup();
    h->init(NULL);
    CHECK_EQ_INT(F.starts, 1);
}

/* ------------------------------------------------------------------------------------------------ dbg.imaging */

static m80_cbor_item_t dbg_get(uint8_t *buf, size_t cap)
{
    m80_cbor_writer_t w;
    m80_cbor_writer_init(&w, buf, cap);
    imaging_core_dbg(&w);
    m80_cbor_item_t it = {0};
    int n = m80_cbor_writer_finish(&w);
    if (n > 0) m80_cbor_parse(buf, (size_t)n, &it);
    return it;
}

static bool is_null(m80_cbor_item_t v) { return v.n == 1 && v.p[0] == 0xf6; }

static bool key_text(m80_cbor_item_t m, const char *k, const char *want)
{
    m80_cbor_item_t v;
    char s[80];
    if (!m80_cbor_map_get(m, k, &v)) return false;
    if (!want) return is_null(v);
    return m80_cbor_get_text_buf(v, s, sizeof s) && strcmp(s, want) == 0;
}

static long long key_uint(m80_cbor_item_t m, const char *k)
{
    m80_cbor_item_t v;
    uint64_t u;
    if (!m80_cbor_map_get(m, k, &v)) return -1;
    if (is_null(v)) return -2;
    return m80_cbor_get_uint(v, &u) ? (long long)u : -3;
}

static int key_bool(m80_cbor_item_t m, const char *k)
{
    m80_cbor_item_t v;
    bool b;
    if (!m80_cbor_map_get(m, k, &v) || !m80_cbor_get_bool(v, &b)) return -1;
    return b;
}

static void test_dbg_get(void)
{
    static const char *const KEYS[] = {"mode",    "sha",     "status",       "shown",  "on_image",
                                       "loads",   "failures", "commits", "alloc_failed", "load_ms"};
    uint8_t buf[512];
    setup();
    m80_cbor_item_t m = dbg_get(buf, sizeof buf);
    CHECK_EQ_INT(m80_cbor_type(m), M80_CBOR_MAP);
    CHECK_EQ_INT(m80_cbor_count(m), 10);
    for (size_t i = 0; i < 10; i++) { /* exactly these keys (the writer orders them canonically) */
        m80_cbor_item_t v;
        CHECK(m80_cbor_map_get(m, KEYS[i], &v));
    }
    CHECK(key_text(m, "mode", "none"));
    CHECK(key_text(m, "sha", NULL));
    CHECK(key_text(m, "status", "idle"));
    CHECK(key_text(m, "shown", NULL));
    CHECK_EQ_INT(key_bool(m, "on_image"), 0);
    CHECK_EQ_INT(key_uint(m, "loads"), 0);
    CHECK_EQ_INT(key_uint(m, "load_ms"), -2);                    /* null before any load */
    CHECK_EQ_INT(key_bool(m, "alloc_failed"), 0);

    char hex1[65], hex2[65];
    imaging_hex(sha(1), hex1);
    imaging_hex(sha(2), hex2);
    show_artwork(1);
    imaging_core_request(IMAGING_MODE_ARTWORK, sha(2), false);
    m = dbg_get(buf, sizeof buf);
    CHECK(key_text(m, "mode", "artwork"));
    CHECK(key_text(m, "sha", hex2));
    CHECK(key_text(m, "status", "pending"));
    CHECK(key_text(m, "shown", hex1));
    CHECK_EQ_INT(key_bool(m, "on_image"), 1);
    CHECK_EQ_INT(key_uint(m, "loads"), 1);
    CHECK_EQ_INT(key_uint(m, "commits"), 1);
    CHECK_EQ_INT(key_uint(m, "load_ms"), 37);
    F.load_result = IMAGING_LOAD_FAILED;
    imaging_core_work();
    m = dbg_get(buf, sizeof buf);
    CHECK(key_text(m, "status", "failed"));
    CHECK_EQ_INT(key_uint(m, "failures"), 1);
    CHECK_EQ_INT(key_uint(m, "loads"), 2);
    F.wp_has = true;
    memcpy(F.wp_sha, sha(1), 32);
    imaging_core_request(IMAGING_MODE_WALLPAPER, NULL, false);
    m = dbg_get(buf, sizeof buf);
    CHECK(key_text(m, "mode", "wallpaper"));
    CHECK(key_text(m, "sha", hex1));                              /* the selection it resolved to */
    CHECK(key_text(m, "status", "pending"));                      /* a wallpaper, not the drawn artwork file */
    F.alloc_ok = false;
    setup();
    F.alloc_ok = false;
    imaging_core_request(IMAGING_MODE_ARTWORK, sha(1), false);
    m = dbg_get(buf, sizeof buf);
    CHECK_EQ_INT(key_bool(m, "alloc_failed"), 1);
    CHECK(key_text(m, "status", "failed"));
}

static int parse(const char *mode, const char *sha_text, int extra, int *out_mode, uint8_t s[32], bool *has,
                 const char **bad)
{
    static uint8_t buf[256];
    m80_cbor_writer_t w;
    m80_cbor_writer_init(&w, buf, sizeof buf);
    m80_cbor_map_begin(&w);
    if (mode) m80_cbor_kv_text(&w, "mode", mode);
    if (sha_text) m80_cbor_kv_text(&w, "sha", sha_text);
    if (extra == 1) m80_cbor_kv_uint(&w, "mode", 7); /* (a second mode key: the first wins) */
    if (extra == 2) m80_cbor_kv_uint(&w, "sha", 7);
    if (extra == 3) m80_cbor_kv_uint(&w, "other", 1);
    m80_cbor_map_end(&w);
    m80_cbor_item_t it;
    m80_cbor_parse(buf, (size_t)m80_cbor_writer_finish(&w), &it);
    *bad = NULL;
    return imaging_dbg_parse(it, out_mode, s, has, bad);
}

static void test_dbg_set_parse(void)
{
    int mode;
    uint8_t s[32];
    bool has;
    const char *bad;
    char hex[65];
    imaging_hex(sha(1), hex);
    CHECK_EQ_INT(parse("none", NULL, 0, &mode, s, &has, &bad), 0);
    CHECK_EQ_INT(mode, IMAGING_MODE_NONE);
    CHECK(!has);
    CHECK_EQ_INT(parse("wallpaper", NULL, 3, &mode, s, &has, &bad), 0); /* unknown keys are ignored */
    CHECK_EQ_INT(mode, IMAGING_MODE_WALLPAPER);
    CHECK_EQ_INT(parse("artwork", hex, 0, &mode, s, &has, &bad), 0);
    CHECK_EQ_INT(mode, IMAGING_MODE_ARTWORK);
    CHECK(has);
    CHECK_MEM(s, 32, sha(1), 32);
    char upper[65];
    for (int i = 0; i < 65; i++) upper[i] = (char)(hex[i] >= 'a' && hex[i] <= 'f' ? hex[i] - 32 : hex[i]);
    CHECK_EQ_INT(parse("artwork", upper, 0, &mode, s, &has, &bad), 0);
    CHECK_MEM(s, 32, sha(1), 32);
    CHECK_EQ_INT(parse("wallpaper", hex, 0, &mode, s, &has, &bad), 0); /* (sha ignored for a wallpaper) */
    CHECK_EQ_INT(parse("bogus", NULL, 0, &mode, s, &has, &bad), M80_ERR_BAD_PAYLOAD);
    CHECK_STR(bad, "mode");
    CHECK_EQ_INT(parse("Artwork", hex, 0, &mode, s, &has, &bad), M80_ERR_BAD_PAYLOAD);
    CHECK_STR(bad, "mode");
    CHECK_EQ_INT(parse(NULL, NULL, 0, &mode, s, &has, &bad), M80_ERR_BAD_PAYLOAD);
    CHECK_STR(bad, "mode");
    CHECK_EQ_INT(parse(NULL, NULL, 1, &mode, s, &has, &bad), M80_ERR_BAD_PAYLOAD); /* mode 7 */
    CHECK_STR(bad, "mode");
    CHECK_EQ_INT(parse("artwork", NULL, 0, &mode, s, &has, &bad), M80_ERR_BAD_PAYLOAD);
    CHECK_STR(bad, "sha");
    CHECK_EQ_INT(parse("artwork", "zz", 0, &mode, s, &has, &bad), M80_ERR_BAD_PAYLOAD);
    CHECK_STR(bad, "sha");
    char bad_hex[65];
    memcpy(bad_hex, hex, 65);
    bad_hex[63] = 'g';
    CHECK_EQ_INT(parse("artwork", bad_hex, 0, &mode, s, &has, &bad), M80_ERR_BAD_PAYLOAD);
    CHECK_STR(bad, "sha");
    CHECK_EQ_INT(parse("none", NULL, 2, &mode, s, &has, &bad), M80_ERR_BAD_PAYLOAD); /* sha not a text */
    CHECK_STR(bad, "sha");
    uint8_t text[] = {0x64, 'n', 'o', 'n', 'e'};
    m80_cbor_item_t notmap = {text, sizeof text};
    CHECK_EQ_INT(imaging_dbg_parse(notmap, &mode, s, &has, &bad), M80_ERR_BAD_PAYLOAD);
    CHECK_STR(bad, "value");
}

TT_SUITE(run_imaging_core_tests, 1000)
{
    RUN(test_idle_before_the_first_request);
    RUN(test_request_pending_ready_commit);
    RUN(test_same_request_again_is_a_no_op);
    RUN(test_second_request_while_loading_discards_the_first);
    RUN(test_failed_commits_as_no_image);
    RUN(test_none_commits_as_no_image);
    RUN(test_commit_while_pending_does_nothing);
    RUN(test_the_drawn_file_needs_no_load);
    RUN(test_buffers_alternate);
    RUN(test_rotation_commits_by_itself_only_in_wallpaper_mode);
    RUN(test_selection_change_before_home_commits_waits_for_home);
    RUN(test_wallpaper_without_selection);
    RUN(test_dbg_requests_commit_by_themselves);
    RUN(test_no_psram);
    RUN(test_default_ops_do_nothing);
    RUN(test_start_hook);
    RUN(test_dbg_get);
    RUN(test_dbg_set_parse);
    imaging_core_init(NULL);
}
