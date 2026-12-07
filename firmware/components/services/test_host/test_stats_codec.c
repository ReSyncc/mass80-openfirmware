/* STATS payload parsing / re-encoding (stats_codec.c). The screen text formatting is tested in ui/test_host. */
#include "tiny_test.h"
#include "vectors.h"
#include "stats_codec.h"

static const golden_vec_t *vec(const char *name)
{
    for (int i = 0; i < GOLDEN_COUNT; i++)
        if (strcmp(GOLDEN[i].name, name) == 0) return &GOLDEN[i];
    return NULL;
}

static void test_stats_parse_golden_and_roundtrip(void)
{
    const golden_vec_t *v = vec("stats_evt");
    m80_cbor_item_t body;
    CHECK(m80_cbor_parse(v->payload, v->payload_len, &body));
    m80_stats_t s;
    CHECK(m80_stats_parse(body, &s));
    CHECK_EQ_INT(s.cpu, 123);
    CHECK_EQ_INT(s.cpu_mhz, 3200);
    CHECK_EQ_INT(s.cpu_temp, 455);
    CHECK_EQ_INT(s.gpu, 0);
    CHECK_EQ_INT(s.mem_used, 8123);
    CHECK_EQ_INT(s.mem_total, 32768);
    CHECK_EQ_INT(s.net_up, 1024);
    CHECK_EQ_INT(s.net_down, 1048576);
    CHECK(s.present & M80_STAT_GPU);
    CHECK(!(s.present & M80_STAT_GPU_TEMP));
    /* writing the parsed struct back reproduces the canonical golden payload */
    uint8_t buf[256];
    m80_cbor_writer_t w;
    m80_cbor_writer_init(&w, buf, sizeof buf);
    m80_stats_write(&s, &w);
    int n = m80_cbor_writer_finish(&w);
    CHECK_MEM(buf, n, v->payload, v->payload_len);
}

static void test_stats_parse_lenient(void)
{
    /* {"cpu": 2000 (clamped), "cpu_temp": -55, "gpu": 12.7 (float), "mem_used": "x" (wrong type),
     *  "cpu_cores": [10, 1500, "bad", 20], "future_key": {...}} */
    uint8_t buf[256];
    m80_cbor_writer_t w;
    m80_cbor_writer_init(&w, buf, sizeof buf);
    m80_cbor_map_begin(&w);
    m80_cbor_kv_uint(&w, "cpu", 2000);
    m80_cbor_kv_int(&w, "cpu_temp", -55);
    m80_cbor_put_text(&w, "gpu");
    const uint8_t f[] = { 0xFB, 0x40, 0x29, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66 }; /* 12.7 */
    m80_cbor_put_raw(&w, f, sizeof f);
    m80_cbor_kv_text(&w, "mem_used", "x");
    m80_cbor_put_text(&w, "cpu_cores");
    m80_cbor_array_begin(&w);
    m80_cbor_put_uint(&w, 10);
    m80_cbor_put_uint(&w, 1500);
    m80_cbor_put_text(&w, "bad");
    m80_cbor_put_uint(&w, 20);
    m80_cbor_array_end(&w);
    m80_cbor_put_text(&w, "future_key");
    m80_cbor_map_begin(&w);
    m80_cbor_kv_uint(&w, "a", 1);
    m80_cbor_map_end(&w);
    m80_cbor_map_end(&w);
    int n = m80_cbor_writer_finish(&w);
    CHECK(n > 0);
    m80_cbor_item_t body;
    CHECK(m80_cbor_parse(buf, (size_t)n, &body));
    m80_stats_t s;
    CHECK(m80_stats_parse(body, &s));
    CHECK_EQ_INT(s.cpu, 1000);
    CHECK_EQ_INT(s.cpu_temp, -55);
    CHECK_EQ_INT(s.gpu, 12);
    CHECK(!(s.present & M80_STAT_MEM_USED));
    CHECK_EQ_INT(s.n_cores, 3);
    CHECK(s.cores[0] == 10 && s.cores[1] == 1000 && s.cores[2] == 20);

    /* not a map */
    const uint8_t arr[] = { 0x80 };
    CHECK(m80_cbor_parse(arr, 1, &body));
    CHECK(!m80_stats_parse(body, &s));
    CHECK_EQ_INT(s.present, 0);
}

TT_SUITE(run_stats_codec_tests, 400)
{
    RUN(test_stats_parse_golden_and_roundtrip);
    RUN(test_stats_parse_lenient);
}
