/*
 * The profile store and channel 7's requests (docs/contracts/profiles/README.md "Acceptance tests", store host tests):
 * names and the manifest, COMMIT with staged / kept / missing / mismatching files, another rev, bad manifests, files
 * the manifest does not list, BEGIN's eviction, LIST order and cut, FORGET, the error table of channel.md.
 */
#include <stdio.h>
#include <string.h>
#include "profile_fixtures.h"
#include "profile_testkit.h"
#include "tiny_test.h"

static void id_n(uint8_t id[16], int n)
{
    memset(id, 0, 16);
    id[0] = 0x51;
    id[15] = (uint8_t)n;
}

static const uint8_t REV_A[8] = { 1, 1, 1, 1, 1, 1, 1, 1 };
static const uint8_t REV_B[8] = { 2, 2, 2, 2, 2, 2, 2, 2 };

/* ------------------------------------------------------------------------------------------------ names */

static void test_profile_names(void)
{
    CHECK(profile_section_name_ok("theme", 5));
    CHECK(profile_section_name_ok("a23456789012345678901234", 24));
    static const char *const bad[] = { "", "Theme", "1x", "_x", "a-b", "a234567890123456789012345", "a.b" };
    for (size_t i = 0; i < sizeof bad / sizeof bad[0]; i++) CHECK(!profile_section_name_ok(bad[i], strlen(bad[i])));
    CHECK(profile_manifest_path_ok("theme.cbor", 10));
    CHECK(profile_manifest_path_ok("plugins.cbor", 12));
    static const char *const badp[] = { "manifest.cbor", "theme", "theme.json", "/theme.cbor", "a/b.cbor", ".cbor",
                                        "Theme.cbor", "theme.cbor.cbor", "last_used", "theme.CBOR" };
    for (size_t i = 0; i < sizeof badp / sizeof badp[0]; i++) CHECK(!profile_manifest_path_ok(badp[i], strlen(badp[i])));
    CHECK(profile_name_ok("Work Mac", 8));
    CHECK(profile_name_ok("Caf\xc3\xa9 \xe2\x82\xac \xf0\x9f\x98\x80", 14));
    char n48[49];
    memset(n48, 'x', 48);
    n48[48] = 0;
    CHECK(profile_name_ok(n48, 48));
    CHECK(!profile_name_ok(n48, 0));
    CHECK(!profile_name_ok("x123456789012345678901234567890123456789012345678", 49));
    CHECK(!profile_name_ok("\xc3", 1));                 /* truncated */
    CHECK(!profile_name_ok("ab\xc3", 3));
    CHECK(!profile_name_ok("\xc0\x80", 2));             /* overlong */
    CHECK(!profile_name_ok("\xed\xa0\x80", 3));         /* surrogate */
    CHECK(!profile_name_ok("\xf4\x90\x80\x80", 4));     /* > U+10FFFF */
    CHECK(!profile_name_ok("\x80", 1));
    CHECK(!profile_name_ok("a\0b", 3));                 /* NUL cannot live in a C string */
    char hx[33];
    profile_hex(fx_work, hx);
    CHECK_STR(hx, "000102030405060708090a0b0c0d0e0f");
}

/* ------------------------------------------------------------------------------------------------ manifest */

static void work_manifest(profile_manifest_t *m)
{
    memset(m, 0, sizeof *m);
    memcpy(m->host_id, fx_work, 16);
    memcpy(m->rev, fx_rev_old, 8);
    strcpy(m->name, "Work Mac");
    m->nfiles = 2;
    strcpy(m->files[0].path, "deck.cbor");
    memset(m->files[0].sha256, 0xdd, 32);
    strcpy(m->files[1].path, "theme.cbor");
    memcpy(m->files[1].sha256, fx_sha_graphite, 32);
}

/* A stored manifest with one thing wrong (variant), or right (0). */
static int bad_manifest(int variant, uint8_t *buf, size_t cap)
{
    m80_cbor_writer_t w;
    uint8_t id[17] = { 0 }, rev[9] = { 0 }, h[33] = { 0 };
    memcpy(id, fx_work, 16);
    m80_cbor_writer_init(&w, buf, cap);
    m80_cbor_map_begin(&w);
    if (variant != 1) m80_cbor_kv_uint(&w, "v", variant == 2 ? 2 : 1);
    if (variant != 3) m80_cbor_kv_bytes(&w, "host_id", id, variant == 4 ? 15 : 16);
    m80_cbor_kv_bytes(&w, "rev", rev, variant == 5 ? 9 : 8);
    if (variant == 6) m80_cbor_kv_text(&w, "name", "");
    else if (variant == 7) m80_cbor_kv_uint(&w, "name", 1);
    else m80_cbor_kv_text(&w, "name", "Work Mac");
    m80_cbor_put_text(&w, "files");
    if (variant == 8) {
        m80_cbor_put_uint(&w, 0);
    } else {
        m80_cbor_map_begin(&w);
        int n = variant == 9 ? 17 : 1;
        for (int i = 0; i < n; i++) {
            char p[32];
            snprintf(p, sizeof p, variant == 10 ? "Theme%d.cbor" : variant == 11 ? "manifest.cbor" : "s%d.cbor", i);
            m80_cbor_kv_bytes(&w, p, h, variant == 12 ? 33 : 32);
        }
        m80_cbor_map_end(&w);
    }
    m80_cbor_map_end(&w);
    return m80_cbor_writer_finish(&w);
}

static void test_profile_manifest_round_trip(void)
{
    profile_manifest_t m, m2;
    work_manifest(&m);
    uint8_t buf[PROFILE_MANIFEST_MAX], buf2[PROFILE_MANIFEST_MAX];
    int n = profile_manifest_encode(&m, buf, sizeof buf);
    CHECK(n > 0);
    CHECK_EQ_INT(buf[0], 0xa5);                              /* a map of 5 ... */
    CHECK(buf[1] == 0x61 && buf[2] == 'v' && buf[3] == 0x01); /* ... canonical: "v" (the shortest key) first */
    memset(&m2, 0x5a, sizeof m2);
    CHECK(profile_manifest_decode(buf, (size_t)n, &m2));
    CHECK_MEM(m2.host_id, 16, m.host_id, 16);
    CHECK_MEM(m2.rev, 8, m.rev, 8);
    CHECK_STR(m2.name, "Work Mac");
    CHECK_EQ_INT(m2.nfiles, 2);
    CHECK_STR(m2.files[0].path, "deck.cbor");
    CHECK_STR(m2.files[1].path, "theme.cbor");
    CHECK_MEM(m2.files[1].sha256, 32, fx_sha_graphite, 32);
    CHECK(profile_manifest_find(&m2, "theme.cbor") == &m2.files[1]);
    CHECK(profile_manifest_find(&m2, "x.cbor") == NULL);
    CHECK_EQ_INT(profile_manifest_encode(&m2, buf2, sizeof buf2), n);
    CHECK_MEM(buf2, (size_t)n, buf, (size_t)n);
    /* 16 files of the longest names fit the buffer */
    m.nfiles = 16;
    for (int i = 0; i < 16; i++) snprintf(m.files[i].path, sizeof m.files[i].path, "a2345678901234567890123%c.cbor", 'a' + i);
    memset(m.name, 'n', 48);
    m.name[48] = 0;
    n = profile_manifest_encode(&m, buf, sizeof buf);
    CHECK(n > 0);
    CHECK(profile_manifest_decode(buf, (size_t)n, &m2));
    CHECK_EQ_INT(m2.nfiles, 16);
    CHECK(!profile_manifest_decode(buf, (size_t)n - 1, &m2)); /* truncated */
    CHECK(!profile_manifest_decode(buf, 0, &m2));
    /* every variant with one thing wrong is refused; the right one is taken */
    n = bad_manifest(0, buf, sizeof buf);
    CHECK(n > 0 && profile_manifest_decode(buf, (size_t)n, &m2));
    for (int v = 1; v <= 12; v++) {
        n = bad_manifest(v, buf, sizeof buf);
        CHECK(n > 0);
        if (profile_manifest_decode(buf, (size_t)n, &m2)) {
            fprintf(stderr, "  manifest variant %d accepted\n", v);
            CHECK(0);
        }
    }
    /* a duplicate path */
    m80_cbor_writer_t w;
    m80_cbor_writer_init(&w, buf, sizeof buf);
    m80_cbor_map_begin(&w);
    m80_cbor_kv_bytes(&w, "a.cbor", fx_sha_paper, 32);
    m80_cbor_kv_bytes(&w, "a.cbor", fx_sha_paper, 32);
    m80_cbor_map_end(&w);
    n = m80_cbor_writer_finish(&w);
    m80_cbor_item_t it;
    CHECK(n > 0 && m80_cbor_parse(buf, (size_t)n, &it));
    CHECK(!profile_files_parse(it, &m2));
}

/* ------------------------------------------------------------------------------------------------ COMMIT */

static const char KEEP[] = "keep me", DROP[] = "drop me", JUNK[] = "junk";

static kit_t *work_session(void)
{
    kit_t *k = kit_start(NULL);
    const kit_file_t old[] = { { "theme.cbor", fx_section_graphite, FX_SECTION_GRAPHITE_LEN },
                               { "keep.cbor", KEEP, sizeof KEEP - 1 },
                               { "drop.cbor", DROP, sizeof DROP - 1 } };
    kit_seed(k, fx_work, fx_rev_old, "Work Mac", old, 3, 100);
    k->clock_valid = true;
    k->now = FX_WORK_LAST_USED;
    kit_hello(k, fx_work);
    return k;
}

static bool profile_is(kit_t *k, const uint8_t id[16], const uint8_t rev[8], const kit_file_t *files, int n)
{
    profile_manifest_t m;
    if (profile_store_load(&k->core.store, id, &m, NULL, NULL) != FILES_OK) return false;
    if (memcmp(m.rev, rev, 8) != 0 || m.nfiles != n) return false;
    for (int i = 0; i < n; i++) {
        const profile_file_t *f = profile_manifest_find(&m, files[i].path);
        uint8_t h[32];
        kit_sha(files[i].data, files[i].len, h);
        if (!f || memcmp(f->sha256, h, 32) != 0) return false;
        if (!kit_file_is(k, kit_path(id, "", files[i].path), files[i].data, files[i].len)) return false;
    }
    return true;
}

static void test_profile_commit_errors_change_nothing(void)
{
    kit_t *k = work_session();
    const kit_file_t old[] = { { "theme.cbor", fx_section_graphite, FX_SECTION_GRAPHITE_LEN },
                               { "keep.cbor", KEEP, sizeof KEEP - 1 },
                               { "drop.cbor", DROP, sizeof DROP - 1 } };
    const kit_file_t paper[] = { { "theme.cbor", fx_section_paper, FX_SECTION_PAPER_LEN } };
    uint8_t p[1400];
    size_t n;

    /* no BEGIN with this rev in this session */
    n = kit_commit_payload(p, sizeof p, fx_rev_new, paper, 1);
    CHECK_EQ_INT(kit_req(k, PROFILE_COMMIT, p, n), M80_ERR_BAD_PAYLOAD);
    CHECK_STR(k->msg, "rev");
    n = kit_begin_payload(p, sizeof p, fx_rev_new, "Work Mac");
    CHECK_EQ_INT(kit_req(k, PROFILE_BEGIN, p, n), 0);
    CHECK(k->out_n == 1 && k->out[0] == 0xa0); /* {} */
    CHECK(kit_exists(k, kit_path(fx_work, "", ".incoming")));
    n = kit_commit_payload(p, sizeof p, fx_rev_old, paper, 1); /* another rev than BEGIN's */
    CHECK_EQ_INT(kit_req(k, PROFILE_COMMIT, p, n), M80_ERR_BAD_PAYLOAD);
    CHECK_STR(k->msg, "rev");

    /* neither staged nor kept */
    n = kit_commit_payload(p, sizeof p, fx_rev_new, paper, 1);
    CHECK_EQ_INT(kit_req(k, PROFILE_COMMIT, p, n), M80_ERR_NOT_FOUND);
    CHECK_STR(k->msg, "missing theme.cbor");
    /* staged, but not what the manifest says */
    kit_stage(k, fx_work, "theme.cbor", fx_section_graphite, FX_SECTION_GRAPHITE_LEN);
    CHECK_EQ_INT(kit_req(k, PROFILE_COMMIT, p, n), M80_ERR_INTERNAL);
    CHECK_STR(k->msg, "hash mismatch theme.cbor");
    /* "kept" with another hash than the current profile's */
    const kit_file_t keep2[] = { { "keep.cbor", "other", 5 } };
    n = kit_commit_payload(p, sizeof p, fx_rev_new, keep2, 1);
    CHECK_EQ_INT(kit_req(k, PROFILE_COMMIT, p, n), M80_ERR_NOT_FOUND);
    CHECK_STR(k->msg, "missing keep.cbor");
    /* the first offending entry in path order */
    const kit_file_t two[] = { { "aaa.cbor", "a", 1 }, { "theme.cbor", fx_section_paper, FX_SECTION_PAPER_LEN } };
    n = kit_commit_payload(p, sizeof p, fx_rev_new, two, 2);
    CHECK_EQ_INT(kit_req(k, PROFILE_COMMIT, p, n), M80_ERR_NOT_FOUND);
    CHECK_STR(k->msg, "missing aaa.cbor");

    /* bad manifests: ERR 2 "manifest" */
    static const char *const badpaths[] = { "Theme.cbor", "a/b.cbor", "manifest.cbor", "theme", "x.json" };
    for (size_t i = 0; i < sizeof badpaths / sizeof badpaths[0]; i++) {
        const kit_file_t f[] = { { badpaths[i], "x", 1 } };
        n = kit_commit_payload(p, sizeof p, fx_rev_new, f, 1);
        CHECK_EQ_INT(kit_req(k, PROFILE_COMMIT, p, n), M80_ERR_BAD_PAYLOAD);
        CHECK_STR(k->msg, "manifest");
    }
    kit_file_t many[17];
    char names[17][16];
    for (int i = 0; i < 17; i++) {
        snprintf(names[i], sizeof names[i], "s%d.cbor", i);
        many[i] = (kit_file_t){ names[i], "x", 1 };
    }
    n = kit_commit_payload(p, sizeof p, fx_rev_new, many, 17);
    CHECK_EQ_INT(kit_req(k, PROFILE_COMMIT, p, n), M80_ERR_BAD_PAYLOAD);
    CHECK_STR(k->msg, "manifest");
    m80_cbor_writer_t w;
    m80_cbor_writer_init(&w, p, sizeof p); /* a 31-byte hash */
    m80_cbor_map_begin(&w);
    m80_cbor_kv_bytes(&w, "rev", fx_rev_new, 8);
    m80_cbor_put_text(&w, "manifest");
    m80_cbor_map_begin(&w);
    m80_cbor_kv_bytes(&w, "theme.cbor", fx_sha_paper, 31);
    m80_cbor_map_end(&w);
    m80_cbor_map_end(&w);
    n = (size_t)m80_cbor_writer_finish(&w);
    CHECK_EQ_INT(kit_req(k, PROFILE_COMMIT, p, n), M80_ERR_BAD_PAYLOAD);
    CHECK_STR(k->msg, "manifest");
    m80_cbor_writer_init(&w, p, sizeof p); /* no manifest at all */
    m80_cbor_map_begin(&w);
    m80_cbor_kv_bytes(&w, "rev", fx_rev_new, 8);
    m80_cbor_map_end(&w);
    n = (size_t)m80_cbor_writer_finish(&w);
    CHECK_EQ_INT(kit_req(k, PROFILE_COMMIT, p, n), M80_ERR_BAD_PAYLOAD);
    CHECK_STR(k->msg, "manifest");
    m80_cbor_writer_init(&w, p, sizeof p); /* a 7-byte rev */
    m80_cbor_map_begin(&w);
    m80_cbor_kv_bytes(&w, "rev", fx_rev_new, 7);
    m80_cbor_put_text(&w, "manifest");
    m80_cbor_map_begin(&w);
    m80_cbor_map_end(&w);
    m80_cbor_map_end(&w);
    n = (size_t)m80_cbor_writer_finish(&w);
    CHECK_EQ_INT(kit_req(k, PROFILE_COMMIT, p, n), M80_ERR_BAD_PAYLOAD);
    CHECK_STR(k->msg, "rev");
    CHECK_EQ_INT(kit_req(k, PROFILE_COMMIT, NULL, 0), M80_ERR_BAD_PAYLOAD); /* no payload */
    CHECK_STR(k->msg, "rev");

    /* nothing changed: the cached profile, the staging and the BEGIN are still there */
    CHECK(profile_is(k, fx_work, fx_rev_old, old, 3));
    CHECK(kit_file_is(k, kit_path(fx_work, "", ".incoming/theme.cbor"), fx_section_graphite, FX_SECTION_GRAPHITE_LEN));
    CHECK(!kit_exists(k, kit_path(fx_work, ".new", NULL)) && !kit_exists(k, kit_path(fx_work, ".old", NULL)));
    CHECK_EQ_INT(k->core.store_changed, 0);
    CHECK_EQ_INT(k->core.pending, PROFILE_PEND_NONE);
    kit_stage(k, fx_work, "theme.cbor", fx_section_paper, FX_SECTION_PAPER_LEN); /* upload what was missing */
    n = kit_commit_payload(p, sizeof p, fx_rev_new, paper, 1);
    CHECK_EQ_INT(kit_req(k, PROFILE_COMMIT, p, n), 0);                   /* and COMMIT the same rev again */
    CHECK(profile_is(k, fx_work, fx_rev_new, paper, 1));
    kit_stop(k);
}

static void test_profile_commit_staged_kept_and_removed(void)
{
    kit_t *k = work_session();
    uint8_t p[1400];
    size_t n = kit_begin_payload(p, sizeof p, fx_rev_new, "Work Mac 2");
    CHECK_EQ_INT(kit_req(k, PROFILE_BEGIN, p, n), 0);
    kit_stage(k, fx_work, "theme.cbor", fx_section_paper, FX_SECTION_PAPER_LEN);
    kit_stage(k, fx_work, "junk.cbor", JUNK, sizeof JUNK - 1);   /* staged, not in the manifest: discarded */
    kit_stage(k, fx_work, "sub/deeper/x.bin", JUNK, sizeof JUNK - 1); /* whatever else a host put there */
    const kit_file_t want[] = { { "keep.cbor", KEEP, sizeof KEEP - 1 },
                                { "theme.cbor", fx_section_paper, FX_SECTION_PAPER_LEN } };
    n = kit_commit_payload(p, sizeof p, fx_rev_new, want, 2);
    CHECK_EQ_INT(kit_req(k, PROFILE_COMMIT, p, n), 0);
    CHECK(k->out_n == 1 && k->out[0] == 0xa0);
    CHECK(profile_is(k, fx_work, fx_rev_new, want, 2));
    profile_manifest_t m;
    uint64_t bytes = 0, used = 0;
    CHECK_EQ_INT(profile_store_load(&k->core.store, fx_work, &m, &bytes, &used), 0);
    CHECK_STR(m.name, "Work Mac 2");                                  /* the name BEGIN carried */
    CHECK_EQ_INT(bytes, FX_SECTION_PAPER_LEN + sizeof KEEP - 1);
    CHECK_EQ_INT(used, FX_WORK_LAST_USED);
    /* files of the old profile the manifest does not list are gone, so is the staging and every temporary */
    CHECK(!kit_exists(k, kit_path(fx_work, "", "drop.cbor")));
    CHECK(!kit_exists(k, kit_path(fx_work, "", "junk.cbor")));
    CHECK(!kit_exists(k, kit_path(fx_work, "", ".incoming")));
    CHECK(!kit_exists(k, kit_path(fx_work, ".new", NULL)) && !kit_exists(k, kit_path(fx_work, ".old", NULL)));
    CHECK_EQ_INT(fakefs_children(&k->fake, kit_path(fx_work, "", NULL)), 4); /* manifest, 2 sections, last_used */
    CHECK_EQ_INT(fakefs_children(&k->fake, "/hosts"), 1);
    /* the BEGIN is used up */
    CHECK_EQ_INT(kit_req(k, PROFILE_COMMIT, p, n), M80_ERR_BAD_PAYLOAD);
    CHECK_STR(k->msg, "rev");
    /* everything kept, nothing staged */
    n = kit_begin_payload(p, sizeof p, REV_A, "Work Mac 3");
    CHECK_EQ_INT(kit_req(k, PROFILE_BEGIN, p, n), 0);
    n = kit_commit_payload(p, sizeof p, REV_A, want, 2);
    CHECK_EQ_INT(kit_req(k, PROFILE_COMMIT, p, n), 0);
    CHECK(profile_is(k, fx_work, REV_A, want, 2));
    /* an empty profile */
    n = kit_begin_payload(p, sizeof p, REV_B, "Empty");
    CHECK_EQ_INT(kit_req(k, PROFILE_BEGIN, p, n), 0);
    n = kit_commit_payload(p, sizeof p, REV_B, NULL, 0);
    CHECK_EQ_INT(kit_req(k, PROFILE_COMMIT, p, n), 0);
    CHECK(profile_is(k, fx_work, REV_B, NULL, 0));
    CHECK(!kit_exists(k, kit_path(fx_work, "", "theme.cbor")));
    kit_stop(k);
}

static void test_profile_first_sync_and_no_space(void)
{
    kit_t *k = kit_start(NULL);
    kit_hello(k, fx_work); /* nothing cached: neutral */
    uint8_t p[1400];
    CHECK_EQ_INT(kit_req(k, PROFILE_STATE, NULL, 0), 0);
    size_t n;
    const kit_file_t paper[] = { { "theme.cbor", fx_section_paper, FX_SECTION_PAPER_LEN } };
    /* a card with room for the staged file but not for the new profile beside it */
    n = kit_begin_payload(p, sizeof p, fx_rev_new, "Work Mac");
    CHECK_EQ_INT(kit_req(k, PROFILE_BEGIN, p, n), 0);
    kit_stage(k, fx_work, "theme.cbor", fx_section_paper, FX_SECTION_PAPER_LEN);
    k->fake.capacity = fakefs_used(&k->fake) + 2 * KIT_CLUSTER;
    n = kit_commit_payload(p, sizeof p, fx_rev_new, paper, 1);
    CHECK_EQ_INT(kit_req(k, PROFILE_COMMIT, p, n), M80_ERR_NO_SPACE);
    CHECK_STR(k->msg, "no space");
    CHECK(!kit_exists(k, kit_path(fx_work, ".new", NULL)));
    k->fake.capacity = KIT_CARD_BYTES;
    CHECK_EQ_INT(kit_req(k, PROFILE_COMMIT, p, n), 0);
    CHECK(profile_is(k, fx_work, fx_rev_new, paper, 1));
    kit_stop(k);
}

static void test_profile_request_errors(void)
{
    kit_t *k = kit_start(NULL);
    uint8_t p[256];
    size_t n;
    /* unknown methods, whatever the card */
    static const uint16_t unknown[] = { 0, PROFILE_ACTIVE, 7, 8, 0x7fff, 0xffff };
    for (size_t i = 0; i < sizeof unknown / sizeof unknown[0]; i++) CHECK_EQ_INT(kit_req(k, unknown[i], NULL, 0), 1);
    /* BEGIN / COMMIT without a host id: payload errors first, then ERR 5 */
    kit_hello(k, NULL);
    n = kit_begin_payload(p, sizeof p, fx_rev_new, "Work Mac");
    CHECK_EQ_INT(kit_req(k, PROFILE_BEGIN, p, n), M80_ERR_DENIED);
    CHECK_STR(k->msg, "no host id");
    n = kit_commit_payload(p, sizeof p, fx_rev_new, NULL, 0);
    CHECK_EQ_INT(kit_req(k, PROFILE_COMMIT, p, n), M80_ERR_DENIED);
    CHECK_STR(k->msg, "no host id");
    n = kit_begin_payload(p, sizeof p, fx_rev_new, "");
    CHECK_EQ_INT(kit_req(k, PROFILE_BEGIN, p, n), M80_ERR_BAD_PAYLOAD);
    CHECK_STR(k->msg, "name");
    kit_hello(k, fx_work);
    /* BEGIN's keys */
    n = kit_begin_payload(p, sizeof p, fx_rev_new, "x123456789012345678901234567890123456789012345678");
    CHECK_EQ_INT(kit_req(k, PROFILE_BEGIN, p, n), M80_ERR_BAD_PAYLOAD);
    CHECK_STR(k->msg, "name");
    m80_cbor_writer_t w;
    m80_cbor_writer_init(&w, p, sizeof p);
    m80_cbor_map_begin(&w);
    m80_cbor_kv_bytes(&w, "rev", fx_rev_new, 8);
    m80_cbor_kv_bytes(&w, "name", (const uint8_t *)"Work", 4); /* bytes, not text */
    m80_cbor_map_end(&w);
    n = (size_t)m80_cbor_writer_finish(&w);
    CHECK_EQ_INT(kit_req(k, PROFILE_BEGIN, p, n), M80_ERR_BAD_PAYLOAD);
    CHECK_STR(k->msg, "name");
    const uint8_t rev9[9] = { 0 };
    m80_cbor_writer_init(&w, p, sizeof p);
    m80_cbor_map_begin(&w);
    m80_cbor_kv_bytes(&w, "rev", rev9, 9);
    m80_cbor_kv_text(&w, "name", "");
    m80_cbor_map_end(&w);
    n = (size_t)m80_cbor_writer_finish(&w);
    CHECK_EQ_INT(kit_req(k, PROFILE_BEGIN, p, n), M80_ERR_BAD_PAYLOAD);
    CHECK_STR(k->msg, "rev");                 /* rev is checked first */
    m80_cbor_writer_init(&w, p, sizeof p);
    m80_cbor_put_text(&w, "not a map");
    n = (size_t)m80_cbor_writer_finish(&w);
    CHECK_EQ_INT(kit_req(k, PROFILE_BEGIN, p, n), M80_ERR_BAD_PAYLOAD);
    CHECK_STR(k->msg, "rev");
    /* unknown keys are ignored */
    m80_cbor_writer_init(&w, p, sizeof p);
    m80_cbor_map_begin(&w);
    m80_cbor_kv_bytes(&w, "rev", fx_rev_new, 8);
    m80_cbor_kv_text(&w, "name", "Work Mac");
    m80_cbor_kv_uint(&w, "zzz", 1);
    m80_cbor_map_end(&w);
    n = (size_t)m80_cbor_writer_finish(&w);
    CHECK_EQ_INT(kit_req(k, PROFILE_BEGIN, p, n), 0);
    /* FORGET */
    n = kit_forget_payload(p, sizeof p, fx_studio);
    CHECK_EQ_INT(kit_req(k, PROFILE_FORGET, p, n), M80_ERR_NOT_FOUND);
    CHECK_STR(k->msg, "not cached");
    CHECK_EQ_INT(kit_req(k, PROFILE_FORGET, NULL, 0), M80_ERR_BAD_PAYLOAD);
    CHECK_STR(k->msg, "host_id");
    m80_cbor_writer_init(&w, p, sizeof p);
    m80_cbor_map_begin(&w);
    m80_cbor_kv_bytes(&w, "host_id", fx_studio, 15);
    m80_cbor_map_end(&w);
    n = (size_t)m80_cbor_writer_finish(&w);
    CHECK_EQ_INT(kit_req(k, PROFILE_FORGET, p, n), M80_ERR_BAD_PAYLOAD);
    CHECK_STR(k->msg, "host_id");
    /* a directory without a complete profile is not cached either (and FORGET leaves it to boot) */
    CHECK(kit_exists(k, kit_path(fx_work, "", ".incoming")));
    n = kit_forget_payload(p, sizeof p, fx_work);
    CHECK_EQ_INT(kit_req(k, PROFILE_FORGET, p, n), M80_ERR_NOT_FOUND);
    CHECK_STR(k->msg, "not cached");
    /* no card: ERR 4 for every request, even a malformed one; still ERR 1 for an unknown method */
    k->tfs.no_media = true;
    static const uint16_t methods[] = { PROFILE_STATE, PROFILE_BEGIN, PROFILE_COMMIT, PROFILE_FORGET, PROFILE_LIST };
    for (size_t i = 0; i < 5; i++) {
        CHECK_EQ_INT(kit_req(k, methods[i], NULL, 0), M80_ERR_NOT_FOUND);
        CHECK_STR(k->msg, "no sd card");
    }
    n = kit_begin_payload(p, sizeof p, fx_rev_new, "");
    CHECK_EQ_INT(kit_req(k, PROFILE_BEGIN, p, n), M80_ERR_NOT_FOUND);
    CHECK_EQ_INT(kit_req(k, 0x7fff, NULL, 0), M80_ERR_UNKNOWN_METHOD);
    kit_stop(k);
}

/* ------------------------------------------------------------------------------------------------ eviction */

static void seed_n(kit_t *k, int n, uint64_t last_used)
{
    uint8_t id[16];
    id_n(id, n);
    char name[24];
    snprintf(name, sizeof name, "Computer %d", n);
    const kit_file_t f[] = { { "theme.cbor", fx_section_paper, FX_SECTION_PAPER_LEN } };
    kit_seed(k, id, REV_A, name, f, 1, last_used);
}

static int cached(kit_t *k)
{
    return profile_store_scan(&k->core.store, k->core.scan, PROFILE_SCAN_MAX);
}

static void test_profile_begin_evicts_lru_never_active_or_session(void)
{
    uint8_t id[16], session[16];
    uint8_t p[256];
    size_t n;
    /* 16 profiles; #3 and #9 tie as the least recently used: the smaller host id goes */
    kit_t *k = kit_start(NULL);
    for (int i = 1; i <= 16; i++) seed_n(k, i, i == 3 || i == 9 ? 50 : 1000 + (uint64_t)i);
    CHECK_EQ_INT(cached(k), 16);
    id_n(session, 17);
    kit_hello(k, session);
    const uint32_t changes = k->core.store_changes;
    n = kit_begin_payload(p, sizeof p, REV_B, "Computer 17");
    CHECK_EQ_INT(kit_req(k, PROFILE_BEGIN, p, n), 0);
    CHECK_EQ_INT(cached(k), 15);
    id_n(id, 3);
    CHECK(!kit_exists(k, kit_path(id, "", NULL)));
    id_n(id, 9);
    CHECK(kit_exists(k, kit_path(id, "", NULL)));
    CHECK(k->core.store_changed);              /* on_store_changed in the next tick */
    profile_core_tick(&k->core);
    CHECK_EQ_INT(k->core.store_changes, changes + 1);
    /* 15 + this host's new one = 16: a second BEGIN does not evict (this host's profile is among them) */
    const kit_file_t f[] = { { "theme.cbor", fx_section_paper, FX_SECTION_PAPER_LEN } };
    CHECK_EQ_INT(kit_sync(k, REV_B, "Computer 17", f, 1), 0);
    CHECK_EQ_INT(cached(k), 16);
    CHECK_EQ_INT(kit_sync(k, REV_A, "Computer 17", f, 1), 0);
    CHECK_EQ_INT(cached(k), 16);
    kit_stop(k);

    /* the session's own profile is the least recently used: nothing is evicted */
    k = kit_start(NULL);
    for (int i = 1; i <= 16; i++) seed_n(k, i, 1000 + (uint64_t)i);
    id_n(session, 1);
    kit_hello(k, session); /* its activation (no valid clock) records 0: now it is the least recently used */
    n = kit_begin_payload(p, sizeof p, REV_B, "Computer 1");
    CHECK_EQ_INT(kit_req(k, PROFILE_BEGIN, p, n), 0);
    CHECK_EQ_INT(cached(k), 16);
    CHECK(!k->core.store_changed);
    kit_stop(k);

    /* the store's rule with an active profile that is not the session's: the next oldest goes */
    k = kit_start(NULL);
    for (int i = 1; i <= 16; i++) seed_n(k, i, i == 4 ? 10 : i == 6 ? 20 : 1000 + (uint64_t)i);
    id_n(session, 17);
    id_n(id, 4);
    CHECK_EQ_INT(profile_store_evict(&k->core.store, k->core.scan, PROFILE_SCAN_MAX, session, id), 1);
    CHECK(kit_exists(k, kit_path(id, "", NULL)));
    id_n(id, 6);
    CHECK(!kit_exists(k, kit_path(id, "", NULL)));
    /* a card holding more than 16 (copied there by a computer): down to 15, oldest first */
    seed_n(k, 18, 1);
    seed_n(k, 19, 2);
    seed_n(k, 20, 3);
    CHECK_EQ_INT(cached(k), 18);
    CHECK_EQ_INT(profile_store_evict(&k->core.store, k->core.scan, PROFILE_SCAN_MAX, session, NULL), 3);
    CHECK_EQ_INT(cached(k), 15);
    for (int i = 18; i <= 20; i++) {
        id_n(id, i);
        CHECK(!kit_exists(k, kit_path(id, "", NULL)));
    }
    id_n(id, 4);
    CHECK(kit_exists(k, kit_path(id, "", NULL)));
    kit_stop(k);
}

/* ------------------------------------------------------------------------------------------------ LIST */

typedef struct {
    uint8_t id[16];
    uint64_t last_used, bytes;
    char name[49];
} entry_t;

static int parse_list(const uint8_t *b, size_t n, entry_t *out, int max, bool *more)
{
    m80_cbor_item_t it, arr, v;
    if (!m80_cbor_parse(b, n, &it) || !m80_cbor_map_get(it, "profiles", &arr) || !m80_cbor_map_get(it, "more", &v) ||
        !m80_cbor_get_bool(v, more))
        return -1;
    int c = m80_cbor_count(arr);
    for (int i = 0; i < c && i < max; i++) {
        m80_cbor_item_t e;
        const uint8_t *bb;
        size_t bn;
        if (!m80_cbor_array_at(arr, (size_t)i, &e) || !m80_cbor_map_get(e, "host_id", &v) ||
            !m80_cbor_get_bytes(v, &bb, &bn) || bn != 16)
            return -1;
        memcpy(out[i].id, bb, 16);
        if (!m80_cbor_map_get(e, "last_used", &v) || !m80_cbor_get_uint(v, &out[i].last_used)) return -1;
        if (!m80_cbor_map_get(e, "bytes", &v) || !m80_cbor_get_uint(v, &out[i].bytes)) return -1;
        if (!m80_cbor_map_get(e, "name", &v) || !m80_cbor_get_text_buf(v, out[i].name, sizeof out[i].name)) return -1;
        if (!m80_cbor_map_get(e, "rev", &v) || !m80_cbor_get_bytes(v, &bb, &bn) || bn != 8) return -1;
    }
    return c;
}

static void test_profile_list_order_and_cut(void)
{
    kit_t *k = kit_start(NULL);
    for (int i = 1; i <= 16; i++) {
        uint8_t id[16];
        id_n(id, i);
        char name[49];
        memset(name, '.', 48);
        name[48] = 0;
        memcpy(name, "Computer ", 9);
        name[9] = (char)('0' + i / 10);
        name[10] = (char)('0' + i % 10);
        const kit_file_t f[] = { { "theme.cbor", fx_section_paper, FX_SECTION_PAPER_LEN },
                                 { "deck.cbor", "abc", (size_t)(i % 3) } };
        /* last_used: pairs tie (ties go by host id), #16 never activated (0) */
        kit_seed(k, id, REV_A, name, f, 2, i == 16 ? 0 : 1794400000ull + (uint64_t)(i / 2) * 60);
    }
    kit_hello(k, NULL);
    entry_t e[20];
    bool more = true;
    CHECK_EQ_INT(kit_req(k, PROFILE_LIST, NULL, 0), 0);
    CHECK_EQ_INT(parse_list(k->out, k->out_n, e, 20, &more), 16);
    CHECK(!more);
    for (int i = 0; i < 16; i++) {
        if (i > 0) {
            CHECK(e[i - 1].last_used >= e[i].last_used);
            if (e[i - 1].last_used == e[i].last_used) CHECK(memcmp(e[i - 1].id, e[i].id, 16) < 0);
        }
        CHECK_EQ_INT(e[i].bytes, FX_SECTION_PAPER_LEN + (e[i].id[15] % 3)); /* section files only */
    }
    CHECK_EQ_INT(e[15].id[15], 16);
    CHECK_EQ_INT(e[15].last_used, 0);
    CHECK_EQ_INT(e[0].id[15], 14); /* 1794400000 + 7 * 60, ties 14 / 15 by host id */
    CHECK_EQ_INT(e[1].id[15], 15);
    /* cut to a 1024-byte frame: the most recently used that fit, "more" */
    entry_t c[20];
    CHECK_EQ_INT(kit_req_max(k, PROFILE_LIST, NULL, 0, 1024 - 9), 0);
    CHECK(k->out_n <= 1024 - 9);
    int got = parse_list(k->out, k->out_n, c, 20, &more);
    CHECK(got > 0 && got < 16);
    CHECK(more);
    for (int i = 0; i < got; i++) CHECK_MEM(c[i].id, 16, e[i].id, 16);
    /* one more would not have fit */
    CHECK_EQ_INT(kit_req_max(k, PROFILE_LIST, NULL, 0, k->out_n + 100), 0);
    CHECK(parse_list(k->out, k->out_n, c, 20, &more) == got);
    /* an empty card: no profiles, nothing more */
    kit_stop(k);
    k = kit_start(NULL);
    CHECK_EQ_INT(kit_req(k, PROFILE_LIST, NULL, 0), 0);
    CHECK_EQ_INT(parse_list(k->out, k->out_n, c, 20, &more), 0);
    CHECK(!more);
    kit_stop(k);
}

/* ------------------------------------------------------------------------------------------------ each section */

static int g_each_n;
static profile_section_status_t g_each_status[8];
static size_t g_each_len[8];
static uint8_t g_each_first[8];
static uint8_t g_each_id[8];

static void each_cb(void *ctx, const uint8_t host_id[16], const profile_section_data_t *d)
{
    (void)ctx;
    if (g_each_n < 8) {
        g_each_status[g_each_n] = d->status;
        g_each_len[g_each_n] = d->len;
        g_each_first[g_each_n] = d->data && d->len ? d->data[0] : 0;
        g_each_id[g_each_n] = host_id[15];
    }
    g_each_n++;
}

static void test_profile_each_section(void)
{
    static profile_section_t sec = { .id = "tst_each", .name = "theme", .max_bytes = 200 };
    static profile_section_t *list = NULL;
    list = NULL;
    profile_section_insert(&list, &sec);
    kit_t *k = kit_start(&list);
    uint8_t big[201];
    memset(big, 7, sizeof big);
    uint8_t id[16];
    const kit_file_t f1[] = { { "theme.cbor", fx_section_paper, FX_SECTION_PAPER_LEN } };
    const kit_file_t f2[] = { { "deck.cbor", "d", 1 } };
    const kit_file_t f3[] = { { "theme.cbor", big, sizeof big } };
    id_n(id, 1);
    kit_seed(k, id, REV_A, "One", f1, 1, 0);
    id_n(id, 2);
    kit_seed(k, id, REV_A, "Two", f2, 1, 0);
    id_n(id, 3);
    kit_seed(k, id, REV_A, "Three", f3, 1, 0);
    id_n(id, 4);
    fakefs_mkdirs(&k->fake, kit_path(id, "", ".incoming")); /* not a profile: not visited */
    g_each_n = 0;
    CHECK_EQ_INT(profile_core_each_section(&k->core, "theme", each_cb, NULL), 3);
    CHECK_EQ_INT(g_each_n, 3);
    CHECK_EQ_INT(g_each_id[0], 1);
    CHECK_EQ_INT(g_each_status[0], PROFILE_SECTION_PRESENT);
    CHECK_EQ_INT(g_each_len[0], FX_SECTION_PAPER_LEN);
    CHECK_EQ_INT(g_each_first[0], fx_section_paper[0]);
    CHECK_EQ_INT(g_each_status[1], PROFILE_SECTION_ABSENT);
    CHECK_EQ_INT(g_each_status[2], PROFILE_SECTION_TOO_LARGE);
    CHECK_EQ_INT(g_each_len[2], 0);
    id_n(id, 1);
    strcpy(k->tfs.fail_read, kit_path(id, "", "theme.cbor"));
    g_each_n = 0;
    CHECK_EQ_INT(profile_core_each_section(&k->core, "theme", each_cb, NULL), 3);
    CHECK_EQ_INT(g_each_status[0], PROFILE_SECTION_UNREADABLE);
    k->tfs.fail_read[0] = 0;
    CHECK_EQ_INT(profile_core_each_section(&k->core, "Bad name", each_cb, NULL), 0);
    CHECK_EQ_INT(profile_core_each_section(&k->core, "theme", NULL, NULL), 0);
    k->tfs.no_media = true;
    CHECK_EQ_INT(profile_core_each_section(&k->core, "theme", each_cb, NULL), 0);
    kit_stop(k);
}

TT_SUITE(run_profile_store_tests, 1000)
{
    RUN(test_profile_names);
    RUN(test_profile_manifest_round_trip);
    RUN(test_profile_commit_errors_change_nothing);
    RUN(test_profile_commit_staged_kept_and_removed);
    RUN(test_profile_first_sync_and_no_space);
    RUN(test_profile_request_errors);
    RUN(test_profile_begin_evicts_lru_never_active_or_session);
    RUN(test_profile_list_order_and_cut);
    RUN(test_profile_each_section);
}
