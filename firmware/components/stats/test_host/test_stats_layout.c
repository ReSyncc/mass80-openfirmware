/*
 * The stats layout (stats_core.c; docs/contracts/gaps1/README.md "Rows 10 and 11", "Device: reading the section"):
 * every case of fixtures/stats_section_cases.json gives its layout and source, the other section statuses give the
 * default, the store behind stats_layout.h, the SUBSCRIBE state and payload (the gaps1_system_* golden frames) and
 * GET dbg.stats_layout.
 */
#include <string.h>
#include "tiny_test.h"
#include "vectors.h"
#include "stats_core.h"
#include "stats_layout.h"
#include "stats_fixtures.h"

static void check_layout(const stats_layout_t *l, int n, const char *const *shown, uint32_t interval, bool section)
{
    CHECK_EQ_INT(l->n, n);
    for (int i = 0; i < n; i++) CHECK_STR(stats_id_name(l->shown[i]), shown[i]);
    CHECK_EQ_INT(l->interval_ms, interval);
    CHECK_EQ_INT(l->from_section, section);
}

static void test_every_fixture_case(void)
{
    for (int i = 0; i < STATS_FIX_NCASES; i++) {
        const stats_fix_case_t *c = &STATS_FIX_CASES[i];
        tt_current = c->name;
        stats_layout_t l;
        profile_section_data_t d = {.status = c->present ? PROFILE_SECTION_PRESENT : PROFILE_SECTION_ABSENT,
                                    .data = c->present ? c->cbor : NULL, .len = c->len};
        stats_layout_of(&d, &l);
        check_layout(&l, c->n, c->shown, c->interval_ms, c->section);
        if (c->present) { /* the reader itself, too */
            memset(&l, 0xAA, sizeof l);
            stats_layout_read(c->cbor, c->len, &l);
            check_layout(&l, c->n, c->shown, c->interval_ms, c->section);
        }
    }
    tt_current = "test_every_fixture_case";
    CHECK(STATS_FIX_NCASES >= 11);
}

static void test_other_statuses_and_files_are_the_default(void)
{
    static const char *const DEF[] = {"cpu", "gpu", "mem", "net"};
    stats_layout_t l;
    const profile_section_status_t st[] = {PROFILE_SECTION_NONE, PROFILE_SECTION_ABSENT, PROFILE_SECTION_TOO_LARGE,
                                           PROFILE_SECTION_UNREADABLE};
    for (size_t i = 0; i < sizeof st / sizeof st[0]; i++) {
        profile_section_data_t d = {.status = st[i], .data = NULL, .len = 0};
        stats_layout_of(&d, &l);
        check_layout(&l, 4, DEF, 1000, false);
    }
    stats_layout_of(NULL, &l);
    check_layout(&l, 4, DEF, 1000, false);
    /* the fixtures' neutral layout and the example, as files */
    stats_layout_read(STATS_FIX_DEFAULT, sizeof STATS_FIX_DEFAULT, &l);
    check_layout(&l, STATS_FIX_DEFAULT_N, STATS_FIX_DEFAULT_SHOWN, STATS_FIX_DEFAULT_INTERVAL, true);
    stats_layout_read(STATS_FIX_EXAMPLE, sizeof STATS_FIX_EXAMPLE, &l);
    check_layout(&l, STATS_FIX_EXAMPLE_N, STATS_FIX_EXAMPLE_SHOWN, STATS_FIX_EXAMPLE_INTERVAL, true);
    /* malformed or truncated CBOR, trailing bytes, an empty file, v absent: the whole file is ignored */
    stats_layout_read(STATS_FIX_EXAMPLE, sizeof STATS_FIX_EXAMPLE - 1, &l);
    check_layout(&l, 4, DEF, 1000, false);
    uint8_t trailing[sizeof STATS_FIX_EXAMPLE + 1];
    memcpy(trailing, STATS_FIX_EXAMPLE, sizeof STATS_FIX_EXAMPLE);
    trailing[sizeof STATS_FIX_EXAMPLE] = 0x00;
    stats_layout_read(trailing, sizeof trailing, &l);
    check_layout(&l, 4, DEF, 1000, false);
    stats_layout_read(trailing, 0, &l);
    check_layout(&l, 4, DEF, 1000, false);
    static const uint8_t NO_V[] = {0xa1, 0x65, 's', 'h', 'o', 'w', 'n', 0x81, 0x63, 'm', 'e', 'm'};
    stats_layout_read(NO_V, sizeof NO_V, &l);
    check_layout(&l, 4, DEF, 1000, false);
    /* shown with non-text entries and the interval at its bounds */
    static const uint8_t MIXED[] = {0xa3, 0x61, 'v', 0x01, 0x65, 's', 'h', 'o', 'w', 'n', 0x83, 0x05, 0x63, 'n', 'e',
                                    't', 0xf6, 0x6b, 'i', 'n', 't', 'e', 'r', 'v', 'a', 'l', '_', 'm', 's', 0x18, 0xfa};
    static const char *const NET[] = {"net"};
    stats_layout_read(MIXED, sizeof MIXED, &l);
    check_layout(&l, 1, NET, 250, true);
    static const uint8_t TOO_SLOW[] = {0xa3, 0x61, 'v', 0x01, 0x65, 's', 'h', 'o', 'w', 'n', 0x81, 0x63, 'n', 'e', 't',
                                       0x6b, 'i', 'n', 't', 'e', 'r', 'v', 'a', 'l', '_', 'm', 's', 0x1a, 0x00, 0x00,
                                       0xea, 0x61};
    stats_layout_read(TOO_SLOW, sizeof TOO_SLOW, &l); /* 60001 */
    check_layout(&l, 1, NET, 1000, true);
}

static void test_ids_and_stale_threshold(void)
{
    static const char *const ALL[] = {"cpu", "gpu", "mem", "net", "cpu_temp", "gpu_mem", "gpu_temp"};
    for (int i = 0; i < STATS_ID_COUNT; i++) {
        CHECK_STR(stats_id_name(i), ALL[i]);
        CHECK_EQ_INT(stats_id_parse(ALL[i], strlen(ALL[i])), i);
    }
    CHECK(stats_id_name(STATS_ID_COUNT) == NULL && stats_id_name(-1) == NULL);
    CHECK_EQ_INT(stats_id_parse("fan", 3), -1);
    CHECK_EQ_INT(stats_id_parse("cpu_", 4), -1);
    CHECK_EQ_INT(stats_id_parse("cp", 2), -1);
    CHECK_EQ_INT(stats_stale_ms(1000), 3000);
    CHECK_EQ_INT(stats_stale_ms(2000), 6000);
    CHECK_EQ_INT(stats_stale_ms(5000), 15000);
    CHECK_EQ_INT(stats_stale_ms(250), 3000); /* never less than 3 s */
}

static void test_store_and_interval_accessor(void)
{
    stats_layout_t l, def, got;
    stats_layout_default(&def);
    stats_store_set(&def); /* (whatever an earlier test left) */
    uint32_t g0 = stats_store_get(&got);
    CHECK(stats_layout_equal(&got, &def));
    CHECK_EQ_INT(stats_layout_interval_ms(), 1000);
    stats_layout_read(STATS_FIX_EXAMPLE, sizeof STATS_FIX_EXAMPLE, &l);
    CHECK(stats_store_set(&l));
    CHECK_EQ_INT(stats_store_get(&got), g0 + 1);
    CHECK(stats_layout_equal(&got, &l));
    CHECK_EQ_INT(stats_layout_interval_ms(), 2000);
    CHECK(!stats_store_set(&l)); /* identical content: no change, no new generation */
    CHECK_EQ_INT(stats_store_get(&got), g0 + 1);
    /* the same ids and cadence from the section vs the default are different layouts (source) */
    stats_layout_t sec;
    stats_layout_read(STATS_FIX_DEFAULT, sizeof STATS_FIX_DEFAULT, &sec);
    CHECK(!stats_layout_equal(&sec, &def));
    CHECK(stats_store_set(&def));
    CHECK_EQ_INT(stats_layout_interval_ms(), 1000);
}

static void test_subscribe_after_activations_while_linked(void)
{
    stats_sub_t s;
    memset(&s, 0, sizeof s);
    stats_sub_activated(&s);              /* the boot activation: no session */
    CHECK(!stats_sub_tick(&s, false));
    CHECK(!stats_sub_tick(&s, true));     /* not sent later */
    stats_sub_hello(&s);
    CHECK(!stats_sub_tick(&s, true));     /* a HELLO by itself sends nothing */
    stats_sub_activated(&s);              /* the handshake's activation */
    CHECK(stats_sub_tick(&s, true));
    CHECK(!stats_sub_tick(&s, true));     /* once */
    CHECK_EQ_INT(s.sent, 1);
    stats_sub_activated(&s);              /* two activations before one tick: one SUBSCRIBE */
    stats_sub_activated(&s);
    CHECK(stats_sub_tick(&s, true));
    CHECK(!stats_sub_tick(&s, true));
    CHECK_EQ_INT(s.sent, 2);
}

static void test_subscribe_answers(void)
{
    const golden_vec_t *rsp = golden_find("gaps1_system_subscribe_rsp");
    CHECK(rsp != NULL);
    stats_sub_t s;
    memset(&s, 0, sizeof s);
    stats_sub_hello(&s);
    const uint32_t session = s.session;
    stats_sub_answer(&s, session, 2000, 3, NULL, 0); /* ERR: nothing */
    CHECK(!s.has_subscribed);
    stats_sub_answer(&s, session, 2000, -1, NULL, 0); /* no answer: nothing */
    CHECK(!s.has_subscribed);
    stats_sub_answer(&s, session, 2000, 1, (const uint8_t *)"\x01", 1); /* a RSP that is not a map */
    CHECK(!s.has_subscribed);
    stats_sub_answer(&s, session, 2000, 1, rsp->payload, rsp->payload_len);
    CHECK(s.has_subscribed);
    CHECK_EQ_INT(s.subscribed, 2000);
    stats_sub_hello(&s); /* a new session: nothing subscribed in it, and the old session's answer is ignored */
    CHECK(!s.has_subscribed);
    stats_sub_answer(&s, session, 5000, 1, rsp->payload, rsp->payload_len);
    CHECK(!s.has_subscribed);
    stats_sub_answer(&s, s.session, 1000, 1, rsp->payload, rsp->payload_len);
    CHECK(s.has_subscribed);
    CHECK_EQ_INT(s.subscribed, 1000);
}

static void test_subscribe_payload_is_the_vector(void)
{
    uint8_t b[32];
    const golden_vec_t *v = golden_find("gaps1_system_subscribe_req");
    const golden_vec_t *d = golden_find("gaps1_system_subscribe_default_req");
    CHECK(v != NULL && d != NULL);
    CHECK_EQ_INT(v->chan, 1);
    CHECK_EQ_INT(v->method, 2);
    CHECK_EQ_INT(v->kind, 0);
    int n = stats_subscribe_payload(2000, b, sizeof b);
    CHECK_MEM(b, (size_t)n, v->payload, v->payload_len);
    n = stats_subscribe_payload(1000, b, sizeof b);
    CHECK_MEM(b, (size_t)n, d->payload, d->payload_len);
    CHECK_EQ_INT(stats_subscribe_payload(1000, b, 4), -1);
}

static void test_dbg_stats_layout(void)
{
    uint8_t buf[128];
    m80_cbor_writer_t w;
    stats_layout_t l;
    stats_sub_t s;
    memset(&s, 0, sizeof s);
    /* {"shown": ["mem", "cpu", "net", "gpu_temp"], "source": "section", "subscribed": null, "interval_ms": 2000},
     * canonical: keys by length then bytes */
    stats_layout_read(STATS_FIX_EXAMPLE, sizeof STATS_FIX_EXAMPLE, &l);
    m80_cbor_writer_init(&w, buf, sizeof buf);
    stats_layout_dbg(&l, &s, &w);
    int n = m80_cbor_writer_finish(&w);
    static const uint8_t WANT[] = {0xa4, 0x65, 's', 'h', 'o', 'w', 'n', 0x84, 0x63, 'm', 'e', 'm', 0x63, 'c', 'p', 'u',
                                   0x63, 'n', 'e', 't', 0x68, 'g', 'p', 'u', '_', 't', 'e', 'm', 'p', 0x66, 's', 'o',
                                   'u', 'r', 'c', 'e', 0x67, 's', 'e', 'c', 't', 'i', 'o', 'n', 0x6a, 's', 'u', 'b',
                                   's', 'c', 'r', 'i', 'b', 'e', 'd', 0xf6, 0x6b, 'i', 'n', 't', 'e', 'r', 'v', 'a',
                                   'l', '_', 'm', 's', 0x19, 0x07, 0xd0};
    CHECK_MEM(buf, (size_t)n, WANT, sizeof WANT);
    /* the default, subscribed 1000 */
    stats_layout_default(&l);
    s.has_subscribed = true;
    s.subscribed = 1000;
    m80_cbor_writer_init(&w, buf, sizeof buf);
    stats_layout_dbg(&l, &s, &w);
    n = m80_cbor_writer_finish(&w);
    m80_cbor_item_t it, v;
    CHECK(n > 0 && m80_cbor_parse(buf, (size_t)n, &it));
    char t[16];
    uint64_t u;
    CHECK(m80_cbor_map_get(it, "source", &v) && m80_cbor_get_text_buf(v, t, sizeof t));
    CHECK_STR(t, "default");
    CHECK(m80_cbor_map_get(it, "subscribed", &v) && m80_cbor_get_uint(v, &u) && u == 1000);
    CHECK(m80_cbor_map_get(it, "shown", &v) && m80_cbor_count(v) == 4);
}

TT_SUITE(run_stats_layout_tests, 1000)
{
    RUN(test_every_fixture_case);
    RUN(test_other_statuses_and_files_are_the_default);
    RUN(test_ids_and_stale_threshold);
    RUN(test_store_and_interval_accessor);
    RUN(test_subscribe_after_activations_while_linked);
    RUN(test_subscribe_answers);
    RUN(test_subscribe_payload_is_the_vector);
    RUN(test_dbg_stats_layout);
}
