/*
 * The clock's portable core (clock_core.c) against the contract's fixtures (docs/contracts/clock/fixtures, as the
 * generated clock_fixtures.h) and golden frames: the record's layout and validity, every restore case, one keyboard's
 * TIME_SETs from power-on (with a kept restart between them), INFO "clock", and the anchors with a fake clock and
 * counter (README "Acceptance tests", firmware host tests).
 */
#include <stddef.h>
#include <stdio.h>
#include <string.h>
#include "tiny_test.h"
#include "clock.h"
#include "clock_core.h"
#include "clock_fixtures.h"
#include "vectors.h"

static void load(clock_record_t *r, const uint8_t bytes[120]) { memcpy(r, bytes, sizeof *r); }

/* ------------------------------------------------------------------------------------------------ the record */
static void test_record_layout_is_the_contract(void)
{
    CHECK_EQ_INT(sizeof(clock_record_t), CLOCK_FIX_SIZE);
    CHECK_EQ_INT(CLOCK_MAGIC, CLOCK_FIX_MAGIC);
    CHECK_EQ_INT(CLOCK_VERSION, CLOCK_FIX_VERSION);
    CHECK_EQ_INT(CLOCK_FLOOR_MS, CLOCK_FIX_FLOOR_MS);
    static const struct { const char *name; size_t off, size; } ours[] = {
        {"magic", offsetof(clock_record_t, magic), 4},           {"version", offsetof(clock_record_t, version), 2},
        {"flags", offsetof(clock_record_t, flags), 2},           {"seq", offsetof(clock_record_t, seq), 4},
        {"reserved", offsetof(clock_record_t, reserved), 4},
        {"anchor_unix_us", offsetof(clock_record_t, anchor_unix_us), 8},
        {"anchor_lp", offsetof(clock_record_t, anchor_lp), 8},   {"set_ms", offsetof(clock_record_t, set_ms), 8},
        {"skew_ms", offsetof(clock_record_t, skew_ms), 8},       {"span_s", offsetof(clock_record_t, span_s), 4},
        {"tz", offsetof(clock_record_t, tz), CLOCK_TZ_LEN},      {"crc", offsetof(clock_record_t, crc), 4},
    };
    CHECK_EQ_INT(CLOCK_FIX_NFIELDS, sizeof ours / sizeof ours[0]);
    for (int i = 0; i < CLOCK_FIX_NFIELDS; i++) {
        CHECK_STR(CLOCK_FIX_FIELDS[i].name, ours[i].name);
        CHECK_EQ_INT(CLOCK_FIX_FIELDS[i].off, ours[i].off);
        CHECK_EQ_INT(CLOCK_FIX_FIELDS[i].size, ours[i].size);
    }
}

static void test_record_examples_parse_and_reseal(void)
{
    for (int i = 0; i < CLOCK_FIX_NSLOTS; i++) {
        const clock_fix_slot_t *e = &CLOCK_FIX_SLOTS[i];
        clock_record_t r;
        load(&r, e->bytes);
        CHECK_EQ_INT(clock_rec_valid(&r), e->valid);
        if (!e->valid) continue;
        CHECK_EQ_INT(r.magic, CLOCK_MAGIC);
        CHECK_EQ_INT(r.version, CLOCK_VERSION);
        CHECK_EQ_INT(r.flags, e->flags);
        CHECK_EQ_INT(r.seq, e->seq);
        CHECK(r.anchor_unix_us == e->anchor_unix_us);
        CHECK(r.anchor_lp == e->anchor_lp);
        CHECK(r.set_ms == e->set_ms);
        CHECK(r.skew_ms == e->skew_ms);
        CHECK_EQ_INT(r.span_s, e->span_s);
        CHECK_STR(r.tz, e->tz);
        clock_record_t again = r;
        again.crc = 0;
        clock_rec_seal(&again);                     /* re-sealed: the same 120 bytes */
        CHECK_MEM(&again, sizeof again, e->bytes, 120);
        for (size_t b = 0; b < 120; b++) {          /* a flipped byte anywhere: invalid */
            uint8_t raw[120];
            memcpy(raw, e->bytes, sizeof raw);
            raw[b] ^= 0x5A;
            clock_record_t bad;
            load(&bad, raw);
            CHECK(!clock_rec_valid(&bad));
        }
    }
}

static void test_record_examples_invalid_for_their_reason(void)
{
    int reasons = 0;
    for (int i = 0; i < CLOCK_FIX_NSLOTS; i++) {
        const clock_fix_slot_t *e = &CLOCK_FIX_SLOTS[i];
        if (e->valid) continue;
        clock_record_t r;
        load(&r, e->bytes);
        CHECK(!clock_rec_valid(&r));
        const char *why = e->invalid_because;
        if (strcmp(why, "magic") == 0) CHECK(r.magic != CLOCK_MAGIC);
        else if (strcmp(why, "version") == 0) CHECK(r.magic == CLOCK_MAGIC && r.version != CLOCK_VERSION);
        else if (strcmp(why, "crc") == 0) CHECK(r.crc != clock_rec_crc(&r));
        else if (strcmp(why, "tz") == 0) CHECK(r.crc == clock_rec_crc(&r) && memchr(r.tz, 0, sizeof r.tz) == NULL);
        else if (strcmp(why, "floor") == 0)
            CHECK(r.crc == clock_rec_crc(&r) && r.anchor_unix_us < (uint64_t)CLOCK_FLOOR_MS * 1000u);
        else CHECK(!"an unknown reason in the fixture");
        reasons++;
    }
    CHECK_EQ_INT(reasons, 5);   /* crc, magic, version, tz, floor */
}

static void test_seq_order_wraps(void)
{
    CHECK(clock_seq_newer(0, 0xFFFFFFFFu));
    CHECK(!clock_seq_newer(0xFFFFFFFFu, 0));
    CHECK(clock_seq_newer(42, 41));
    CHECK(!clock_seq_newer(5, 5));
    CHECK(clock_seq_newer(0x7FFFFFFFu, 0));
    CHECK(!clock_seq_newer(0x80000000u, 0));
}

/* ------------------------------------------------------------------------------------------------ restore */
static void test_restore_cases(void)
{
    CHECK(CLOCK_FIX_NRESTORE >= 25);
    for (int i = 0; i < CLOCK_FIX_NRESTORE; i++) {
        const clock_fix_restore_t *k = &CLOCK_FIX_RESTORE[i];
        clock_record_t slots[2];
        load(&slots[0], k->slots[0]);
        load(&slots[1], k->slots[1]);
        const clock_restore_t r = clock_restore_decide(k->reset, slots, k->lp_now, k->cal);
        if (strcmp(clock_state_name(r.state), k->state) != 0 || strcmp(clock_why_name(r.why), k->why) != 0)
            printf("    case %s\n", k->name);
        CHECK_STR(clock_state_name(r.state), k->state);
        CHECK_STR(clock_why_name(r.why), k->why);
        CHECK_EQ_INT(r.slot, k->slot);
        if (k->has_gap) CHECK(r.gap_ms == k->gap_ms);
        if (k->has_unix) CHECK(r.unix_us == k->unix_us);
        clock_core_t c;
        clock_core_init(&c);
        clock_core_restored(&c, &r, slots);
        CHECK_STR(clock_state_name(c.state), k->state);
        CHECK_EQ_INT(c.keeping, r.state == CLOCK_KEPT);   /* none: nothing written until the next TIME_SET */
        if (k->tz) CHECK_STR(c.tz, k->tz);
        else CHECK_STR(c.tz, "");
    }
}

static void test_gap_product_is_exact(void)
{
    static const uint64_t deltas[] = {0, 1, 136000, 0xFFFFFFFFull, 0x100000000ull, 0x123456789Aull,
                                      CLOCK_DELTA_MAX - 1, CLOCK_DELTA_MAX};
    static const uint32_t cals[] = {1, 3855059, 3744914, 0x00FFFFFFu, 16000000u};
    for (size_t i = 0; i < sizeof deltas / sizeof deltas[0]; i++)
        for (size_t j = 0; j < sizeof cals / sizeof cals[0]; j++) {
            unsigned __int128 want = ((unsigned __int128)deltas[i] * cals[j]) >> CLOCK_CAL_FRACT;
            CHECK(clock_gap_us(deltas[i], cals[j]) == (uint64_t)want);
        }
}

/* ------------------------------------------------------------------------------------------------ TIME_SET */
/* One keyboard from power-on (fixtures/time_set_cases.json), driven as the device drives the core: restore at
 * power-on, every TIME_SET followed by its anchor, a kept restart (0x0C) where the fixture has one. */
static void check_info(const clock_core_t *c, const clock_fix_time_set_t *s)
{
    uint8_t buf[128];
    m80_cbor_writer_t w;
    m80_cbor_writer_init(&w, buf, sizeof buf);
    clock_core_info_value(c, &w);
    m80_cbor_item_t map, v;
    CHECK(m80_cbor_parse(buf, w.len, &map));
    char st[16];
    CHECK(m80_cbor_map_get(map, "state", &v) && m80_cbor_get_text_buf(v, st, sizeof st));
    CHECK_STR(st, s->i_state);
    int64_t n;
    CHECK(m80_cbor_map_get(map, "set_ms", &v));
    if (s->i_has_set) CHECK(m80_cbor_get_int(v, &n) && n == s->i_set_ms);
    else CHECK(m80_cbor_type(v) == M80_CBOR_SIMPLE);
    CHECK(m80_cbor_map_get(map, "skew_ms", &v));
    if (s->i_has_skew) CHECK(m80_cbor_get_int(v, &n) && n == s->i_skew_ms);
    else CHECK(m80_cbor_type(v) == M80_CBOR_SIMPLE);
    CHECK(m80_cbor_map_get(map, "span_s", &v));
    if (s->i_has_span) CHECK(m80_cbor_get_int(v, &n) && n == s->i_span_s);
    else CHECK(m80_cbor_type(v) == M80_CBOR_SIMPLE);
}

/* INFO "clock" exactly as a golden frame carries it (the vector's whole INFO map has the other keys too). */
static void check_info_vector(const clock_core_t *c, const char *name)
{
    const golden_vec_t *g = golden_find(name);
    CHECK(g != NULL);
    if (!g) return;
    m80_cbor_item_t info, clk;
    CHECK(m80_cbor_parse(g->payload, g->payload_len, &info) && m80_cbor_map_get(info, "clock", &clk));
    uint8_t buf[128];
    m80_cbor_writer_t w;
    m80_cbor_writer_init(&w, buf, sizeof buf);
    clock_core_info_value(c, &w);
    CHECK_MEM(buf, w.len, clk.p, clk.n);
}

static void test_time_set_steps(void)
{
    clock_record_t slots[2];
    memset(slots, 0xA5, sizeof slots);                        /* LP SRAM after power-on: not trusted */
    clock_core_t c;
    clock_core_init(&c);
    clock_restore_t r = clock_restore_decide(0x01, slots, 1000, CLOCK_FIX_CAL_136K);
    clock_core_restored(&c, &r, slots);
    CHECK_STR(clock_why_name(c.why), "power_loss");
    check_info_vector(&c, "clock_info_rsp_none");
    uint64_t lp = 136000ull * 3600 * 5;
    CHECK(CLOCK_FIX_NTIME_SET == 6);
    for (int i = 0; i < CLOCK_FIX_NTIME_SET; i++) {
        const clock_fix_time_set_t *s = &CLOCK_FIX_TIME_SET[i];
        if (s->restart_before) {                              /* REBOOT just before: the record restores the clock */
            CHECK(clock_core_anchor(&c, slots, s->before_ms * 1000 - 1000000, lp, NULL, NULL));
            lp += 136000 / 2;                                 /* 0.5 s of restart */
            r = clock_restore_decide(0x0C, slots, lp, CLOCK_FIX_CAL_136K);
            CHECK_STR(clock_why_name(r.why), "kept");
            clock_core_restored(&c, &r, slots);
            CHECK_EQ_INT(c.state, CLOCK_KEPT);
            if (i == 2) check_info_vector(&c, "clock_info_rsp_kept");
        }
        const bool floor = clock_core_time_set(&c, s->before_ms * 1000, s->before_valid, s->set_ms * 1000, s->tz);
        if (floor) clock_rec_invalidate(slots);
        const bool wrote = clock_core_anchor(&c, slots, s->set_ms * 1000, lp, NULL, NULL);
        CHECK_STR(clock_state_name(c.state), s->state);
        CHECK(c.set_ms == s->e_set_ms);
        CHECK_EQ_INT(c.has_skew, s->has_skew);
        if (s->has_skew_ms) CHECK(c.skew_ms == s->skew_ms);
        if (s->has_span) CHECK_EQ_INT(c.span_s, s->span_s);
        CHECK_EQ_INT(c.keeping, s->kept);
        CHECK_EQ_INT(wrote, s->anchor_written);
        CHECK_EQ_INT(floor, !s->kept);
        const int newest = clock_rec_newest(slots);
        if (s->kept) {                                         /* the record holds the time and the zone */
            CHECK(newest >= 0);
            if (newest >= 0) {
                CHECK(slots[newest].anchor_unix_us == (uint64_t)s->set_ms * 1000u);
                CHECK(slots[newest].set_ms == (uint64_t)s->set_ms);
                CHECK_STR(slots[newest].tz, s->tz);
                CHECK_EQ_INT((slots[newest].flags & CLOCK_FLAG_HAS_SKEW) != 0, s->has_skew);
            }
        } else {
            CHECK_EQ_INT(newest, -1);                          /* both slots invalid */
            CHECK_STR(clock_why_name(c.why), "not_kept");
        }
        check_info(&c, s);
        if (i == 2) check_info_vector(&c, "clock_info_rsp_synced");
        lp += 136000;
    }
}

static void test_time_set_before_the_floor_then_restart_shows_dashes(void)
{
    clock_record_t slots[2];
    memset(slots, 0, sizeof slots);
    clock_core_t c;
    clock_core_init(&c);
    CHECK(!clock_core_time_set(&c, 0, false, 1794500000000000LL, "UTC0"));
    CHECK(clock_core_anchor(&c, slots, 1794500000000000LL, 5000, NULL, NULL));
    CHECK(clock_core_time_set(&c, 1794500060000000LL, true, 1735689600000000LL, "LOC+0:00"));
    clock_rec_invalidate(slots);
    CHECK(!clock_core_anchor(&c, slots, 1735689600000000LL, 6000, NULL, NULL));   /* never before the floor */
    const clock_restore_t r = clock_restore_decide(0x0C, slots, 7000, CLOCK_FIX_CAL_136K);
    CHECK_STR(clock_why_name(r.why), "no_record");
}

static void test_forget_stops_anchoring_until_the_next_time_set(void)
{
    clock_record_t slots[2];
    memset(slots, 0, sizeof slots);
    clock_core_t c;
    clock_core_init(&c);
    clock_core_time_set(&c, 0, false, 1794500000000000LL, "MST7MDT,M3.2.0,M11.1.0");
    CHECK(clock_core_anchor(&c, slots, 1794500000000000LL, 5000, NULL, NULL));
    clock_core_forget(&c, slots);
    CHECK_EQ_INT(clock_rec_newest(slots), -1);
    CHECK_EQ_INT(c.state, CLOCK_SYNCED);                      /* this boot still knows the time */
    CHECK(!clock_core_anchor(&c, slots, 1794500001000000LL, 141000, NULL, NULL));
    CHECK_STR(clock_why_name(clock_restore_decide(0x0C, slots, 200000, CLOCK_FIX_CAL_136K).why), "no_record");
    clock_core_time_set(&c, 1794500002000000LL, true, 1794500002000000LL, "MST7MDT,M3.2.0,M11.1.0");
    CHECK(clock_core_anchor(&c, slots, 1794500002000000LL, 277000, NULL, NULL));
    CHECK(clock_rec_newest(slots) >= 0);
}

/* ------------------------------------------------------------------------------------------------ anchors */
static clock_record_t s_snapshot[2];
static void snapshot(void *arg) { memcpy(s_snapshot, arg, sizeof s_snapshot); }

static void test_anchors_alternate_with_seq_plus_one(void)
{
    clock_record_t slots[2];
    memset(slots, 0x5C, sizeof slots);
    clock_core_t c;
    clock_core_init(&c);
    const int64_t t0 = 1794500000000000LL;
    const uint64_t lp0 = 2448000000ull;
    clock_core_time_set(&c, 0, false, t0, "CET-1CEST,M3.5.0,M10.5.0/3");
    int last = -1;
    uint32_t seq = 0;
    for (int i = 0; i < 12; i++) {                            /* one write per second (the fake clock and counter) */
        CHECK(clock_core_anchor(&c, slots, t0 + (int64_t)i * 1000000, lp0 + (uint64_t)i * 136000, NULL, NULL));
        const int n = clock_rec_newest(slots);
        CHECK(n >= 0);
        if (n < 0) return;
        if (i > 0) {
            CHECK_EQ_INT(n, 1 - last);                        /* alternating slots */
            CHECK_EQ_INT(slots[n].seq, seq + 1);              /* seq + 1 each */
            CHECK(clock_rec_valid(&slots[1 - n]));            /* the other slot, one second older, stays valid */
            CHECK(slots[1 - n].anchor_unix_us + 1000000u == slots[n].anchor_unix_us);
        }
        CHECK(slots[n].anchor_unix_us == (uint64_t)(t0 + (int64_t)i * 1000000));
        CHECK(slots[n].anchor_lp == lp0 + (uint64_t)i * 136000);
        last = n;
        seq = slots[n].seq;
    }
    CHECK_EQ_INT(c.writes, 12);
}

static void test_interrupted_write_leaves_the_other_slot_restorable(void)
{
    clock_record_t slots[2];
    memset(slots, 0, sizeof slots);
    clock_core_t c;
    clock_core_init(&c);
    const int64_t t0 = 1794500000000000LL;
    const uint64_t lp0 = 2448000000ull;
    clock_core_time_set(&c, 0, false, t0, "MST7MDT,M3.2.0,M11.1.0");
    CHECK(clock_core_anchor(&c, slots, t0, lp0, NULL, NULL));
    CHECK(clock_core_anchor(&c, slots, t0 + 1000000, lp0 + 136000, NULL, NULL));
    const int complete = clock_rec_newest(slots);
    CHECK(complete >= 0);
    if (complete < 0) return;
    /* the next write stops between its fields and its CRC (a reset there): what RTC memory holds then */
    CHECK(clock_core_anchor(&c, slots, t0 + 2000000, lp0 + 272000, snapshot, slots));
    CHECK(!clock_rec_valid(&s_snapshot[1 - complete]));       /* the half-written slot fails its CRC */
    CHECK_EQ_INT(clock_rec_newest(s_snapshot), complete);
    const uint64_t lp_now = lp0 + 136000 + 204000;            /* 1.5 s after the complete anchor */
    const clock_restore_t r = clock_restore_decide(0x0C, s_snapshot, lp_now, CLOCK_FIX_CAL_136K);
    CHECK_STR(clock_why_name(r.why), "kept");
    CHECK_EQ_INT(r.slot, complete);
    CHECK(r.gap_ms == 1500);
    CHECK(r.unix_us == (uint64_t)(t0 + 1000000) + 1500000u);
}

TT_SUITE(run_clock_core_tests, 1000)
{
    RUN(test_record_layout_is_the_contract);
    RUN(test_record_examples_parse_and_reseal);
    RUN(test_record_examples_invalid_for_their_reason);
    RUN(test_seq_order_wraps);
    RUN(test_restore_cases);
    RUN(test_gap_product_is_exact);
    RUN(test_time_set_steps);
    RUN(test_time_set_before_the_floor_then_restart_shows_dashes);
    RUN(test_forget_stops_anchoring_until_the_next_time_set);
    RUN(test_anchors_alternate_with_seq_plus_one);
    RUN(test_interrupted_write_leaves_the_other_slot_restorable);
}
