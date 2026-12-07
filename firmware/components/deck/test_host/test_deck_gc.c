/*
 * The icon cache clean-up (docs/contracts/deck/README.md "Icons", "Clean-up on the device"; "Acceptance tests"
 * firmware, clean-up host tests), over an in-memory card: the files referenced by two profiles' sections are kept, a
 * staged .incoming/deck.cbor's files are kept, every other file and the subdirectories left empty are removed; a file
 * named by a STATE_SET only is not kept.
 *
 * And the state machine that keeps the link task responsive (deck_internal.h "The icon clean-up"): the reading in
 * bounded worker steps that remove nothing; the removals only in link steps, a few at a time within a time budget;
 * frames from the host between the last look at the staged sections and a removal make the staged sections be read
 * again first (a sync staged a section and asked for its icons meanwhile); a request while one runs starts over, also
 * from inside a worker's read; a read error removes nothing; every directory is listed in one pass.
 *
 * The cached profiles are their /hosts/<id>/deck.cbor files (the clean-up reads them there, not through
 * profile_each_section, which is the link task's).
 */
#include <string.h>
#include "deck_fixtures.h"
#include "deck_test_util.h"

static void icon_path(char *out, size_t n, const char *sha) { snprintf(out, n, "/cache/icons/%.2s/%s", sha, sha); }

static void put_icon(const char *sha)
{
    char p[128];
    icon_path(p, sizeof p, sha);
    dt_put(p, (const uint8_t *)"x", 1);
}

static bool has(const char *path) { return dt_find(path) >= 0; }
static bool has_icon(const char *sha)
{
    char p[128];
    icon_path(p, sizeof p, sha);
    return has(p);
}

/* a deck.cbor naming the given icons (one button each) */
static size_t section_naming(uint8_t *buf, size_t cap, const char *const *shas, int n)
{
    m80_cbor_writer_t w;
    m80_cbor_writer_init(&w, buf, cap);
    m80_cbor_map_begin(&w);
    m80_cbor_kv_uint(&w, "v", 1);
    m80_cbor_put_text(&w, "pages");
    m80_cbor_array_begin(&w);
    m80_cbor_map_begin(&w);
    m80_cbor_kv_text(&w, "id", "main");
    m80_cbor_kv_uint(&w, "cols", 6);
    m80_cbor_kv_uint(&w, "rows", 6);
    m80_cbor_put_text(&w, "buttons");
    m80_cbor_array_begin(&w);
    for (int i = 0; i < n; i++) {
        char id[8];
        snprintf(id, sizeof id, "b%d", i);
        uint8_t sha[32];
        dt_unhex(shas[i], sha, 32);
        m80_cbor_map_begin(&w);
        m80_cbor_kv_text(&w, "id", id);
        m80_cbor_kv_uint(&w, "x", (uint64_t)(i % 6));
        m80_cbor_kv_uint(&w, "y", (uint64_t)(i / 6));
        m80_cbor_kv_text(&w, "kind", "push");
        m80_cbor_kv_bytes(&w, "icon", sha, 32);
        m80_cbor_map_end(&w);
    }
    m80_cbor_array_end(&w);
    m80_cbor_map_end(&w);
    m80_cbor_array_end(&w);
    m80_cbor_map_end(&w);
    return (size_t)m80_cbor_writer_finish(&w);
}

#define SHA(i) DECK_FIX_ICONS[i].sha
static const char *const OTHER = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";
static const char *const STAGED = "ff112233445566778899aabbccddeeff00112233445566778899aabbccddee00";
#define STAGING_HOST "/hosts/a0a1a2a3a4a5a6a7a8a9aaabacadaeaf"

static void test_two_profiles_and_a_staged_section(void)
{
    dt_card_reset();
    /* profile 0: the example layout (11 icons); profile 1: two icons, one shared with the example; profile 2: none */
    static uint8_t p1[1024], st[1024];
    const char *const p1_icons[] = {SHA(0), OTHER};
    size_t n1 = section_naming(p1, sizeof p1, p1_icons, 2);
    dt_profile(0, DECK_FIX_SECTION, DECK_FIX_SECTION_LEN);
    dt_profile(1, p1, n1);
    dt_profile(2, NULL, 0);
    /* a sync in progress: staged section naming STAGED */
    const char *const st_icons[] = {STAGED};
    size_t ns = section_naming(st, sizeof st, st_icons, 1);
    dt_put(STAGING_HOST "/.incoming/deck.cbor", st, ns);
    dt_put(STAGING_HOST "/manifest.cbor", (const uint8_t *)"m", 1);
    dt_put_dir("/hosts/000102030405060708090a0b0c0d0e0f");          /* no staging there */
    dt_put_dir("/hosts/000102030405060708090a0b0c0d0e0f.old");      /* (not a profile's directory) */
    for (int i = 0; i < DECK_FIX_N_ICONS; i++) put_icon(SHA(i));
    put_icon(OTHER);
    put_icon(STAGED);
    /* garbage: a stale icon, one named by a STATE_SET only, a file in the wrong <hh>, a flat file, a stray name, a
       nested directory, an empty directory */
    const char *const stale = "abababababababababababababababababababababababababababababababab";
    put_icon(stale);
    char p[200];
    snprintf(p, sizeof p, "/cache/icons/%.2s/%s", "00", SHA(1));
    dt_put(p, (const uint8_t *)"x", 1);
    snprintf(p, sizeof p, "/cache/icons/%s", SHA(2));
    dt_put(p, (const uint8_t *)"x", 1);
    dt_put("/cache/icons/ab/notes.txt", (const uint8_t *)"x", 1);
    dt_put("/cache/icons/zz/deeper/x.bin", (const uint8_t *)"x", 1);
    dt_put_dir("/cache/icons/cd");
    dt_put("/cache/other.bin", (const uint8_t *)"x", 1);              /* outside /cache/icons: untouched */

    uint32_t removed = deck_gc_run(&DT_FS);
    for (int i = 0; i < DECK_FIX_N_ICONS; i++) CHECK(has_icon(SHA(i)));
    CHECK(has_icon(OTHER));
    CHECK(has_icon(STAGED));
    CHECK(!has_icon(stale));
    snprintf(p, sizeof p, "/cache/icons/%.2s/%s", "00", SHA(1));
    CHECK(!has(p));
    snprintf(p, sizeof p, "/cache/icons/%s", SHA(2));
    CHECK(!has(p));
    CHECK(!has("/cache/icons/ab/notes.txt"));
    CHECK(!has("/cache/icons/ab"));                                   /* left empty: removed */
    CHECK(!has("/cache/icons/zz"));
    CHECK(!has("/cache/icons/cd"));
    CHECK(has("/cache/other.bin"));
    CHECK(has(STAGING_HOST "/.incoming/deck.cbor"));
    CHECK_EQ_INT(removed, 5);
    CHECK_EQ_INT(dt_card.removed, 5);

    /* the sync committed and the staging went away; profile 1 was forgotten: their icons go */
    dt_drop(dt_find(STAGING_HOST "/.incoming/deck.cbor"));
    dt_forget(1);
    dt_forget(2);
    removed = deck_gc_run(&DT_FS);
    CHECK_EQ_INT(removed, 2);
    CHECK(!has_icon(OTHER) && !has_icon(STAGED));
    for (int i = 0; i < DECK_FIX_N_ICONS; i++) CHECK(has_icon(SHA(i)));
    /* nothing more to do */
    CHECK_EQ_INT(deck_gc_run(&DT_FS), 0);
    /* no profile at all: every icon goes, and the empty subdirectories */
    dt_forget(0);
    CHECK_EQ_INT(deck_gc_run(&DT_FS), DECK_FIX_N_ICONS);
    for (int i = 0; i < dt_card.n; i++) CHECK(strncmp(dt_card.f[i].path, "/cache/icons/", 13) != 0);
    CHECK(has("/cache/icons"));
    dt_card_reset();
}

static void test_no_card_or_no_cache(void)
{
    dt_card_reset();
    CHECK_EQ_INT(deck_gc_run(&DT_FS), 0);              /* no /cache/icons, no /hosts */
    deck_fs_t none = {0};
    CHECK_EQ_INT(deck_gc_run(&none), 0);
    CHECK_EQ_INT(deck_gc_run(NULL), 0);
}

static void test_many_files_in_one_directory(void)
{
    dt_card_reset();
    /* more entries than the old listing's batch (16): every unreferenced one goes */
    static char shas[40][65];
    const char *keep[1];
    for (int i = 0; i < 40; i++) {
        snprintf(shas[i], sizeof shas[i], "77%062d", i);
        put_icon(shas[i]);
    }
    keep[0] = shas[17];
    static uint8_t s[1024];
    size_t n = section_naming(s, sizeof s, keep, 1);
    dt_profile(0, s, n);
    CHECK_EQ_INT(deck_gc_run(&DT_FS), 39);
    CHECK(has_icon(shas[17]));
    dt_card_reset();
}

/* ------------------------------------------------------------------------------------------------ the state machine */

static uint32_t g_rx, g_now, g_locked, g_max_locked;
static int g_session = -1;   /* the session's computer (host index), -1: none; -2: its staging cannot be told */
static int g_staged_checks;
static uint32_t fake_rx(void *ctx)
{
    (void)ctx;
    return g_rx;
}
static int fake_session_staged(void *ctx)
{
    (void)ctx;
    if (g_locked) g_staged_checks += 1000; /* card I/O on the device: never under the lock (the counts then fail) */
    g_staged_checks++;
    if (g_session == -2) return 1;
    if (g_session < 0) return 0;
    char d[64], p[128];
    dt_host_dir(d, sizeof d, g_session);
    snprintf(p, sizeof p, "%s/.incoming/deck.cbor", d);
    return dt_find(p) >= 0;
}
static uint32_t fake_now(void) { return g_now; }
static void fake_lock(void *ctx)
{
    (void)ctx;
    CHECK_EQ_INT(g_locked, 0); /* a leaf: never taken twice, never held across a call back into the machine */
    g_locked++;
    if (g_locked > g_max_locked) g_max_locked = g_locked;
}
static void fake_unlock(void *ctx)
{
    (void)ctx;
    g_locked--;
}

static deck_gc_t *machine(const deck_fs_t *fs, uint16_t step_max, uint16_t step_ms)
{
    g_rx = g_now = g_locked = 0;
    g_session = -1;
    g_staged_checks = 0;
    const deck_gc_env_t env = {.fs = fs, .rx_count = fake_rx, .session_staged = fake_session_staged,
                               .now_ms = fake_now, .lock = fake_lock, .unlock = fake_unlock, .step_max = step_max,
                               .step_ms = step_ms};
    return deck_gc_new(&env); /* (never NULL with malloc) */
}

static deck_gc_stats_t stats(deck_gc_t *g)
{
    deck_gc_stats_t st;
    deck_gc_stats(g, &st);
    return st;
}

/* every worker step until it has nothing to do; the number of steps */
static int work_all(deck_gc_t *g)
{
    int n = 0;
    while (n < 10000 && deck_gc_work(g)) n++; /* (bounded: a loop here would be a bug the counts then show) */
    return n;
}

static char g_sha[64][65];
/* host 0 names icons 0-9, host 1 names 5-14; icons 0-39 on the card (in four subdirectories: 10 each): 25 strays */
static void card_of_two_profiles(void)
{
    dt_card_reset();
    for (int i = 0; i < 40; i++) {
        snprintf(g_sha[i], sizeof g_sha[i], "%02x%062d", 0x10 * (i / 10), i);
        put_icon(g_sha[i]);
    }
    static uint8_t a[2048], b[2048];
    const char *na[10], *nb[10];
    for (int i = 0; i < 10; i++) {
        na[i] = g_sha[i];
        nb[i] = g_sha[5 + i];
    }
    dt_profile(0, a, section_naming(a, sizeof a, na, 10));
    dt_profile(1, b, section_naming(b, sizeof b, nb, 10));
}

static void test_steps_are_bounded_and_only_the_link_task_removes(void)
{
    card_of_two_profiles();
    deck_gc_t *g = machine(&DT_FS, 4, 0);
    CHECK_EQ_INT(stats(g).state, DECK_GC_IDLE);
    CHECK(!deck_gc_work(g));                                         /* idle: nothing to read */
    bool wake = false;
    CHECK_EQ_INT(deck_gc_link_step(g, &wake), 0);
    deck_gc_request(g);
    CHECK_EQ_INT(stats(g).state, DECK_GC_READING);
    CHECK_EQ_INT(deck_gc_link_step(g, &wake), 0);                    /* reading: nothing for the link task yet */
    /* the reading, one card operation at a time: a listing or a section per step, nothing removed */
    int steps = 0;
    for (;;) {
        const int o = dt_card.opens, d = dt_card.opendirs;
        if (!deck_gc_work(g)) break;
        steps++;
        CHECK(dt_card.opens - o + dt_card.opendirs - d <= 1);
        CHECK_EQ_INT(dt_card.removed, 0);
    }
    CHECK(steps >= 2 + 2 + 2 + 1 + 4);    /* /hosts twice, two sections, two staged looks, /cache/icons, 4 subdirs */
    deck_gc_stats_t st = stats(g);
    CHECK_EQ_INT(st.state, DECK_GC_REMOVING);
    CHECK_EQ_INT(st.sections, 4);         /* two cached, two staged looks (none staged) */
    CHECK_EQ_INT(st.pending, 25 + 2);     /* the strays, and the two subdirectories left empty (0x20, 0x30) */
    /* the removals: at most step_max entries per link step */
    uint32_t total = 0;
    int link_steps = 0;
    while (stats(g).state == DECK_GC_REMOVING) {
        const int before = dt_card.removed + dt_card.rmdirs;
        total += deck_gc_link_step(g, &wake);
        CHECK(dt_card.removed + dt_card.rmdirs - before <= 4);
        CHECK(!deck_gc_work(g));          /* removing: the worker has nothing to do */
        link_steps++;
        CHECK(link_steps < 100);
        if (link_steps >= 100) break;
    }
    CHECK_EQ_INT(link_steps, (27 + 3) / 4);
    CHECK_EQ_INT(total, 25);
    st = stats(g);
    CHECK_EQ_INT(st.state, DECK_GC_IDLE);
    CHECK_EQ_INT(st.runs, 1);
    CHECK_EQ_INT(st.removed, 25);
    for (int i = 0; i < 15; i++) CHECK(has_icon(g_sha[i]));
    for (int i = 15; i < 40; i++) CHECK(!has_icon(g_sha[i]));
    CHECK(has("/cache/icons/00") && has("/cache/icons/10") && !has("/cache/icons/20") && !has("/cache/icons/30"));
    CHECK(!wake);
    CHECK_EQ_INT(g_locked, 0);
    CHECK_EQ_INT(g_max_locked, 1);
    deck_gc_delete(g);
    dt_card_reset();
}

/* a slow card: every removal takes 7 ms of the fake clock */
static bool slow_remove(void *ctx, const char *path)
{
    g_now += 7;
    return dt_remove(ctx, path);
}
static bool slow_rmdir(void *ctx, const char *path)
{
    g_now += 7;
    return dt_rmdir(ctx, path);
}

static void test_a_removal_step_keeps_its_time_budget(void)
{
    card_of_two_profiles();
    static deck_fs_t slow;
    slow = DT_FS;
    slow.remove = slow_remove;
    slow.rmdir = slow_rmdir;
    deck_gc_t *g = machine(&slow, 16, 20);
    deck_gc_request(g);
    work_all(g);
    /* no removal is started 20 ms or more into a step; one always is */
    bool wake = false;
    uint32_t total = 0;
    int steps = 0;
    while (stats(g).state == DECK_GC_REMOVING && steps < 100) {
        const int before = dt_card.removed + dt_card.rmdirs;
        total += deck_gc_link_step(g, &wake);
        const int did = dt_card.removed + dt_card.rmdirs - before;
        CHECK(did >= 1 && did <= 3);                                 /* at 0, 7 and 14 ms; not at 21 */
        steps++;
    }
    CHECK_EQ_INT(total, 25);
    CHECK_EQ_INT(steps, (27 + 2) / 3);
    CHECK_EQ_INT(stats(g).max_link_step_ms, 21);
    deck_gc_delete(g);
    dt_card.removed = dt_card.rmdirs = 0;
    dt_card_reset();
}

static void test_frames_before_a_removal_read_the_staged_sections_again(void)
{
    card_of_two_profiles();
    deck_gc_t *g = machine(&DT_FS, 4, 0);
    deck_gc_request(g);
    work_all(g);
    CHECK_EQ_INT(stats(g).state, DECK_GC_REMOVING);
    /* meanwhile a third computer's sync: it staged its section (naming two of the strays) and asked for (STATed) its
     * icons -- frames the link task received */
    static uint8_t c[1024];
    const char *const nc[] = {g_sha[20], g_sha[30]};
    char d[64], path[128];
    dt_host_dir(d, sizeof d, 3);
    snprintf(path, sizeof path, "%s/.incoming/deck.cbor", d);
    dt_put(path, c, section_naming(c, sizeof c, nc, 2));
    g_session = 3;
    g_rx += 3;
    bool wake = false;
    CHECK_EQ_INT(deck_gc_link_step(g, &wake), 0);                   /* no removal: the staged sections first */
    CHECK(wake);
    CHECK_EQ_INT(dt_card.removed, 0);
    deck_gc_stats_t st = stats(g);
    CHECK_EQ_INT(st.state, DECK_GC_READING);
    CHECK_EQ_INT(st.rescans, 1);
    work_all(g);
    CHECK_EQ_INT(stats(g).state, DECK_GC_REMOVING);
    /* and frames again (the host's next STAT), after that look: another look before any removal */
    g_rx++;
    wake = false;
    CHECK_EQ_INT(deck_gc_link_step(g, &wake), 0);
    CHECK(wake && stats(g).rescans == 2 && dt_card.removed == 0);
    work_all(g);
    uint32_t total = 0;
    for (int i = 0; i < 100 && stats(g).state == DECK_GC_REMOVING; i++) total += deck_gc_link_step(g, &wake);
    CHECK_EQ_INT(total, 23);
    CHECK(has_icon(g_sha[20]) && has_icon(g_sha[30]));               /* named by the staged section: kept */
    CHECK(has("/cache/icons/20") && has("/cache/icons/30"));         /* (not empty now: they stay) */
    for (int i = 15; i < 40; i++)
        if (i != 20 && i != 30) CHECK(!has_icon(g_sha[i]));
    CHECK_EQ_INT(stats(g).runs, 1);
    deck_gc_delete(g);

    /* the same, but the staging comes with no frame counted: nothing protects its icons (on the device a sync is
     * frames: this is why the count is the guard) */
    card_of_two_profiles();
    g = machine(&DT_FS, 64, 0);
    deck_gc_request(g);
    work_all(g);
    dt_put(path, c, section_naming(c, sizeof c, nc, 2));
    CHECK_EQ_INT(deck_gc_link_step(g, &wake), 25);
    CHECK(!has_icon(g_sha[20]) && !has_icon(g_sha[30]));
    deck_gc_delete(g);
    dt_card_reset();
}

static void test_frames_without_a_sync_cost_a_check_not_a_rescan(void)
{
    /* steady traffic from the computer (stats, pings), nothing staged by the session's computer: every step that sees
     * new frames looks for its staged section once, finds none, and removes */
    card_of_two_profiles();
    deck_gc_t *g = machine(&DT_FS, 4, 0);
    g_session = 1;                                                   /* a session, no sync in progress */
    deck_gc_request(g);
    work_all(g);
    bool wake = false;
    uint32_t total = 0;
    int steps = 0;
    while (stats(g).state == DECK_GC_REMOVING && steps < 100) {
        g_rx += 2;                                                   /* frames between every two steps */
        total += deck_gc_link_step(g, &wake);
        steps++;
    }
    deck_gc_stats_t st = stats(g);
    CHECK_EQ_INT(total, 25);
    CHECK_EQ_INT(st.rescans, 0);
    CHECK_EQ_INT(st.checks, steps);
    CHECK_EQ_INT(g_staged_checks, steps);
    CHECK(!wake);
    /* no frames: no check at all */
    card_of_two_profiles();
    deck_gc_delete(g);
    g = machine(&DT_FS, 4, 0);
    deck_gc_request(g);
    work_all(g);
    while (stats(g).state == DECK_GC_REMOVING) deck_gc_link_step(g, &wake);
    CHECK_EQ_INT(g_staged_checks, 0);
    /* the session's staging cannot be told (an I/O error): read the staged sections again, as if it were there */
    card_of_two_profiles();
    deck_gc_delete(g);
    g = machine(&DT_FS, 4, 0);
    deck_gc_request(g);
    work_all(g);
    g_session = -2;
    g_rx++;
    CHECK_EQ_INT(deck_gc_link_step(g, &wake), 0);
    CHECK(wake && stats(g).rescans == 1 && dt_card.removed == 0);
    deck_gc_delete(g);
    dt_card_reset();
}

static deck_gc_t *s_hook_gc;
/* inside the worker's read of host 1's section: host 0 is forgotten and on_store_changed asks again */
static void forget_0_and_request(void)
{
    dt_forget(0);
    deck_gc_request(s_hook_gc);
}

static void test_a_request_starts_over(void)
{
    /* between two worker steps */
    card_of_two_profiles();
    deck_gc_t *g = machine(&DT_FS, 16, 0);
    deck_gc_request(g);
    CHECK(deck_gc_work(g) && deck_gc_work(g));                      /* /hosts, host 0's section */
    dt_forget(1);                                                    /* FORGET: icons 10-14 are no longer named */
    deck_gc_request(g);
    deck_gc_stats_t st = stats(g);
    CHECK_EQ_INT(st.restarts, 1);
    CHECK_EQ_INT(st.requests, 2);
    work_all(g);
    bool wake = false;
    uint32_t total = 0;
    for (int i = 0; i < 100 && stats(g).state == DECK_GC_REMOVING; i++) total += deck_gc_link_step(g, &wake);
    CHECK_EQ_INT(total, 30);
    for (int i = 0; i < 10; i++) CHECK(has_icon(g_sha[i]));
    for (int i = 10; i < 40; i++) CHECK(!has_icon(g_sha[i]));
    CHECK_EQ_INT(stats(g).runs, 1);
    deck_gc_delete(g);

    /* in the middle of a worker's read (the link task asks while the worker reads): that read's result is dropped */
    card_of_two_profiles();
    g = machine(&DT_FS, 16, 0);
    s_hook_gc = g;
    dt_card.hook_path = "/hosts/01000000000000000000000000000000/deck.cbor";
    dt_card.hook = forget_0_and_request;
    deck_gc_request(g);
    work_all(g);
    st = stats(g);
    CHECK(dt_card.hook == NULL);                                     /* (it ran) */
    CHECK_EQ_INT(st.restarts, 1);
    CHECK_EQ_INT(st.aborted, 0);
    total = 0;
    for (int i = 0; i < 100 && stats(g).state == DECK_GC_REMOVING; i++) total += deck_gc_link_step(g, &wake);
    CHECK_EQ_INT(total, 30);                                          /* 0-4 (host 0's only) and 15-39 */
    for (int i = 5; i < 15; i++) CHECK(has_icon(g_sha[i]));
    for (int i = 0; i < 5; i++) CHECK(!has_icon(g_sha[i]));
    CHECK_EQ_INT(g_locked, 0);
    deck_gc_delete(g);
    dt_card_reset();
}

static void test_a_read_error_removes_nothing(void)
{
    card_of_two_profiles();
    dt_card.fail_read = "/hosts/01000000000000000000000000000000/deck.cbor";
    CHECK_EQ_INT(deck_gc_run(&DT_FS), 0);
    for (int i = 0; i < 40; i++) CHECK(has_icon(g_sha[i]));
    deck_gc_t *g = machine(&DT_FS, 16, 0);
    deck_gc_request(g);
    work_all(g);
    deck_gc_stats_t st = stats(g);
    CHECK_EQ_INT(st.state, DECK_GC_IDLE);
    CHECK_EQ_INT(st.aborted, 1);
    CHECK_EQ_INT(st.runs, 0);
    CHECK_EQ_INT(dt_card.removed, 0);
    /* the card readable again: the next request does the work */
    dt_card.fail_read = NULL;
    deck_gc_request(g);
    work_all(g);
    bool wake = false;
    uint32_t total = 0;
    for (int i = 0; i < 100 && stats(g).state == DECK_GC_REMOVING; i++) total += deck_gc_link_step(g, &wake);
    CHECK_EQ_INT(total, 25);
    deck_gc_delete(g);
    dt_card_reset();
}

static void test_every_directory_is_listed_in_one_pass(void)
{
    dt_card_reset();
    static char shas[300][65];
    for (int i = 0; i < 300; i++) {
        snprintf(shas[i], sizeof shas[i], "aa%062d", i);
        put_icon(shas[i]);
    }
    static uint8_t s[1024];
    const char *keep[] = {shas[123]};
    dt_profile(0, s, section_naming(s, sizeof s, keep, 1));
    CHECK_EQ_INT(deck_gc_run(&DT_FS), 299);
    CHECK(has_icon(shas[123]));
    /* /hosts twice (one entry), /cache/icons (one), /cache/icons/aa (300): every entry read once, plus each end */
    CHECK_EQ_INT(dt_card.opendirs, 4);
    CHECK_EQ_INT(dt_card.readdirs, (1 + 1 + 1 + 300) + 4);
    /* one open per section looked at (host 0's, its staging) and one or more reads of 512 bytes each */
    CHECK_EQ_INT(dt_card.opens, 2);
    dt_card_reset();
}

TT_SUITE(run_deck_gc_tests, 1000)
{
    RUN(test_two_profiles_and_a_staged_section);
    RUN(test_no_card_or_no_cache);
    RUN(test_many_files_in_one_directory);
    RUN(test_steps_are_bounded_and_only_the_link_task_removes);
    RUN(test_a_removal_step_keeps_its_time_budget);
    RUN(test_frames_before_a_removal_read_the_staged_sections_again);
    RUN(test_frames_without_a_sync_cost_a_check_not_a_rescan);
    RUN(test_a_request_starts_over);
    RUN(test_a_read_error_removes_nothing);
    RUN(test_every_directory_is_listed_in_one_pass);
}
