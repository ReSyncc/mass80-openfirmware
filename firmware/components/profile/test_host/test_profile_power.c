/*
 * Atomic replacement (docs/contracts/profiles/README.md "Device storage", acceptance "Atomic replacement"): the power
 * goes after every mutating step of a COMMIT -- and, for each of those, after every step of the boot recovery that
 * follows -- and after the next boot the card holds exactly the previous or the new profile, complete, with no
 * staging and no temporary directory; the outcome only ever moves from previous to new as the cut moves later, and
 * flips exactly where the store says (commit_point). The same for FORGET and BEGIN's eviction: a profile is complete
 * or gone, never in between.
 */
#include <stdio.h>
#include <string.h>
#include "profile_fixtures.h"
#include "profile_testkit.h"
#include "tiny_test.h"

static const char KEEP[] = "keep me", DROP[] = "drop me", JUNK[] = "junk";

static const kit_file_t OLD[] = { { "drop.cbor", DROP, sizeof DROP - 1 },
                                  { "keep.cbor", KEEP, sizeof KEEP - 1 },
                                  { "theme.cbor", fx_section_graphite, FX_SECTION_GRAPHITE_LEN } };
static const kit_file_t NEW[] = { { "keep.cbor", KEEP, sizeof KEEP - 1 },
                                  { "theme.cbor", fx_section_paper, FX_SECTION_PAPER_LEN } };
static const kit_file_t FIRST[] = { { "theme.cbor", fx_section_paper, FX_SECTION_PAPER_LEN } };

typedef enum { REPLACE, FIRST_SYNC } scenario_t;

static uint8_t g_commit[512];
static size_t g_commit_n;

/* A session of Work Mac that has BEGUN a sync and staged its files (plus junk); Studio Mac cached beside it. */
static kit_t *setup(scenario_t sc)
{
    kit_t *k = kit_start(NULL);
    if (sc == REPLACE) kit_seed(k, fx_work, fx_rev_old, "Work Mac", OLD, 3, 100);
    kit_seed(k, fx_studio, fx_rev_studio, "Studio Mac", FIRST, 1, FX_STUDIO_LAST_USED);
    k->clock_valid = true;
    k->now = FX_WORK_LAST_USED;
    kit_reboot(k);
    kit_hello(k, fx_work);
    uint8_t p[256];
    size_t n = kit_begin_payload(p, sizeof p, fx_rev_new, "Work Mac");
    if (kit_req(k, PROFILE_BEGIN, p, n) != 0) return NULL;
    kit_stage(k, fx_work, "theme.cbor", fx_section_paper, FX_SECTION_PAPER_LEN);
    kit_stage(k, fx_work, "junk.cbor", JUNK, sizeof JUNK - 1);
    kit_stage(k, fx_work, "sub/deeper/x.bin", JUNK, sizeof JUNK - 1);
    g_commit_n = sc == REPLACE ? kit_commit_payload(g_commit, sizeof g_commit, fx_rev_new, NEW, 2)
                               : kit_commit_payload(g_commit, sizeof g_commit, fx_rev_new, FIRST, 1);
    return k;
}

static bool exactly(kit_t *k, const uint8_t rev[8], const kit_file_t *files, int n)
{
    profile_manifest_t m;
    if (profile_store_load(&k->core.store, fx_work, &m, NULL, NULL) != FILES_OK) return false;
    if (memcmp(m.rev, rev, 8) != 0 || m.nfiles != n) return false;
    for (int i = 0; i < n; i++) {
        uint8_t h[32];
        kit_sha(files[i].data, files[i].len, h);
        const profile_file_t *f = profile_manifest_find(&m, files[i].path);
        if (!f || memcmp(f->sha256, h, 32) || !kit_file_is(k, kit_path(fx_work, "", files[i].path), files[i].data,
                                                            files[i].len))
            return false;
    }
    /* nothing else in the directory but the manifest and last_used */
    const int extra = kit_exists(k, kit_path(fx_work, "", PROFILE_LAST_USED_FILE)) ? 2 : 1;
    return fakefs_children(&k->fake, kit_path(fx_work, "", NULL)) == n + extra;
}

/* After the restart: 1 = the new profile, 0 = the previous one (or none for a first sync), -1 = anything else. */
static int outcome(kit_t *k, scenario_t sc)
{
    if (kit_exists(k, kit_path(fx_work, ".new", NULL)) || kit_exists(k, kit_path(fx_work, ".old", NULL))) return -1;
    if (kit_exists(k, kit_path(fx_work, "", PROFILE_STAGING_DIR))) return -1;
    const kit_file_t studio[] = { FIRST[0] };
    profile_manifest_t m;
    if (profile_store_load(&k->core.store, fx_studio, &m, NULL, NULL) != FILES_OK || m.nfiles != 1 ||
        !kit_file_is(k, kit_path(fx_studio, "", "theme.cbor"), studio[0].data, studio[0].len))
        return -1;
    if (sc == REPLACE ? exactly(k, fx_rev_new, NEW, 2) : exactly(k, fx_rev_new, FIRST, 1)) return 1;
    if (sc == REPLACE) return exactly(k, fx_rev_old, OLD, 3) ? 0 : -1;
    return kit_exists(k, kit_path(fx_work, "", NULL)) ? -1 : 0; /* no profile, and no directory left */
}

/* One run: the power goes after `cut` steps of the COMMIT (-1: never), then after `rcut` steps of the boot recovery
 * (-1: never), then a clean boot. Returns the outcome; *rsteps = the steps the first recovery took. */
static int run(scenario_t sc, int cut, int rcut, unsigned *rsteps, unsigned *csteps, unsigned *point)
{
    kit_t *k = setup(sc);
    if (!k) return -2;
    const unsigned m0 = k->tfs.mutations;
    if (cut >= 0) testfs_cut_after(&k->tfs, (unsigned)cut);
    int code = kit_req(k, PROFILE_COMMIT, g_commit, g_commit_n);
    if (cut < 0 && code != 0) return -3;
    if (csteps) *csteps = k->tfs.mutations - m0;
    if (point) *point = k->core.store.commit_point;
    if (cut < 0 && k->core.store.steps != k->tfs.mutations - m0) return -4; /* the store counts what the card sees */
    /* restart; maybe the power goes again during recovery */
    testfs_revive(&k->tfs);
    profile_section_t *const *sections = k->core.sections;
    profile_core_init(&k->core, &k->env, sections);
    profile_core_boot(&k->core);
    const unsigned r0 = k->tfs.mutations;
    if (rcut >= 0) testfs_cut_after(&k->tfs, (unsigned)rcut);
    profile_core_recover(&k->core);
    if (rsteps) *rsteps = k->tfs.mutations - r0;
    if (rcut >= 0) kit_reboot(k);
    const int o = outcome(k, sc);
    kit_stop(k);
    return o;
}

static void cut_every_step(scenario_t sc)
{
    unsigned total = 0, point = 0, rsteps = 0;
    CHECK_EQ_INT(run(sc, -1, -1, NULL, &total, &point), 1);
    CHECK(total > 5);
    CHECK(point > 0 && point < total);
    int prev = 0, flips = 0, runs = 0;
    for (unsigned cut = 0; cut <= total; cut++) {
        int o = run(sc, (int)cut, -1, &rsteps, NULL, NULL);
        runs++;
        if (o < 0) fprintf(stderr, "  scenario %d: cut after step %u -> %d\n", sc, cut, o);
        CHECK(o == 0 || o == 1);
        if (sc == REPLACE) CHECK_EQ_INT(o, cut >= point ? 1 : 0); /* flips exactly at the commit point */
        else CHECK(o == (cut >= point ? 1 : 0) || (cut + 1 == point && o == 1)); /* fakefs: data lands at write */
        if (o != prev) flips++;
        prev = o;
        CHECK_EQ_INT(o, cut == 0 ? 0 : o);
        /* and the power goes again at every step of the recovery that follows */
        for (unsigned rc = 0; rc < rsteps; rc++) {
            int o2 = run(sc, (int)cut, (int)rc, NULL, NULL, NULL);
            runs++;
            if (o2 != o) fprintf(stderr, "  scenario %d: cut %u, recovery cut %u -> %d (single cut: %d)\n", sc, cut, rc,
                                 o2, o);
            CHECK_EQ_INT(o2, o);
        }
    }
    CHECK_EQ_INT(prev, 1);  /* uncut, the new profile */
    CHECK_EQ_INT(flips, 1); /* previous ... previous, new ... new */
    printf("    %s: %u COMMIT steps (commit point %u), %d interrupted runs\n",
           sc == REPLACE ? "replace" : "first sync", total, point, runs);
}

static void test_profile_power_loss_at_every_step_of_a_replacement(void) { cut_every_step(REPLACE); }

static void test_profile_power_loss_at_every_step_of_a_first_sync(void) { cut_every_step(FIRST_SYNC); }

/* FORGET: complete or gone. */
static void test_profile_power_loss_during_forget(void)
{
    unsigned total = 0;
    for (unsigned cut = 0;; cut++) {
        kit_t *k = kit_start(NULL);
        kit_seed(k, fx_work, fx_rev_old, "Work Mac", OLD, 3, 100);
        kit_stage(k, fx_work, "junk.cbor", JUNK, sizeof JUNK - 1);
        kit_reboot(k);
        kit_hello(k, NULL);
        const unsigned m0 = k->tfs.mutations;
        if (total) testfs_cut_after(&k->tfs, cut);
        uint8_t p[64];
        size_t n = kit_forget_payload(p, sizeof p, fx_work);
        int code = kit_req(k, PROFILE_FORGET, p, n);
        if (!total) {
            CHECK_EQ_INT(code, 0);
            total = k->tfs.mutations - m0;
            CHECK(total >= 5);
            kit_stop(k);
            cut = (unsigned)-1;
            continue;
        }
        kit_reboot(k);
        const bool whole = exactly(k, fx_rev_old, OLD, 3);
        const bool gone = !kit_exists(k, kit_path(fx_work, "", NULL));
        CHECK(whole != gone);
        CHECK_EQ_INT(gone, cut >= 1); /* the manifest goes first */
        kit_stop(k);
        if (cut >= total) break;
    }
}

/* BEGIN's eviction: the victim complete or gone, every other profile untouched. */
static void test_profile_power_loss_during_eviction(void)
{
    unsigned total = 0;
    for (unsigned cut = 0;; cut++) {
        kit_t *k = kit_start(NULL);
        for (int i = 1; i <= 16; i++) {
            uint8_t id[16] = { 0x33 };
            id[15] = (uint8_t)i;
            kit_seed(k, id, fx_rev_old, "P", OLD, 3, i == 7 ? 1 : 1000 + (uint64_t)i);
        }
        kit_reboot(k);
        uint8_t me[16] = { 0x44 };
        kit_hello(k, me);
        const unsigned m0 = k->tfs.mutations;
        if (total) testfs_cut_after(&k->tfs, cut);
        uint8_t p[64];
        size_t n = kit_begin_payload(p, sizeof p, fx_rev_new, "Me");
        int code = kit_req(k, PROFILE_BEGIN, p, n);
        if (!total) {
            CHECK_EQ_INT(code, 0);
            total = k->tfs.mutations - m0;
            kit_stop(k);
            cut = (unsigned)-1;
            continue;
        }
        kit_reboot(k);
        int gone = 0;
        for (int i = 1; i <= 16; i++) {
            uint8_t id[16] = { 0x33 };
            id[15] = (uint8_t)i;
            profile_manifest_t m;
            const bool ok = profile_store_load(&k->core.store, id, &m, NULL, NULL) == FILES_OK && m.nfiles == 3;
            const bool absent = !kit_exists(k, kit_path(id, "", NULL));
            CHECK(ok != absent);
            if (absent) {
                CHECK_EQ_INT(i, 7); /* only ever the least recently used */
                gone++;
            }
        }
        CHECK_EQ_INT(gone, cut >= 1 ? 1 : 0);
        CHECK(!kit_exists(k, kit_path(me, "", NULL))); /* a staging-only directory does not survive a boot */
        kit_stop(k);
        if (cut >= total) break;
    }
}

/* Boot recovery on cards a computer or an older reset left behind: every combination of the three directories. */
static void test_profile_recovery_of_every_leftover_combination(void)
{
    for (int mask = 0; mask < 64; mask++) {
        /* bits: L present / L valid, N present / N valid, O present / O valid */
        const bool lp = mask & 1, lv = mask & 2, np = mask & 4, nv = mask & 8, op = mask & 16, ov = mask & 32;
        if ((lv && !lp) || (nv && !np) || (ov && !op)) continue;
        kit_t *k = kit_start(NULL);
        const kit_file_t v_l[] = { { "theme.cbor", "LLLL", 4 } };
        const kit_file_t v_n[] = { { "theme.cbor", "NNNN", 4 } };
        const kit_file_t v_o[] = { { "theme.cbor", "OOOO", 4 } };
        static const uint8_t RL[8] = { 'L' }, RN[8] = { 'N' }, RO[8] = { 'O' };
        if (lp) {
            kit_seed(k, fx_work, RL, "L", v_l, 1, 0);
            if (!lv) fakefs_put(&k->fake, kit_path(fx_work, "", PROFILE_MANIFEST_FILE), "bad", 3);
        }
        /* N and O: seeded as profiles, then moved to their names */
        if (np) {
            kit_seed(k, fx_studio, RN, "N", v_n, 1, 0);
            k->fake.ops.rename(&k->fake, kit_path(fx_studio, "", NULL), kit_path(fx_work, ".new", NULL));
            /* the manifest names Work Mac: write it again with the right host id */
            profile_manifest_t m;
            memset(&m, 0, sizeof m);
            memcpy(m.host_id, fx_work, 16);
            memcpy(m.rev, RN, 8);
            strcpy(m.name, "N");
            m.nfiles = 1;
            strcpy(m.files[0].path, "theme.cbor");
            kit_sha(nv ? "NNNN" : "XXXX", 4, m.files[0].sha256); /* invalid: a file that does not hash to its entry */
            uint8_t b[256];
            int n = profile_manifest_encode(&m, b, sizeof b);
            fakefs_put(&k->fake, kit_path(fx_work, ".new", PROFILE_MANIFEST_FILE), b, (size_t)n);
        }
        if (op) {
            kit_seed(k, fx_studio, RO, "O", v_o, 1, 0);
            k->fake.ops.rename(&k->fake, kit_path(fx_studio, "", NULL), kit_path(fx_work, ".old", NULL));
            profile_manifest_t m;
            memset(&m, 0, sizeof m);
            memcpy(m.host_id, fx_work, 16);
            memcpy(m.rev, RO, 8);
            strcpy(m.name, "O");
            m.nfiles = 1;
            strcpy(m.files[0].path, ov ? "theme.cbor" : "gone.cbor"); /* invalid: a listed file is missing */
            kit_sha("OOOO", 4, m.files[0].sha256);
            uint8_t b[256];
            int n = profile_manifest_encode(&m, b, sizeof b);
            fakefs_put(&k->fake, kit_path(fx_work, ".old", PROFILE_MANIFEST_FILE), b, (size_t)n);
        }
        kit_reboot(k);
        CHECK(!kit_exists(k, kit_path(fx_work, ".new", NULL)) && !kit_exists(k, kit_path(fx_work, ".old", NULL)));
        profile_manifest_t m;
        const int e = profile_store_load(&k->core.store, fx_work, &m, NULL, NULL);
        /* the profile in place wins; else a complete new one; else a complete previous one; else nothing */
        const uint8_t *want = lv ? RL : nv ? RN : ov ? RO : NULL;
        if (want) {
            CHECK_EQ_INT(e, FILES_OK);
            CHECK_MEM(m.rev, 8, want, 8);
        } else {
            CHECK_EQ_INT(e, FILES_E_NOENT);
            CHECK(!kit_exists(k, kit_path(fx_work, "", NULL)));
        }
        kit_stop(k);
    }
}

TT_SUITE(run_profile_power_tests, 1000)
{
    RUN(test_profile_power_loss_at_every_step_of_a_replacement);
    RUN(test_profile_power_loss_at_every_step_of_a_first_sync);
    RUN(test_profile_power_loss_during_forget);
    RUN(test_profile_power_loss_during_eviction);
    RUN(test_profile_recovery_of_every_leftover_combination);
}
