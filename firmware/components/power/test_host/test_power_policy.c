/* The display power policy (power_policy.h): defaults, partial updates, validation, the NVS blob. */
#include "tiny_test.h"
#include "vectors.h"
#include "power_policy.h"

static void test_policy_defaults(void)
{
    power_policy_t p;
    power_policy_default(&p);
    /* README "Defaults" */
    CHECK_EQ_INT(p.dim_after_s, 120);
    CHECK_EQ_INT(p.off_after_s, 300);
    CHECK_EQ_INT(p.dim_level, 15);
    CHECK_STR(power_on_lock_name(p.on_lock), "off");
    CHECK(p.wake_on_touch);
    CHECK_EQ_INT(p.touch_awake_s, 30);
    CHECK(!p.always_on_clock);
    CHECK(p.pixel_shift);
    CHECK_EQ_INT(p.static_limit_s, 600);
    CHECK(power_policy_check(&p) == NULL);
}

/* the POLICY_SET vector carries the defaults (fixtures/policy_default.json); applying it changes nothing */
static void test_policy_apply_vector(void)
{
    const golden_vec_t *v = golden_find("power_policy_set_req");
    CHECK(v != NULL);
    m80_cbor_item_t map;
    CHECK(m80_cbor_parse(v->payload, v->payload_len, &map));
    power_policy_t p, d;
    power_policy_default(&d);
    memset(&p, 0, sizeof p);
    p.dim_after_s = 5; p.off_after_s = 5; p.dim_level = 1; p.touch_awake_s = 5; p.static_limit_s = 60;
    const char *bad = NULL;
    CHECK(power_policy_apply_cbor(&p, map, &bad));
    CHECK(bad == NULL);
    CHECK(memcmp(&p, &d, sizeof p) == 0);
    uint8_t buf[256];
    m80_cbor_writer_t w;
    m80_cbor_writer_init(&w, buf, sizeof buf);
    power_policy_write_cbor(&p, -1, &w);
    CHECK_MEM(buf, (size_t)m80_cbor_writer_finish(&w), v->payload, v->payload_len);
}

static bool apply_one_uint(power_policy_t *p, const char *key, uint64_t v, const char **bad)
{
    uint8_t buf[64];
    m80_cbor_writer_t w;
    m80_cbor_writer_init(&w, buf, sizeof buf);
    m80_cbor_map_begin(&w);
    m80_cbor_kv_uint(&w, key, v);
    m80_cbor_map_end(&w);
    m80_cbor_item_t map;
    m80_cbor_parse(buf, (size_t)m80_cbor_writer_finish(&w), &map);
    return power_policy_apply_cbor(p, map, bad);
}

static void test_policy_ranges(void)
{
    power_policy_t p;
    const char *bad;
    power_policy_default(&p);
    CHECK(apply_one_uint(&p, "dim_after_s", 5, &bad));
    CHECK(apply_one_uint(&p, "off_after_s", 5, &bad));           /* off == dim is allowed */
    CHECK(!apply_one_uint(&p, "dim_after_s", 6, &bad));           /* would exceed the off_after_s in force */
    CHECK_STR(bad, "dim_after_s");
    CHECK(apply_one_uint(&p, "off_after_s", 86400, &bad));
    CHECK(apply_one_uint(&p, "dim_after_s", 86400, &bad));
    CHECK(!apply_one_uint(&p, "off_after_s", 86399, &bad));
    CHECK_STR(bad, "off_after_s");
    CHECK(apply_one_uint(&p, "dim_level", 100, &bad));
    CHECK(apply_one_uint(&p, "dim_level", 1, &bad));
    CHECK(apply_one_uint(&p, "touch_awake_s", 3600, &bad));
    CHECK(apply_one_uint(&p, "static_limit_s", 60, &bad));
    CHECK(!apply_one_uint(&p, "static_limit_s", 1ull << 40, &bad));
    CHECK_STR(bad, "static_limit_s");
    CHECK(power_policy_check(&p) == NULL);

    /* several bad keys: the first in contract order is named; nothing is applied */
    power_policy_t before = p;
    uint8_t buf[96];
    m80_cbor_writer_t w;
    m80_cbor_writer_init(&w, buf, sizeof buf);
    m80_cbor_map_begin(&w);
    m80_cbor_kv_uint(&w, "static_limit_s", 1);
    m80_cbor_kv_uint(&w, "dim_level", 0);
    m80_cbor_kv_uint(&w, "dim_after_s", 300);
    m80_cbor_map_end(&w);
    m80_cbor_item_t map;
    CHECK(m80_cbor_parse(buf, (size_t)m80_cbor_writer_finish(&w), &map));
    CHECK(!power_policy_apply_cbor(&p, map, &bad));
    CHECK_STR(bad, "dim_level");
    CHECK(memcmp(&p, &before, sizeof p) == 0);
}

static void test_policy_blob(void)
{
    power_policy_t p, q;
    power_policy_default(&p);
    p.dim_after_s = 77; p.off_after_s = 4321; p.dim_level = 42; p.on_lock = POWER_LOCK_DIM;
    p.wake_on_touch = false; p.touch_awake_s = 3600; p.always_on_clock = true; p.pixel_shift = false;
    p.static_limit_s = 86400;
    uint8_t blob[POWER_POLICY_BLOB_LEN];
    CHECK_EQ_INT(power_policy_pack(&p, blob), POWER_POLICY_BLOB_LEN);
    CHECK(power_policy_unpack(&q, blob, sizeof blob));
    CHECK(memcmp(&p, &q, sizeof p) == 0);
    CHECK(!power_policy_unpack(&q, blob, sizeof blob - 1));
    for (size_t i = 0; i < sizeof blob; i++) {                    /* any single corruption is rejected */
        uint8_t c[POWER_POLICY_BLOB_LEN];
        memcpy(c, blob, sizeof c);
        c[i] ^= 0x10;
        CHECK(!power_policy_unpack(&q, c, sizeof c));
    }
    p.dim_level = 0;                                              /* well-formed but out of range */
    power_policy_pack(&p, blob);
    CHECK(!power_policy_unpack(&q, blob, sizeof blob));
}

/* gaps1 "Row 6": POLICY_SET's brightness is read on its own (after every other key), never stored in the policy */
static void test_policy_brightness_key(void)
{
    const golden_vec_t *v = golden_find("gaps1_power_policy_set_brightness_req");
    CHECK(v != NULL);
    m80_cbor_item_t map;
    CHECK(m80_cbor_parse(v->payload, v->payload_len, &map));
    bool present = false;
    uint8_t level = 0;
    CHECK(power_policy_brightness_cbor(map, &present, &level));
    CHECK(present);
    CHECK_EQ_INT(level, 55);
    power_policy_t p, d;                                         /* the rest of the vector is the defaults */
    power_policy_default(&d);
    p = d;
    const char *bad = NULL;
    CHECK(power_policy_apply_cbor(&p, map, &bad));
    CHECK(memcmp(&p, &d, sizeof p) == 0);
    /* POLICY_GET's shape: the defaults with the level in force (the vector's 80) */
    const golden_vec_t *rsp = golden_find("gaps1_power_policy_get_brightness_rsp");
    CHECK(rsp != NULL);
    uint8_t buf[256];
    m80_cbor_writer_t w;
    m80_cbor_writer_init(&w, buf, sizeof buf);
    power_policy_write_cbor(&d, 80, &w);
    CHECK_MEM(buf, (size_t)m80_cbor_writer_finish(&w), rsp->payload, rsp->payload_len);
    /* absent: nothing to apply (the policy vector of wave 1 has none) */
    const golden_vec_t *old = golden_find("power_policy_set_req");
    CHECK(m80_cbor_parse(old->payload, old->payload_len, &map));
    level = 7;
    CHECK(power_policy_brightness_cbor(map, &present, &level));
    CHECK(!present && level == 7);
    /* 0 and 100 are levels; 101, -1, a text, a bool, null and a float are not */
    static const uint8_t ok0[] = { 0xA1, 0x6A, 'b', 'r', 'i', 'g', 'h', 't', 'n', 'e', 's', 's', 0x00 };
    static const uint8_t ok100[] = { 0xA1, 0x6A, 'b', 'r', 'i', 'g', 'h', 't', 'n', 'e', 's', 's', 0x18, 100 };
    CHECK(m80_cbor_parse(ok0, sizeof ok0, &map) && power_policy_brightness_cbor(map, &present, &level));
    CHECK(present && level == 0);
    CHECK(m80_cbor_parse(ok100, sizeof ok100, &map) && power_policy_brightness_cbor(map, &present, &level));
    CHECK(present && level == 100);
    static const uint8_t bad_vals[][3] = { { 0x18, 101 }, { 0x20 }, { 0x61, '5' }, { 0xF5 }, { 0xF6 }, { 0xF9, 0x52, 0xE0 } };
    static const size_t bad_len[] = { 2, 1, 2, 1, 1, 3 };
    for (size_t i = 0; i < sizeof bad_len / sizeof bad_len[0]; i++) {
        uint8_t m[16] = { 0xA1, 0x6A, 'b', 'r', 'i', 'g', 'h', 't', 'n', 'e', 's', 's' };
        memcpy(m + 12, bad_vals[i], bad_len[i]);
        CHECK(m80_cbor_parse(m, 12 + bad_len[i], &map));
        level = 9;
        CHECK(!power_policy_brightness_cbor(map, &present, &level));
        CHECK(present && level == 9);
    }
    m80_cbor_item_t none = { 0 };                               /* not a map (an empty payload): nothing present */
    CHECK(power_policy_brightness_cbor(none, &present, &level) && !present);
}

TT_SUITE(run_power_policy_tests, 1000)
{
    RUN(test_policy_defaults);
    RUN(test_policy_apply_vector);
    RUN(test_policy_brightness_key);
    RUN(test_policy_ranges);
    RUN(test_policy_blob);
}
