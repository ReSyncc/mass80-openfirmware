/* CBOR writer (canonical output vs. the golden payloads), reader, and malformed-input robustness. */
#include <stdlib.h>
#include "tiny_test.h"
#include "vectors.h"
#include "m80_cbor.h"

static const golden_vec_t *vec(const char *name)
{
    for (int i = 0; i < GOLDEN_COUNT; i++)
        if (strcmp(GOLDEN[i].name, name) == 0) return &GOLDEN[i];
    return NULL;
}

#define EXPECT_PAYLOAD(w, name) do { const golden_vec_t *_v = vec(name); CHECK(_v != NULL); \
    int _n = m80_cbor_writer_finish(w); CHECK(_n >= 0); CHECK_MEM((w)->buf, _n, _v->payload, _v->payload_len); } while (0)

/* Keys are deliberately written in non-canonical order: map_end must sort them. */
static void test_writer_matches_golden_payloads(void)
{
    uint8_t buf[1024];
    m80_cbor_writer_t w;

    m80_cbor_writer_init(&w, buf, sizeof buf);
    m80_cbor_put_text(&w, "hi");
    EXPECT_PAYLOAD(&w, "ping_req");

    m80_cbor_writer_init(&w, buf, sizeof buf);
    m80_cbor_map_begin(&w);
    m80_cbor_kv_uint(&w, "max_frame", 4096);
    m80_cbor_kv_text(&w, "host_ver", "0.1.0");
    m80_cbor_kv_uint(&w, "proto", 1);
    m80_cbor_kv_text(&w, "host", "m80d");
    m80_cbor_map_end(&w);
    EXPECT_PAYLOAD(&w, "hello_req");

    const uint8_t id[6] = { 0, 1, 2, 3, 4, 5 };
    m80_cbor_writer_init(&w, buf, sizeof buf);
    m80_cbor_map_begin(&w);
    m80_cbor_kv_uint(&w, "proto", 1);
    m80_cbor_kv_text(&w, "fw", "m80fw");
    m80_cbor_kv_text(&w, "fw_ver", "0.1.0");
    m80_cbor_kv_bytes(&w, "device_id", id, sizeof id);
    m80_cbor_kv_uint(&w, "max_frame", 4096);
    m80_cbor_put_text(&w, "caps");
    m80_cbor_array_begin(&w);
    m80_cbor_put_text(&w, "stats");
    m80_cbor_array_end(&w);
    m80_cbor_map_end(&w);
    EXPECT_PAYLOAD(&w, "hello_rsp");

    m80_cbor_writer_init(&w, buf, sizeof buf);
    m80_cbor_map_begin(&w);
    m80_cbor_kv_uint(&w, "unix_ms", 1794500000000ull);
    m80_cbor_kv_int(&w, "tz_min", -480);
    m80_cbor_map_end(&w);
    EXPECT_PAYLOAD(&w, "time_set");

    m80_cbor_writer_init(&w, buf, sizeof buf);
    m80_cbor_map_begin(&w);
    m80_cbor_kv_uint(&w, "net_down", 1048576);
    m80_cbor_kv_uint(&w, "mem_total", 32768);
    m80_cbor_kv_uint(&w, "cpu", 123);
    m80_cbor_kv_uint(&w, "cpu_temp", 455);
    m80_cbor_kv_uint(&w, "gpu", 0);
    m80_cbor_kv_uint(&w, "mem_used", 8123);
    m80_cbor_kv_uint(&w, "cpu_mhz", 3200);
    m80_cbor_kv_uint(&w, "net_up", 1024);
    m80_cbor_map_end(&w);
    EXPECT_PAYLOAD(&w, "stats_evt");

    m80_cbor_writer_init(&w, buf, sizeof buf);
    m80_cbor_map_begin(&w);
    m80_cbor_kv_uint(&w, "code", 1);
    m80_cbor_kv_text(&w, "msg", "unknown method");
    m80_cbor_map_end(&w);
    EXPECT_PAYLOAD(&w, "err_unknown_method");

    uint8_t zeros[40] = { 0 };
    m80_cbor_writer_init(&w, buf, sizeof buf);
    m80_cbor_map_begin(&w);
    m80_cbor_kv_bytes(&w, "data", zeros, sizeof zeros);
    m80_cbor_kv_uint(&w, "off", 0);
    m80_cbor_kv_uint(&w, "xfer", 0);
    m80_cbor_map_end(&w);
    EXPECT_PAYLOAD(&w, "zeros_payload");

    uint8_t ab[600];
    memset(ab, 0xAB, sizeof ab);
    m80_cbor_writer_init(&w, buf, sizeof buf);
    m80_cbor_map_begin(&w);
    m80_cbor_kv_bytes(&w, "data", ab, sizeof ab);
    m80_cbor_kv_uint(&w, "xfer", 1);
    m80_cbor_kv_uint(&w, "off", 512);
    m80_cbor_map_end(&w);
    EXPECT_PAYLOAD(&w, "long_run_no_zero");

    m80_cbor_writer_init(&w, buf, sizeof buf);
    m80_cbor_map_begin(&w);
    m80_cbor_kv_text(&w, "msg", "hello");
    m80_cbor_kv_text(&w, "tag", "main");
    m80_cbor_kv_uint(&w, "lvl", 3);
    m80_cbor_map_end(&w);
    EXPECT_PAYLOAD(&w, "log_evt");
}

static void test_writer_ints_and_nesting(void)
{
    uint8_t buf[256];
    m80_cbor_writer_t w;
    struct { int64_t v; const char *hex; } cases[] = {
        { 0, "00" }, { 23, "17" }, { 24, "1818" }, { 255, "18ff" }, { 256, "190100" }, { 65535, "19ffff" },
        { 65536, "1a00010000" }, { 4294967295LL, "1affffffff" }, { 4294967296LL, "1b0000000100000000" },
        { -1, "20" }, { -24, "37" }, { -25, "3818" }, { -480, "3901df" }, { INT64_MIN, "3b7fffffffffffffff" },
    };
    for (size_t i = 0; i < sizeof cases / sizeof cases[0]; i++) {
        m80_cbor_writer_init(&w, buf, sizeof buf);
        m80_cbor_put_int(&w, cases[i].v);
        int n = m80_cbor_writer_finish(&w);
        char hex[64] = { 0 };
        for (int k = 0; k < n; k++) snprintf(hex + 2 * k, sizeof hex - 2 * (size_t)k, "%02x", buf[k]);
        CHECK_STR(hex, cases[i].hex);
        m80_cbor_item_t it;
        int64_t back;
        CHECK(m80_cbor_parse(buf, (size_t)n, &it) && m80_cbor_get_int(it, &back) && back == cases[i].v);
    }
    /* nested maps sort independently at each level; 24 entries need a 2-byte array head */
    m80_cbor_writer_init(&w, buf, sizeof buf);
    m80_cbor_map_begin(&w);
    m80_cbor_put_text(&w, "z");
    m80_cbor_map_begin(&w);
    m80_cbor_kv_uint(&w, "b", 2);
    m80_cbor_kv_uint(&w, "a", 1);
    m80_cbor_map_end(&w);
    m80_cbor_put_text(&w, "arr");
    m80_cbor_array_begin(&w);
    for (int i = 0; i < 24; i++) m80_cbor_put_uint(&w, (uint64_t)i);
    m80_cbor_array_end(&w);
    m80_cbor_kv_bool(&w, "t", true);
    m80_cbor_put_text(&w, "n");
    m80_cbor_put_null(&w);
    m80_cbor_map_end(&w);
    int n = m80_cbor_writer_finish(&w);
    CHECK(n > 0);
    /* expected order by encoded key: "n" (61 6e) < "t" (61 74) < "z" (61 7a) < "arr" (63 ...) */
    const uint8_t expect_prefix[] = { 0xA4, 0x61, 'n', 0xF6, 0x61, 't', 0xF5, 0x61, 'z', 0xA2, 0x61, 'a', 0x01, 0x61, 'b', 0x02,
                                      0x63, 'a', 'r', 'r', 0x98, 0x18 };
    CHECK(n > (int)sizeof expect_prefix);
    CHECK_MEM(buf, sizeof expect_prefix, expect_prefix, sizeof expect_prefix);
    m80_cbor_item_t root, v;
    CHECK(m80_cbor_parse(buf, (size_t)n, &root));
    CHECK(m80_cbor_map_get(root, "arr", &v) && m80_cbor_count(v) == 24);
    m80_cbor_item_t e;
    uint64_t u;
    CHECK(m80_cbor_array_at(v, 23, &e) && m80_cbor_get_uint(e, &u) && u == 23);
    CHECK(!m80_cbor_array_at(v, 24, &e));
    CHECK(m80_cbor_map_get(root, "z", &v) && m80_cbor_map_get(v, "b", &e) && m80_cbor_get_uint(e, &u) && u == 2);
    bool b;
    CHECK(m80_cbor_map_get(root, "t", &v) && m80_cbor_get_bool(v, &b) && b);
    CHECK(!m80_cbor_map_get(root, "missing", &v));
}

static void test_writer_overflow_and_misuse(void)
{
    uint8_t buf[8];
    m80_cbor_writer_t w;
    m80_cbor_writer_init(&w, buf, sizeof buf);
    m80_cbor_put_text(&w, "this does not fit");
    CHECK_EQ_INT(m80_cbor_writer_finish(&w), -1);

    uint8_t big[64];
    m80_cbor_writer_init(&w, big, sizeof big);
    m80_cbor_map_begin(&w);
    m80_cbor_put_text(&w, "k"); /* key without value */
    m80_cbor_map_end(&w);
    CHECK_EQ_INT(m80_cbor_writer_finish(&w), -1);

    m80_cbor_writer_init(&w, big, sizeof big);
    m80_cbor_map_begin(&w);
    CHECK_EQ_INT(m80_cbor_writer_finish(&w), -1); /* unbalanced */
    m80_cbor_array_end(&w);                       /* wrong container type */
    CHECK_EQ_INT(m80_cbor_writer_finish(&w), -1);

    /* container header growth at map_end must also respect capacity */
    uint8_t tight[26];
    m80_cbor_writer_init(&w, tight, sizeof tight);
    m80_cbor_array_begin(&w);
    for (int i = 0; i < 26; i++) m80_cbor_put_uint(&w, 1);
    m80_cbor_array_end(&w); /* needs 2 header bytes -> 28 > 26 */
    CHECK_EQ_INT(m80_cbor_writer_finish(&w), -1);

    /* nesting limit */
    m80_cbor_writer_init(&w, big, sizeof big);
    for (int i = 0; i < M80_CBOR_MAX_DEPTH + 2; i++) m80_cbor_array_begin(&w);
    CHECK_EQ_INT(m80_cbor_writer_finish(&w), -1);
}

static void test_reader_golden(void)
{
    m80_cbor_item_t root, v;
    const golden_vec_t *g = vec("hello_rsp");
    CHECK(m80_cbor_parse(g->payload, g->payload_len, &root));
    CHECK_EQ_INT(m80_cbor_type(root), M80_CBOR_MAP);
    CHECK_EQ_INT(m80_cbor_count(root), 6);
    char s[16];
    CHECK(m80_cbor_map_get(root, "fw", &v) && m80_cbor_get_text_buf(v, s, sizeof s));
    CHECK_STR(s, "m80fw");
    CHECK(!m80_cbor_get_text_buf(v, s, 5)); /* does not fit with NUL */
    const uint8_t *b;
    size_t bn;
    CHECK(m80_cbor_map_get(root, "device_id", &v) && m80_cbor_get_bytes(v, &b, &bn) && bn == 6 && b[5] == 5);
    CHECK(m80_cbor_map_get(root, "caps", &v) && m80_cbor_count(v) == 1);
    m80_cbor_item_t k, val;
    CHECK(m80_cbor_map_entry(root, 0, &k, &val) && m80_cbor_get_text_buf(k, s, sizeof s));
    CHECK_STR(s, "fw");
    CHECK(!m80_cbor_map_entry(root, 6, &k, &val));

    g = vec("time_set");
    CHECK(m80_cbor_parse(g->payload, g->payload_len, &root));
    uint64_t ms;
    int64_t tz;
    CHECK(m80_cbor_map_get(root, "unix_ms", &v) && m80_cbor_get_uint(v, &ms) && ms == 1794500000000ull);
    CHECK(m80_cbor_map_get(root, "tz_min", &v) && m80_cbor_get_int(v, &tz) && tz == -480);
    CHECK(!m80_cbor_get_uint(v, &ms)); /* negative is not a uint */
}

static void test_reader_floats(void)
{
    struct { const char *hex; double v; } cases[] = {
        { "f93c00", 1.0 }, { "f9c000", -2.0 }, { "f93e00", 1.5 }, { "f90001", 5.960464477539063e-8 },
        { "fa47c35000", 100000.0 }, { "fb3ff199999999999a", 1.1 },
    };
    for (size_t i = 0; i < sizeof cases / sizeof cases[0]; i++) {
        uint8_t b[16];
        size_t n = strlen(cases[i].hex) / 2;
        for (size_t k = 0; k < n; k++) sscanf(cases[i].hex + 2 * k, "%2hhx", &b[k]);
        m80_cbor_item_t it;
        double d;
        CHECK(m80_cbor_parse(b, n, &it) && m80_cbor_get_double(it, &d));
        CHECK(d == cases[i].v);
    }
}

static void test_reader_rejects_malformed(void)
{
    struct { const char *hex; } bad[] = {
        { "" }, { "18" }, { "19ff" }, { "62ff" }, { "a1" }, { "a16161" }, { "82" }, { "8201" },
        { "9f01ff" },  /* indefinite array: unsupported */
        { "5f41ff" },  /* indefinite bytes */
        { "1c" },      /* reserved additional info */
        { "f818" },    /* simple value < 32 in two-byte form */
        { "c1" },      /* tag without content */
        { "7bffffffffffffffff" }, /* absurd text length */
        { "bbffffffffffffffff" }, /* absurd map length */
        { "0101" },    /* trailing bytes (parse requires exactly one item) */
    };
    for (size_t i = 0; i < sizeof bad / sizeof bad[0]; i++) {
        uint8_t b[32];
        size_t n = strlen(bad[i].hex) / 2;
        for (size_t k = 0; k < n; k++) sscanf(bad[i].hex + 2 * k, "%2hhx", &b[k]);
        m80_cbor_item_t it;
        CHECK(!m80_cbor_parse(b, n, &it));
    }
    /* deep nesting is bounded (no recursion blow-up) */
    static uint8_t deep[100000];
    memset(deep, 0x81, sizeof deep - 1);
    deep[sizeof deep - 1] = 0x00;
    m80_cbor_item_t it;
    CHECK(!m80_cbor_parse(deep, sizeof deep, &it));
    /* exactly at the limit is fine */
    uint8_t ok[M80_CBOR_MAX_DEPTH + 1];
    memset(ok, 0x81, M80_CBOR_MAX_DEPTH);
    ok[M80_CBOR_MAX_DEPTH] = 0x00;
    CHECK(m80_cbor_parse(ok, sizeof ok, &it));
}

static void test_reader_fuzz(void)
{
    unsigned seed = 777;
    uint8_t buf[256];
    int accepted = 0;
    for (int iter = 0; iter < 200000; iter++) {
        size_t n = 1 + tt_rand(&seed) % sizeof buf;
        for (size_t i = 0; i < n; i++) buf[i] = (uint8_t)tt_rand(&seed);
        int l = m80_cbor_check(buf, n, false);
        if (l < 0) continue;
        CHECK(l <= (int)n);
        accepted++;
        /* exercise every accessor on whatever was accepted */
        m80_cbor_item_t it = { buf, (size_t)l }, a, b;
        uint64_t u; int64_t s; double d; bool bo; const char *t; size_t tn;
        (void)m80_cbor_get_uint(it, &u); (void)m80_cbor_get_int(it, &s); (void)m80_cbor_get_double(it, &d);
        (void)m80_cbor_get_bool(it, &bo); (void)m80_cbor_get_text(it, &t, &tn);
        int c = m80_cbor_count(it);
        for (int k = 0; k < c && k < 8; k++) {
            (void)m80_cbor_array_at(it, (size_t)k, &a);
            (void)m80_cbor_map_entry(it, (size_t)k, &a, &b);
        }
        (void)m80_cbor_map_get(it, "cpu", &a);
    }
    CHECK(accepted > 1000);
}

TT_SUITE(run_cbor_tests, 200)
{
    RUN(test_writer_matches_golden_payloads);
    RUN(test_writer_ints_and_nesting);
    RUN(test_writer_overflow_and_misuse);
    RUN(test_reader_golden);
    RUN(test_reader_floats);
    RUN(test_reader_rejects_malformed);
    RUN(test_reader_fuzz);
}
