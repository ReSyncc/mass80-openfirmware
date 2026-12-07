/* control.HELLO codec and boot id (v1 clarifications), checked against the golden vectors. */
#include "tiny_test.h"
#include "vectors.h"
#include "hello_codec.h"

static const golden_vec_t *vec(const char *name)
{
    for (int i = 0; i < GOLDEN_COUNT; i++)
        if (strcmp(GOLDEN[i].name, name) == 0) return &GOLDEN[i];
    return NULL;
}

static void test_hello_req_with_session_identity(void)
{
    const golden_vec_t *v = vec("hello_req_session");
    CHECK(v != NULL);
    m80_cbor_item_t body;
    CHECK(m80_cbor_parse(v->payload, v->payload_len, &body));
    m80_hello_req_t q;
    CHECK(m80_hello_parse(body, &q));
    CHECK_EQ_INT(q.proto, 1);
    CHECK_STR(q.host, "m80d");
    CHECK_STR(q.host_ver, "0.2.0");
    CHECK(q.has_max_frame);
    CHECK_EQ_INT(q.max_frame, 4096);
    CHECK(q.has_host_id);
    for (int i = 0; i < M80_HOST_ID_LEN; i++) CHECK_EQ_INT(q.host_id[i], 0xA0 + i);
    CHECK_STR(q.host_name, "studio-mac");
    CHECK(q.has_profile_rev);
    for (int i = 0; i < M80_PROFILE_REV_LEN; i++) CHECK_EQ_INT(q.profile_rev[i], i + 1);
}

static void test_hello_req_without_session_identity(void)
{
    const golden_vec_t *v = vec("hello_req");
    m80_cbor_item_t body;
    CHECK(m80_cbor_parse(v->payload, v->payload_len, &body));
    m80_hello_req_t q;
    CHECK(m80_hello_parse(body, &q));
    CHECK_STR(q.host, "m80d");
    CHECK(!q.has_host_id);
    CHECK(!q.has_profile_rev);
    CHECK_STR(q.host_name, "");
    /* not a map */
    const uint8_t arr[] = { 0x80 };
    CHECK(m80_cbor_parse(arr, 1, &body));
    CHECK(!m80_hello_parse(body, &q));
}

static void test_hello_req_bad_identity_is_ignored(void)
{
    /* host_id of the wrong length / type, an over-long host_name with multi-byte characters */
    uint8_t buf[512];
    m80_cbor_writer_t w;
    m80_cbor_writer_init(&w, buf, sizeof buf);
    m80_cbor_map_begin(&w);
    m80_cbor_kv_uint(&w, "proto", 1);
    const uint8_t short_id[5] = { 1, 2, 3, 4, 5 };
    m80_cbor_kv_bytes(&w, "host_id", short_id, sizeof short_id);
    m80_cbor_kv_text(&w, "profile_rev", "not bytes");
    char name[200] = "";
    for (int i = 0; i < 40; i++) strcat(name, "\xc3\xa9"); /* 40 x U+00E9 = 80 bytes */
    m80_cbor_kv_text(&w, "host_name", name);
    m80_cbor_kv_text(&w, "host", "a-very-long-host-software-name-that-does-not-fit");
    m80_cbor_map_end(&w);
    int n = m80_cbor_writer_finish(&w);
    CHECK(n > 0);
    m80_cbor_item_t body;
    CHECK(m80_cbor_parse(buf, (size_t)n, &body));
    m80_hello_req_t q;
    CHECK(m80_hello_parse(body, &q));
    CHECK(!q.has_host_id);
    CHECK(!q.has_profile_rev);
    CHECK(!q.has_max_frame);
    CHECK_EQ_INT(strlen(q.host_name), 62);                 /* 63 would split a character */
    CHECK_EQ_INT(strlen(q.host), sizeof q.host - 1);
}

static void test_hello_rsp_matches_golden(void)
{
    const golden_vec_t *v = vec("hello_rsp_boot_id");
    CHECK(v != NULL);
    static const char *const caps[] = { "stats" };
    const uint8_t dev[6] = { 0, 1, 2, 3, 4, 5 };
    const m80_hello_rsp_t rsp = { .fw = "m80fw", .fw_ver = "0.2.0", .device_id = dev, .device_id_len = 6,
                                  .max_frame = 4096, .caps = caps, .ncaps = 1, .boot_id = 0x8E3A0001u };
    uint8_t buf[256];
    m80_cbor_writer_t w;
    m80_cbor_writer_init(&w, buf, sizeof buf);
    m80_hello_write_rsp(&w, &rsp);
    int n = m80_cbor_writer_finish(&w);
    CHECK(n > 0);
    CHECK_MEM(buf, (size_t)n, v->payload, v->payload_len);  /* canonical, byte for byte */
}

static void test_hello_rsp_with_build_matches_golden(void)
{
    const golden_vec_t *v = vec("hello_rsp_build");
    CHECK(v != NULL);
    static const char *const caps[] = { "stats" };
    const uint8_t dev[6] = { 0, 1, 2, 3, 4, 5 };
    const m80_hello_rsp_t rsp = { .fw = "m80fw", .fw_ver = "0.1.0", .device_id = dev, .device_id_len = 6,
                                  .max_frame = 4096, .caps = caps, .ncaps = 1, .boot_id = 0x8E3A0001u,
                                  .build = "5e2ef88e1234abcd-hw" };
    uint8_t buf[256];
    m80_cbor_writer_t w;
    m80_cbor_writer_init(&w, buf, sizeof buf);
    m80_hello_write_rsp(&w, &rsp);
    int n = m80_cbor_writer_finish(&w);
    CHECK(n > 0);
    CHECK_MEM(buf, (size_t)n, v->payload, v->payload_len);
    /* the INFO vector carries the same key */
    m80_cbor_item_t body, it;
    char build[32];
    v = vec("info_rsp_build");
    CHECK(v != NULL);
    CHECK(m80_cbor_parse(v->payload, v->payload_len, &body));
    CHECK(m80_cbor_map_get(body, "build", &it) && m80_cbor_get_text_buf(it, build, sizeof build));
    CHECK_STR(build, "5e2ef88e1234abcd-hw");
}

static void test_info_vector_carries_boot_id(void)
{
    const golden_vec_t *v = vec("info_rsp_boot_id");
    m80_cbor_item_t body, it;
    uint64_t id;
    CHECK(m80_cbor_parse(v->payload, v->payload_len, &body));
    CHECK(m80_cbor_map_get(body, "boot_id", &it) && m80_cbor_get_uint(it, &id));
    CHECK_EQ_INT(id, 0x8E3A0001u);
}

static void test_boot_id(void)
{
    CHECK_EQ_INT(m80_boot_id_make(1, 0), 1);                       /* emulator: RNG reads 0 */
    CHECK_EQ_INT(m80_boot_id_make(2, 0), 2);
    CHECK_EQ_INT(m80_boot_id_make(0x10000, 0), 1);                 /* never 0 */
    CHECK_EQ_INT(m80_boot_id_make(7, 0xABCD1234u), 0xABCD0007u);
    /* consecutive boots always differ, whatever the RNG says */
    unsigned seed = 99;
    for (uint32_t n = 1; n < 2000; n++) {
        uint32_t a = m80_boot_id_make(n, tt_rand(&seed)), b = m80_boot_id_make(n + 1, tt_rand(&seed));
        CHECK(a != b && a != 0 && b != 0);
    }
}

TT_SUITE(run_hello_tests, 500)
{
    RUN(test_hello_req_with_session_identity);
    RUN(test_hello_req_without_session_identity);
    RUN(test_hello_req_bad_identity_is_ignored);
    RUN(test_hello_rsp_matches_golden);
    RUN(test_hello_rsp_with_build_matches_golden);
    RUN(test_info_vector_carries_boot_id);
    RUN(test_boot_id);
}
