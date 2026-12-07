/*
 * What each position of the Stats screen shows (stats_core.c; design/screens/keyboard/stats.md "Data shown and its
 * source", "States"; design/components/keyboard/stat.md, bar.md): the seven cards with the reference's sample values,
 * absent values and parts of notes, stale samples, nothing received yet, the value formats and the bar rules.
 */
#include <string.h>
#include "tiny_test.h"
#include "stats_core.h"

#define DASH "\xE2\x80\x94"
#define DEG "\xC2\xB0"

/* the sample the emulator tests send (tests/test_m80fw_ui.py STATS_SAMPLE) plus the GPU keys */
static m80_stats_t sample(void)
{
    m80_stats_t s;
    memset(&s, 0, sizeof s);
    s.present = M80_STAT_CPU | M80_STAT_CPU_MHZ | M80_STAT_CPU_TEMP | M80_STAT_GPU | M80_STAT_MEM_USED |
                M80_STAT_MEM_TOTAL | M80_STAT_NET_UP | M80_STAT_NET_DOWN;
    s.cpu = 123;
    s.cpu_mhz = 3200;
    s.cpu_temp = 455;
    s.gpu = 310;
    s.mem_used = 8123;
    s.mem_total = 32768;
    s.net_up = 1024;
    s.net_down = 1048576;
    return s;
}

static void test_cards_with_values(void)
{
    m80_stats_t s = sample();
    stats_card_t c;
    stats_card_make(STATS_CPU, &s, 1, 0, 3000, &c);
    CHECK_STR(c.label, "CPU");
    CHECK_EQ_INT(c.hue, 6); /* blue */
    CHECK_EQ_INT(c.look, STATS_LOOK_LIVE);
    CHECK_STR(c.value, "12");
    CHECK_STR(c.unit, "%");
    CHECK_STR(c.note, "3.20 GHZ \xC2\xB7 46" DEG "C");
    CHECK(c.has_bar && !c.warn);
    CHECK_EQ_INT(stats_bar_lit(c.num, c.den, 24), 3); /* 12.3 % lights 3 */

    stats_card_make(STATS_GPU, &s, 1, 0, 3000, &c);
    CHECK_STR(c.label, "GPU ACTIVE");
    CHECK_EQ_INT(c.hue, 7); /* purple */
    CHECK_STR(c.value, "31");
    CHECK_STR(c.unit, "%");
    CHECK_STR(c.note, "TEMP " DASH); /* gpu_temp not reported */
    CHECK_EQ_INT(stats_bar_lit(c.num, c.den, 24), 7);
    s.present |= M80_STAT_GPU_TEMP;
    s.gpu_temp = 520;
    stats_card_make(STATS_GPU, &s, 1, 0, 3000, &c);
    CHECK_STR(c.note, "TEMP 52" DEG "C");

    stats_card_make(STATS_MEM, &s, 1, 0, 3000, &c);
    CHECK_STR(c.label, "MEMORY");
    CHECK_EQ_INT(c.hue, 4); /* green */
    CHECK_STR(c.value, "7.9");
    CHECK_STR(c.unit, "GB");
    CHECK_STR(c.note, "OF 32 GB");
    CHECK_EQ_INT(stats_bar_lit(c.num, c.den, 24), 6); /* 7.9 of 32 GB lights 6 */

    stats_card_make(STATS_NET, &s, 1, 0, 3000, &c);
    CHECK_STR(c.label, "NETWORK");
    CHECK_EQ_INT(c.hue, 2); /* orange */
    CHECK(!c.has_bar);
    CHECK_STR(c.note, "");
    CHECK(!c.up.absent && !c.down.absent);
    CHECK_STR(c.up.value, "1.0");
    CHECK_STR(c.up.unit, "KB/s");
    CHECK_STR(c.down.value, "1.0");
    CHECK_STR(c.down.unit, "MB/s");

    stats_card_make(STATS_CPU_TEMP, &s, 1, 0, 3000, &c);
    CHECK_STR(c.label, "CPU TEMP");
    CHECK_EQ_INT(c.hue, 1); /* red */
    CHECK_STR(c.value, "46");
    CHECK_STR(c.unit, DEG "C");
    CHECK_STR(c.note, "");
    CHECK_EQ_INT(stats_bar_lit(c.num, c.den, 24), 11); /* 45.5 / 100 x 24 = 10.92 */

    s.present |= M80_STAT_GPU_MEM_USED | M80_STAT_GPU_MEM_TOTAL;
    s.gpu_mem_used = 3174; /* 3.1 GB */
    s.gpu_mem_total = 8192;
    stats_card_make(STATS_GPU_MEM, &s, 1, 0, 3000, &c);
    CHECK_STR(c.label, "GPU MEMORY");
    CHECK_EQ_INT(c.hue, 7);
    CHECK_STR(c.value, "3.1");
    CHECK_STR(c.unit, "GB");
    CHECK_STR(c.note, "OF 8 GB");
    CHECK_EQ_INT(stats_bar_lit(c.num, c.den, 24), 9);

    stats_card_make(STATS_GPU_TEMP, &s, 1, 0, 3000, &c);
    CHECK_STR(c.label, "GPU TEMP");
    CHECK_EQ_INT(c.hue, 1);
    CHECK_STR(c.value, "52");
    CHECK_STR(c.unit, DEG "C");
    CHECK_EQ_INT(stats_bar_lit(c.num, c.den, 24), 12);
}

static void check_absent(const stats_card_t *c)
{
    CHECK_EQ_INT(c->look, STATS_LOOK_ABSENT);
    CHECK_STR(c->value, DASH);
    CHECK_STR(c->unit, "");
    CHECK_STR(c->note, "NOT AVAILABLE");
    CHECK(!c->warn);
    CHECK_EQ_INT(stats_bar_lit(c->num, c->den, 24), 0); /* track only */
}

static void test_absent_values_and_parts(void)
{
    m80_stats_t s = sample();
    stats_card_t c;
    /* the three new cards on a computer without the sensors or the GPU: the normal look */
    stats_card_make(STATS_GPU_MEM, &s, 1, 0, 3000, &c);
    check_absent(&c);
    stats_card_make(STATS_GPU_TEMP, &s, 1, 0, 3000, &c);
    check_absent(&c);
    s.present &= ~(uint32_t)(M80_STAT_CPU_TEMP | M80_STAT_GPU | M80_STAT_CPU_MHZ);
    stats_card_make(STATS_CPU_TEMP, &s, 1, 0, 3000, &c);
    check_absent(&c);
    stats_card_make(STATS_GPU, &s, 1, 0, 3000, &c); /* stats-absent: the GPU not reported */
    check_absent(&c);
    stats_card_make(STATS_CPU, &s, 1, 0, 3000, &c); /* a part of the note absent reads "—" */
    CHECK_EQ_INT(c.look, STATS_LOOK_LIVE);
    CHECK_STR(c.note, DASH " \xC2\xB7 " DASH);
    s.present |= M80_STAT_CPU_MHZ;
    stats_card_make(STATS_CPU, &s, 1, 0, 3000, &c);
    CHECK_STR(c.note, "3.20 GHZ \xC2\xB7 " DASH);
    /* memory without its total: "OF — GB", the bar shows only its track */
    s.present &= ~(uint32_t)M80_STAT_MEM_TOTAL;
    stats_card_make(STATS_MEM, &s, 1, 0, 3000, &c);
    CHECK_EQ_INT(c.look, STATS_LOOK_LIVE);
    CHECK_STR(c.value, "7.9");
    CHECK_STR(c.note, "OF " DASH " GB");
    CHECK_EQ_INT(stats_bar_lit(c.num, c.den, 24), 0);
    s.present &= ~(uint32_t)M80_STAT_MEM_USED;
    stats_card_make(STATS_MEM, &s, 1, 0, 3000, &c);
    check_absent(&c);
    /* network: one value missing shows "—" without a unit; both missing, the card is absent */
    s.present &= ~(uint32_t)M80_STAT_NET_UP;
    stats_card_make(STATS_NET, &s, 1, 0, 3000, &c);
    CHECK_EQ_INT(c.look, STATS_LOOK_LIVE);
    CHECK(c.up.absent && !c.down.absent);
    CHECK_STR(c.up.value, DASH);
    CHECK_STR(c.up.unit, "");
    CHECK_STR(c.note, "");
    s.present &= ~(uint32_t)M80_STAT_NET_DOWN;
    stats_card_make(STATS_NET, &s, 1, 0, 3000, &c);
    CHECK_EQ_INT(c.look, STATS_LOOK_ABSENT);
    CHECK_STR(c.note, "NOT AVAILABLE");
    CHECK(c.up.absent && c.down.absent);
    /* nothing received yet: every card absent */
    m80_stats_t full = sample();
    for (int id = 0; id < STATS_ID_COUNT; id++) {
        stats_card_make(id, &full, 0, 99999, 3000, &c);
        CHECK_EQ_INT(c.look, STATS_LOOK_ABSENT);
        CHECK_STR(c.note, "NOT AVAILABLE");
    }
}

static void test_stale(void)
{
    m80_stats_t s = sample();
    stats_card_t c;
    stats_card_make(STATS_CPU, &s, 7, 2999, 3000, &c);
    CHECK_EQ_INT(c.look, STATS_LOOK_LIVE);
    stats_card_make(STATS_CPU, &s, 7, 3000, 3000, &c); /* 3 x the interval without an update */
    CHECK_EQ_INT(c.look, STATS_LOOK_STALE);
    CHECK(c.warn);
    CHECK_STR(c.note, "NO DATA 3 S");
    CHECK_STR(c.value, "12"); /* the last value */
    CHECK_EQ_INT(stats_bar_lit(c.num, c.den, 24), 3); /* the bar keeps its lit count */
    stats_card_make(STATS_NET, &s, 7, 12400, 3000, &c);
    CHECK_EQ_INT(c.look, STATS_LOOK_STALE);
    CHECK_STR(c.note, "NO DATA 12 S");
    CHECK_STR(c.up.value, "1.0");
    stats_card_make(STATS_MEM, &s, 7, 5999, 6000, &c); /* 2 s cadence: 6 s */
    CHECK_EQ_INT(c.look, STATS_LOOK_LIVE);
    /* an absent value stays absent in a stale sample */
    stats_card_make(STATS_GPU_TEMP, &s, 7, 20000, 3000, &c);
    check_absent(&c);
}

static void test_value_formats(void)
{
    char b[16], u[16];
    stats_fmt_pct(b, sizeof b, 0); CHECK_STR(b, "0");
    stats_fmt_pct(b, sizeof b, 124); CHECK_STR(b, "12");
    stats_fmt_pct(b, sizeof b, 125); CHECK_STR(b, "13");
    stats_fmt_pct(b, sizeof b, 1000); CHECK_STR(b, "100");
    stats_fmt_pct(b, sizeof b, 5000); CHECK_STR(b, "100");
    stats_fmt_temp(b, sizeof b, 450); CHECK_STR(b, "45");
    stats_fmt_temp(b, sizeof b, 455); CHECK_STR(b, "46");
    stats_fmt_temp(b, sizeof b, -55); CHECK_STR(b, "-6");
    stats_fmt_temp(b, sizeof b, -54); CHECK_STR(b, "-5");
    stats_fmt_ghz(b, sizeof b, 3200); CHECK_STR(b, "3.20");
    stats_fmt_ghz(b, sizeof b, 800); CHECK_STR(b, "0.80");
    stats_fmt_ghz(b, sizeof b, 4995); CHECK_STR(b, "5.00");
    stats_fmt_gb(b, sizeof b, 8123); CHECK_STR(b, "7.9");
    stats_fmt_gb(b, sizeof b, 0); CHECK_STR(b, "0.0");
    stats_fmt_gb(b, sizeof b, 32256); CHECK_STR(b, "31.5");
    stats_fmt_gb(b, sizeof b, 102348); CHECK_STR(b, "99.9");
    stats_fmt_gb(b, sizeof b, 102349); CHECK_STR(b, "100"); /* 99.95 GB */
    stats_fmt_gb(b, sizeof b, 131072); CHECK_STR(b, "128");
    stats_fmt_gb_total(b, sizeof b, 32768); CHECK_STR(b, "32");
    stats_fmt_gb_total(b, sizeof b, 8192); CHECK_STR(b, "8");
    stats_fmt_gb_total(b, sizeof b, 7680); CHECK_STR(b, "7.5");
    stats_fmt_gb_total(b, sizeof b, 16282); CHECK_STR(b, "16"); /* 15.9 GB */
    stats_fmt_gb_total(b, sizeof b, 512); CHECK_STR(b, "0.5");
    /* network: the unit changes to keep 4 characters */
    struct { uint64_t v; const char *val, *unit; } R[] = {
        {0, "0", "B/s"}, {512, "512", "B/s"}, {1023, "1023", "B/s"}, {1024, "1.0", "KB/s"},
        {1048575, "1.0", "MB/s"}, {1048576, "1.0", "MB/s"}, {12900000, "12.3", "MB/s"}, {104805172, "100", "MB/s"},
        {1072693248, "1023", "MB/s"}, {1073741824, "1.0", "GB/s"}, {UINT64_MAX, "9999", "TB/s"},
    };
    for (size_t i = 0; i < sizeof R / sizeof R[0]; i++) {
        stats_fmt_rate(b, sizeof b, u, sizeof u, R[i].v);
        CHECK_STR(b, R[i].val);
        CHECK_STR(u, R[i].unit);
        CHECK(strlen(b) <= 4);
    }
}

static void test_bar_rules(void)
{
    /* bar.md: 12 % lights 3; 31 % lights 7; 7.9 of 32 GB lights 6; 1:42 of 3:58 lights 10; 70 % lights 17 */
    CHECK_EQ_INT(stats_bar_lit(12, 100, 24), 3);
    CHECK_EQ_INT(stats_bar_lit(31, 100, 24), 7);
    CHECK_EQ_INT(stats_bar_lit(79, 320, 24), 6);
    CHECK_EQ_INT(stats_bar_lit(102, 238, 24), 10);
    CHECK_EQ_INT(stats_bar_lit(70, 100, 24), 17);
    CHECK_EQ_INT(stats_bar_lit(0, 100, 24), 0);
    CHECK_EQ_INT(stats_bar_lit(1, 1000, 24), 1);    /* f > 0: at least one */
    CHECK_EQ_INT(stats_bar_lit(999, 1000, 24), 23); /* f < 1: at most n - 1 */
    CHECK_EQ_INT(stats_bar_lit(1000, 1000, 24), 24);
    CHECK_EQ_INT(stats_bar_lit(5, 0, 24), 0);
    CHECK_EQ_INT(stats_bar_lit(1, 48, 24), 1);      /* exactly half a segment: halves up */
    /* segments: 14 or 15 px for 448 and 416, the last ends exactly at w, gaps of 4 */
    const int widths[] = {448, 416};
    for (int wi = 0; wi < 2; wi++) {
        int prev_end = -4;
        for (int k = 0; k < 24; k++) {
            int x0, x1;
            stats_bar_segment(k, 24, widths[wi], &x0, &x1);
            CHECK(x1 - x0 == 14 || x1 - x0 == 15 || (widths[wi] == 416 && x1 - x0 == 13));
            CHECK_EQ_INT(x0 - prev_end, 4);
            prev_end = x1;
        }
        CHECK_EQ_INT(prev_end, widths[wi]);
    }
    /* solid fill: round(f x w), at least the height when f > 0 */
    CHECK_EQ_INT(stats_bar_fill(0, 100, 416, 8), 0);
    CHECK_EQ_INT(stats_bar_fill(1, 1000, 416, 8), 8);
    CHECK_EQ_INT(stats_bar_fill(123, 1000, 416, 8), 51);
    CHECK_EQ_INT(stats_bar_fill(1000, 1000, 448, 8), 448);
    CHECK_EQ_INT(stats_bar_fill(10, 0, 448, 8), 0);
}

TT_SUITE(run_stats_card_tests, 1000)
{
    RUN(test_cards_with_values);
    RUN(test_absent_values_and_parts);
    RUN(test_stale);
    RUN(test_value_formats);
    RUN(test_bar_rules);
}
