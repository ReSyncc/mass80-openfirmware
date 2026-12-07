/*
 * Activation (docs/contracts/profiles/README.md "Activation (device)" and the firmware seam's rules): every row of the
 * activation table; every registered section called exactly once per activation, in (order, id), with statuses NONE,
 * ABSENT, PRESENT, TOO_LARGE (a file of max_bytes + 1) and UNREADABLE (read fault); on_store_changed after COMMIT,
 * FORGET and eviction only, after the activation callbacks; ACTIVE only while a session is live; last_used stamped
 * once the clock is valid; staging gone after a HELLO or a restart between BEGIN and COMMIT.
 */
#include <stdio.h>
#include <string.h>
#include "profile_fixtures.h"
#include "profile_testkit.h"
#include "tiny_test.h"

/* ------------------------------------------------------------------------------------------------ sections */

#define LOG_MAX 64
typedef struct {
    char what;               /* 'a' activate, 's' store changed */
    const char *who;
    profile_activation_t a;
    profile_section_status_t status;
    size_t len;
    uint8_t data[32];
} ev_t;
static ev_t g_log[LOG_MAX];
static int g_nlog;

static void on_act(void *ctx, const profile_activation_t *a, const profile_section_data_t *d)
{
    if (g_nlog >= LOG_MAX) return;
    ev_t *e = &g_log[g_nlog++];
    memset(e, 0, sizeof *e);
    e->what = 'a';
    e->who = ctx;
    e->a = *a;
    e->status = d->status;
    e->len = d->len;
    if (d->data) memcpy(e->data, d->data, d->len < sizeof e->data ? d->len : sizeof e->data);
    /* PRESENT and only PRESENT carries data */
    if ((d->status == PROFILE_SECTION_PRESENT) != (d->data != NULL)) e->what = '!';
}

static void on_store(void *ctx)
{
    if (g_nlog >= LOG_MAX) return;
    ev_t *e = &g_log[g_nlog++];
    memset(e, 0, sizeof *e);
    e->what = 's';
    e->who = ctx;
}

/* callback order: gamma (5), alpha (10, "t_alpha"), beta (10, "t_beta"), delta (30) */
static profile_section_t s_alpha = { .id = "t_alpha", .name = "alpha", .max_bytes = 8, .order = 10,
                                     .on_activate = on_act, .on_store_changed = on_store, .ctx = (void *)"alpha" };
static profile_section_t s_beta = { .id = "t_beta", .name = "beta", .max_bytes = 16, .order = 10,
                                    .on_activate = on_act, .ctx = (void *)"beta" };
static profile_section_t s_gamma = { .id = "t_gamma", .name = "gamma", .max_bytes = 100, .order = 5,
                                     .on_activate = on_act, .on_store_changed = on_store, .ctx = (void *)"gamma" };
static profile_section_t s_delta = { .id = "t_delta", .name = "delta", .max_bytes = 64, .order = 30,
                                     .on_activate = on_act, .ctx = (void *)"delta" };
static profile_section_t *g_list;
static const char *const ORDER[4] = { "gamma", "alpha", "beta", "delta" };

static profile_section_t *const *sections(void)
{
    g_list = NULL;
    profile_section_insert(&g_list, &s_delta); /* any registration order */
    profile_section_insert(&g_list, &s_beta);
    profile_section_insert(&g_list, &s_gamma);
    profile_section_insert(&g_list, &s_alpha);
    return &g_list;
}

static const uint8_t A8[8] = { 'a', 'l', 'p', 'h', 'a', '-', '8', '!' };  /* exactly max_bytes: PRESENT */
static uint8_t B17[17];                                                     /* max_bytes + 1: TOO_LARGE */
static const uint8_t G10[10] = { 'g', 'a', 'm', 'm', 'a', 0, 1, 2, 3, 4 }; /* read fault: UNREADABLE */
static const uint8_t REV1[8] = { 9, 9, 9, 9, 9, 9, 9, 1 }, REV2[8] = { 9, 9, 9, 9, 9, 9, 9, 2 };
static const uint8_t HOST_B[16] = { 0xb0, 0xb1, 0xb2, 0xb3, 0xb4, 0xb5, 0xb6, 0xb7,
                                    0xb8, 0xb9, 0xba, 0xbb, 0xbc, 0xbd, 0xbe, 0xbf };

/* Host A (Work Mac): alpha PRESENT, beta TOO_LARGE, gamma UNREADABLE, delta ABSENT. */
static kit_t *start(void)
{
    kit_t *k = kit_start(sections());
    memset(B17, 'b', sizeof B17);
    const kit_file_t f[] = { { "alpha.cbor", A8, sizeof A8 }, { "beta.cbor", B17, sizeof B17 },
                             { "gamma.cbor", G10, sizeof G10 } };
    kit_seed(k, fx_work, REV1, "Work Mac", f, 3, 0);
    kit_seed(k, HOST_B, REV1, "Other", f, 1, 0);
    strcpy(k->tfs.fail_read, kit_path(fx_work, "", "gamma.cbor"));
    kit_reboot(k);
    g_nlog = 0;
    k->nevt = 0;
    return k;
}

/* The last activation: 4 calls in ORDER with this source/host/statuses. */
static bool activated(int from, profile_source_t src, const uint8_t *host, const uint8_t *rev, const char *name,
                      const profile_section_status_t st[4])
{
    if (g_nlog - from < 4) {
        fprintf(stderr, "  %d callbacks, want 4\n", g_nlog - from);
        return false;
    }
    for (int i = 0; i < 4; i++) {
        const ev_t *e = &g_log[from + i];
        if (e->what != 'a' || strcmp(e->who, ORDER[i]) != 0 || e->a.source != src || e->status != st[i] ||
            e->a.has_host != (host != NULL)) {
            fprintf(stderr, "  callback %d: %c %s source %d status %d (want %s %d %d)\n", i, e->what, e->who,
                    e->a.source, e->status, ORDER[i], src, st[i]);
            return false;
        }
        if (host && (memcmp(e->a.host_id, host, 16) != 0 || memcmp(e->a.rev, rev, 8) != 0 ||
                     strcmp(e->a.name, name) != 0))
            return false;
        if (!host && e->a.name[0]) return false;
    }
    return true;
}

static bool active_evt(kit_t *k, int n, const char *src, const uint8_t *host, const uint8_t *rev)
{
    if (k->nevt != n) {
        fprintf(stderr, "  %d ACTIVE EVTs, want %d\n", k->nevt, n);
        return false;
    }
    uint8_t h[16], r[8];
    bool has;
    char s[16];
    if (!kit_last_active(k, h, &has, r, s, sizeof s) || strcmp(s, src) != 0 || has != (host != NULL)) return false;
    return !host || (memcmp(h, host, 16) == 0 && memcmp(r, rev, 8) == 0);
}

static int count(char what)
{
    int n = 0;
    for (int i = 0; i < g_nlog; i++) n += g_log[i].what == what;
    return n;
}

static const profile_section_status_t NONE4[4] = { PROFILE_SECTION_NONE, PROFILE_SECTION_NONE, PROFILE_SECTION_NONE,
                                                   PROFILE_SECTION_NONE };
static const profile_section_status_t A_STATUS[4] = { PROFILE_SECTION_UNREADABLE, PROFILE_SECTION_PRESENT,
                                                      PROFILE_SECTION_TOO_LARGE, PROFILE_SECTION_ABSENT };

/* ------------------------------------------------------------------------------------------------ rows */

static void test_profile_activation_boot_is_neutral_and_silent(void)
{
    kit_t *k = kit_start(sections());
    g_nlog = 0;
    profile_core_boot(&k->core);
    CHECK(activated(0, PROFILE_SOURCE_NEUTRAL, NULL, NULL, NULL, NONE4));
    CHECK_EQ_INT(g_nlog, 4);
    CHECK_EQ_INT(k->nevt, 0);                       /* no session yet: no ACTIVE */
    CHECK_EQ_INT(k->core.activations, 1);
    profile_activation_t a;
    profile_core_active(&k->core, &a);
    CHECK_EQ_INT(a.source, PROFILE_SOURCE_NEUTRAL);
    CHECK(!a.has_host);
    kit_stop(k);
}

/* The boot activation is the start-up stage "profile": begun before the first section callback, ended after the last
 * (the environment's boot_stage; the device's calls boot_stage_start / boot_stage_done, components/boot). */
static int g_stage_begun_at = -1, g_stage_done_at = -1;
static void stage(void *ctx, bool done)
{
    (void)ctx;
    if (done) g_stage_done_at = g_nlog;
    else g_stage_begun_at = g_nlog;
}

static void test_profile_activation_boot_is_the_profile_stage(void)
{
    kit_t *k = kit_start(sections());
    k->core.env.boot_stage = stage;
    g_nlog = 0;
    g_stage_begun_at = g_stage_done_at = -1;
    profile_core_boot(&k->core);
    CHECK_EQ_INT(g_stage_begun_at, 0);              /* before any section's callback */
    CHECK_EQ_INT(g_nlog, 4);
    CHECK_EQ_INT(g_stage_done_at, 4);               /* after all of them */
    g_stage_begun_at = g_stage_done_at = -1;
    kit_hello(k, NULL);                             /* other activations are not start-up */
    CHECK_EQ_INT(g_stage_begun_at, -1);
    CHECK_EQ_INT(g_stage_done_at, -1);
    kit_stop(k);
}

static void test_profile_activation_handshake_rows(void)
{
    kit_t *k = start();
    /* HELLO with a cached host: its profile, every status; data of PRESENT exactly the file */
    kit_hello(k, fx_work);
    CHECK(activated(0, PROFILE_SOURCE_CACHE, fx_work, REV1, "Work Mac", A_STATUS));
    CHECK_EQ_INT(g_nlog, 4);
    CHECK_EQ_INT(g_log[1].len, sizeof A8);
    CHECK_MEM(g_log[1].data, sizeof A8, A8, sizeof A8);
    CHECK_EQ_INT(g_log[2].len, 0);                  /* TOO_LARGE: not read */
    CHECK(active_evt(k, 1, "cache", fx_work, REV1));
    CHECK_EQ_INT(k->core.ndbg, 4);
    CHECK_EQ_INT(k->core.dbg[2].bytes, sizeof B17); /* dbg.profile shows the size it refused */
    CHECK_EQ_INT(count('s'), 0);                    /* a handshake changes nothing on the card */
    /* the same HELLO again: every section once more, identical content */
    kit_hello(k, fx_work);
    CHECK(activated(4, PROFILE_SOURCE_CACHE, fx_work, REV1, "Work Mac", A_STATUS));
    CHECK(active_evt(k, 2, "cache", fx_work, REV1));
    /* a host with no cached profile: neutral */
    static const uint8_t unknown[16] = { 0xee };
    kit_hello(k, unknown);
    CHECK(activated(8, PROFILE_SOURCE_NEUTRAL, NULL, NULL, NULL, NONE4));
    CHECK(active_evt(k, 3, "neutral", NULL, NULL));
    /* a HELLO without host_id: neutral */
    kit_hello(k, fx_work);
    kit_hello(k, NULL);
    CHECK(activated(16, PROFILE_SOURCE_NEUTRAL, NULL, NULL, NULL, NONE4));
    CHECK(active_evt(k, 5, "neutral", NULL, NULL));
    /* no SD card: neutral even for a cached host, and every request ERR 4 */
    k->tfs.no_media = true;
    kit_hello(k, fx_work);
    CHECK(activated(20, PROFILE_SOURCE_NEUTRAL, NULL, NULL, NULL, NONE4));
    CHECK(active_evt(k, 6, "neutral", NULL, NULL));
    CHECK_EQ_INT(kit_req(k, PROFILE_STATE, NULL, 0), M80_ERR_NOT_FOUND);
    CHECK_EQ_INT(count('s'), 0);
    CHECK_EQ_INT(k->core.activations, 1 + 6);       /* the boot one and six handshakes */
    kit_stop(k);
}

static void test_profile_activation_runs_before_the_first_request(void)
{
    kit_t *k = start();
    profile_core_hello(&k->core, true, fx_work); /* no tick yet */
    CHECK_EQ_INT(g_nlog, 0);
    CHECK_EQ_INT(kit_req(k, PROFILE_STATE, NULL, 0), 0);
    CHECK(activated(0, PROFILE_SOURCE_CACHE, fx_work, REV1, "Work Mac", A_STATUS));
    CHECK(active_evt(k, 1, "cache", fx_work, REV1));
    profile_core_tick(&k->core);               /* and only once */
    CHECK_EQ_INT(g_nlog, 4);
    CHECK_EQ_INT(k->nevt, 1);
    /* the link is lost: nothing happens, ever -- the profile stays active, no ACTIVE */
    for (int i = 0; i < 300; i++) profile_core_tick(&k->core);
    CHECK_EQ_INT(g_nlog, 4);
    CHECK_EQ_INT(k->nevt, 1);
    profile_activation_t a;
    profile_core_active(&k->core, &a);
    CHECK(a.has_host && a.source == PROFILE_SOURCE_CACHE && memcmp(a.host_id, fx_work, 16) == 0);
    CHECK_STR(a.name, "Work Mac");
    kit_stop(k);
}

static void test_profile_activation_commit_and_store_changes(void)
{
    kit_t *k = start();
    kit_hello(k, fx_work);
    const int base = g_nlog;
    /* a failed COMMIT: nothing (no activation, no store change, no ACTIVE) */
    uint8_t p[512];
    size_t n = kit_begin_payload(p, sizeof p, REV2, "Work Mac 2");
    CHECK_EQ_INT(kit_req(k, PROFILE_BEGIN, p, n), 0);
    const kit_file_t want[] = { { "alpha.cbor", "new-8b!!", 8 }, { "delta.cbor", "delta", 5 } };
    n = kit_commit_payload(p, sizeof p, REV2, want, 2);
    CHECK_EQ_INT(kit_req(k, PROFILE_COMMIT, p, n), M80_ERR_NOT_FOUND);
    profile_core_tick(&k->core);
    CHECK_EQ_INT(g_nlog, base);
    CHECK_EQ_INT(k->nevt, 1);
    /* BEGIN without eviction, STATE, LIST: no store change either */
    CHECK_EQ_INT(kit_req(k, PROFILE_LIST, NULL, 0), 0);
    profile_core_tick(&k->core);
    CHECK_EQ_INT(count('s'), 0);
    /* the COMMIT succeeds: response first, then (next tick) sync to every section, then on_store_changed */
    kit_stage(k, fx_work, "alpha.cbor", "new-8b!!", 8);
    kit_stage(k, fx_work, "delta.cbor", "delta", 5);
    CHECK_EQ_INT(kit_req(k, PROFILE_COMMIT, p, n), 0);
    CHECK_EQ_INT(g_nlog, base);
    CHECK_EQ_INT(k->nevt, 1);
    profile_core_tick(&k->core);
    const profile_section_status_t st[4] = { PROFILE_SECTION_ABSENT, PROFILE_SECTION_PRESENT, PROFILE_SECTION_ABSENT,
                                             PROFILE_SECTION_PRESENT };
    CHECK(activated(base, PROFILE_SOURCE_SYNC, fx_work, REV2, "Work Mac 2", st));
    CHECK_MEM(g_log[base + 1].data, 8, "new-8b!!", 8);
    CHECK_MEM(g_log[base + 3].data, 5, "delta", 5);
    CHECK(active_evt(k, 2, "sync", fx_work, REV2));
    CHECK_EQ_INT(g_nlog, base + 6);                  /* + on_store_changed of the two sections that have one */
    CHECK(g_log[base + 4].what == 's' && strcmp(g_log[base + 4].who, "gamma") == 0);
    CHECK(g_log[base + 5].what == 's' && strcmp(g_log[base + 5].who, "alpha") == 0);
    profile_core_tick(&k->core);
    CHECK_EQ_INT(g_nlog, base + 6);                  /* once */
    CHECK_EQ_INT(k->core.store_changes, 1);

    /* FORGET of another profile: on_store_changed only */
    n = kit_forget_payload(p, sizeof p, HOST_B);
    CHECK_EQ_INT(kit_req(k, PROFILE_FORGET, p, n), 0);
    profile_core_tick(&k->core);
    CHECK_EQ_INT(g_nlog, base + 8);
    CHECK(g_log[base + 6].what == 's' && g_log[base + 7].what == 's');
    CHECK_EQ_INT(k->nevt, 2);
    /* FORGET of the active profile: neutral to every section, ACTIVE neutral, then on_store_changed */
    n = kit_forget_payload(p, sizeof p, fx_work);
    CHECK_EQ_INT(kit_req(k, PROFILE_FORGET, p, n), 0);
    CHECK(!kit_exists(k, kit_path(fx_work, "", NULL)));
    profile_core_tick(&k->core);
    CHECK(activated(base + 8, PROFILE_SOURCE_NEUTRAL, NULL, NULL, NULL, NONE4));
    CHECK(active_evt(k, 3, "neutral", NULL, NULL));
    CHECK_EQ_INT(g_nlog, base + 14);
    CHECK(g_log[base + 12].what == 's' && g_log[base + 13].what == 's');
    CHECK_EQ_INT(k->core.store_changes, 3);
    kit_stop(k);
}

static void test_profile_activation_eviction_changes_store_only(void)
{
    kit_t *k = kit_start(sections());
    for (int i = 1; i <= 16; i++) {
        uint8_t id[16] = { 0x77 };
        id[15] = (uint8_t)i;
        const kit_file_t f[] = { { "alpha.cbor", A8, sizeof A8 } };
        kit_seed(k, id, REV1, "P", f, 1, (uint64_t)i);
    }
    kit_reboot(k);
    kit_hello(k, HOST_B); /* not cached: neutral */
    g_nlog = 0;
    const int evts = k->nevt;
    uint8_t p[128];
    size_t n = kit_begin_payload(p, sizeof p, REV1, "B");
    CHECK_EQ_INT(kit_req(k, PROFILE_BEGIN, p, n), 0);
    profile_core_tick(&k->core);
    CHECK_EQ_INT(g_nlog, 2);
    CHECK(g_log[0].what == 's' && g_log[1].what == 's');
    CHECK_EQ_INT(k->nevt, evts);
    kit_stop(k);
}

static void test_profile_activation_last_used_and_clock(void)
{
    kit_t *k = start();
    profile_manifest_t m;
    uint64_t used = 1;
    /* activated before the clock is valid: 0 ... */
    kit_hello(k, fx_work);
    CHECK_EQ_INT(profile_store_load(&k->core.store, fx_work, &m, NULL, &used), 0);
    CHECK_EQ_INT(used, 0);
    profile_core_tick(&k->core);
    CHECK_EQ_INT(profile_store_load(&k->core.store, fx_work, &m, NULL, &used), 0);
    CHECK_EQ_INT(used, 0);
    /* ... stamped as soon as it is */
    k->clock_valid = true;
    k->now = 1794500123;
    profile_core_tick(&k->core);
    CHECK_EQ_INT(profile_store_load(&k->core.store, fx_work, &m, NULL, &used), 0);
    CHECK_EQ_INT(used, 1794500123);
    k->now = 1794509999;
    profile_core_tick(&k->core); /* once */
    CHECK_EQ_INT(profile_store_load(&k->core.store, fx_work, &m, NULL, &used), 0);
    CHECK_EQ_INT(used, 1794500123);
    /* an activation with a valid clock records the time at once */
    kit_hello(k, fx_work);
    CHECK_EQ_INT(profile_store_load(&k->core.store, fx_work, &m, NULL, &used), 0);
    CHECK_EQ_INT(used, 1794509999);
    /* the stamp survives a restart (it is on the card), the clock does not */
    k->clock_valid = false;
    kit_reboot(k);
    CHECK_EQ_INT(profile_store_load(&k->core.store, fx_work, &m, NULL, &used), 0);
    CHECK_EQ_INT(used, 1794509999);
    kit_stop(k);
}

static void test_profile_activation_hello_or_restart_between_begin_and_commit(void)
{
    kit_t *k = start();
    kit_hello(k, fx_work);
    uint8_t p[512];
    size_t n = kit_begin_payload(p, sizeof p, REV2, "Work Mac");
    CHECK_EQ_INT(kit_req(k, PROFILE_BEGIN, p, n), 0);
    kit_stage(k, fx_work, "alpha.cbor", "new-8b!!", 8);
    /* a HELLO: staging gone, the previous profile active, the BEGIN void */
    const int base = g_nlog;
    kit_hello(k, fx_work);
    CHECK(!kit_exists(k, kit_path(fx_work, "", ".incoming")));
    CHECK(activated(base, PROFILE_SOURCE_CACHE, fx_work, REV1, "Work Mac", A_STATUS));
    const kit_file_t want[] = { { "alpha.cbor", "new-8b!!", 8 } };
    n = kit_commit_payload(p, sizeof p, REV2, want, 1);
    CHECK_EQ_INT(kit_req(k, PROFILE_COMMIT, p, n), M80_ERR_BAD_PAYLOAD);
    CHECK_STR(k->msg, "rev");
    /* a restart: the same */
    n = kit_begin_payload(p, sizeof p, REV2, "Work Mac");
    CHECK_EQ_INT(kit_req(k, PROFILE_BEGIN, p, n), 0);
    kit_stage(k, fx_work, "alpha.cbor", "new-8b!!", 8);
    kit_stage(k, HOST_B, "zzz.cbor", "z", 1); /* another host's staging, left by an earlier session */
    kit_reboot(k);
    CHECK(!kit_exists(k, kit_path(fx_work, "", ".incoming")));
    CHECK(!kit_exists(k, kit_path(HOST_B, "", ".incoming")));
    const int b2 = g_nlog;
    kit_hello(k, fx_work);
    CHECK(activated(b2, PROFILE_SOURCE_CACHE, fx_work, REV1, "Work Mac", A_STATUS));
    n = kit_commit_payload(p, sizeof p, REV2, want, 1);
    CHECK_EQ_INT(kit_req(k, PROFILE_COMMIT, p, n), M80_ERR_BAD_PAYLOAD);
    /* a HELLO also clears every other host's staging */
    n = kit_begin_payload(p, sizeof p, REV2, "Work Mac");
    CHECK_EQ_INT(kit_req(k, PROFILE_BEGIN, p, n), 0);
    kit_hello(k, HOST_B);
    CHECK(!kit_exists(k, kit_path(fx_work, "", ".incoming")));
    kit_stop(k);
}

static void test_profile_activation_two_hosts_alternate_across_restarts(void)
{
    kit_t *k = start();
    for (int round = 0; round < 3; round++) {
        kit_hello(k, fx_work);
        profile_activation_t a;
        profile_core_active(&k->core, &a);
        CHECK(a.has_host && memcmp(a.host_id, fx_work, 16) == 0 && strcmp(a.name, "Work Mac") == 0);
        kit_reboot(k);
        profile_core_active(&k->core, &a);
        CHECK(!a.has_host); /* neutral at boot */
        kit_hello(k, HOST_B);
        profile_core_active(&k->core, &a);
        CHECK(a.has_host && memcmp(a.host_id, HOST_B, 16) == 0 && strcmp(a.name, "Other") == 0);
        kit_reboot(k);
    }
    kit_stop(k);
}

TT_SUITE(run_profile_activation_tests, 1000)
{
    RUN(test_profile_activation_boot_is_neutral_and_silent);
    RUN(test_profile_activation_boot_is_the_profile_stage);
    RUN(test_profile_activation_handshake_rows);
    RUN(test_profile_activation_runs_before_the_first_request);
    RUN(test_profile_activation_commit_and_store_changes);
    RUN(test_profile_activation_eviction_changes_store_only);
    RUN(test_profile_activation_last_used_and_clock);
    RUN(test_profile_activation_hello_or_restart_between_begin_and_commit);
    RUN(test_profile_activation_two_hosts_alternate_across_restarts);
}
