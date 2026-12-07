/* Screen protection, portable part (protect_core.h): pixel-shift orbit, static watchdog, ambient walk. */
#include <stdlib.h>
#include "tiny_test.h"
#include "protect_core.h"

static int iabs(int x) { return x < 0 ? -x : x; }

#define PROTECT_WD_SAMPLE_PERIOD_MS 2000u /* as protect_ui.c samples (PROTECT_WD_SAMPLE_MS, protect.h) */

/* +-3 px, one pixel per step, every point of the 7x7 square visited, closed loop */
static void test_protect_orbit(void)
{
    bool seen[7][7] = { { false } };
    int px, py;
    protect_orbit(0, &px, &py);
    CHECK(px == 0 && py == 0);
    for (uint32_t i = 1; i <= 3 * PROTECT_ORBIT_LEN; i++) {
        int x, y;
        protect_orbit(i, &x, &y);
        CHECK(iabs(x) <= PROTECT_SHIFT_MAX && iabs(y) <= PROTECT_SHIFT_MAX);
        CHECK_EQ_INT(iabs(x - px) + iabs(y - py), 1);         /* one pixel, one axis */
        seen[y + 3][x + 3] = true;
        px = x;
        py = y;
    }
    for (int y = 0; y < 7; y++)
        for (int x = 0; x < 7; x++) CHECK(seen[y][x]);
    int a, b, c, d;
    protect_orbit(5, &a, &b);
    protect_orbit(5 + PROTECT_ORBIT_LEN, &c, &d);
    CHECK(a == c && b == d);
    /* time: one step per PROTECT_SHIFT_STEP_MS */
    protect_shift_at(PROTECT_SHIFT_STEP_MS - 1, &a, &b);
    CHECK(a == 0 && b == 0);
    protect_shift_at(PROTECT_SHIFT_STEP_MS, &a, &b);
    protect_orbit(1, &c, &d);
    CHECK(a == c && b == d);
}

static uint8_t frame[PROTECT_WD_N];

static void paint(uint8_t base) { memset(frame, base, sizeof frame); }

static void test_protect_watchdog_fires_on_static_frame(void)
{
    static protect_wd_t wd;
    protect_wd_init(&wd, 60000, 0);
    paint(30);
    uint64_t t = 0;
    for (; t < 58000; t += 2000) CHECK(!protect_wd_feed(&wd, frame, true, t));
    /* small changes (a clock digit: < 10 % of the samples) keep it "nearly unchanged" */
    for (int i = 0; i < PROTECT_WD_N / 20; i++) frame[i] = 220;
    CHECK(!protect_wd_feed(&wd, frame, true, t));
    t += 2000;
    CHECK(protect_wd_feed(&wd, frame, true, t));              /* 60 s: fires ... */
    CHECK(wd.fired);
    for (int k = 0; k < 10; k++) CHECK(!protect_wd_feed(&wd, frame, true, t += 2000)); /* ... once */
}

static void test_protect_watchdog_resets(void)
{
    static protect_wd_t wd;
    protect_wd_init(&wd, 60000, 0);
    paint(30);
    uint64_t t = 0;
    for (; t < 50000; t += 2000) protect_wd_feed(&wd, frame, true, t);
    /* a real change (>= 10 % of the samples): a new spell starts */
    for (int i = 0; i < PROTECT_WD_N / 5; i++) frame[i] = 250;
    CHECK(!protect_wd_feed(&wd, frame, true, t));
    CHECK(wd.last_permille >= PROTECT_WD_CHANGE_PERMILLE);
    CHECK_EQ_INT(wd.static_since_ms, t);
    const uint64_t spell = t;
    for (t += 2000; t < spell + 60000; t += 2000) CHECK(!protect_wd_feed(&wd, frame, true, t));
    CHECK(protect_wd_feed(&wd, frame, true, t));
    /* not lit (dim, off, ambient): the spell restarts */
    protect_wd_reset(&wd, t);
    CHECK(!protect_wd_feed(&wd, frame, false, t + 100000));
    CHECK(!protect_wd_feed(&wd, frame, true, t + 100000 + 2000));
    CHECK(!protect_wd_feed(&wd, frame, true, t + 100000 + 50000));
    /* touch: likewise */
    protect_wd_reset(&wd, t + 160000);
    CHECK(!protect_wd_feed(&wd, frame, true, t + 200000));
    CHECK(protect_wd_feed(&wd, frame, true, t + 220000));
}

/* a pixel-shift step changes many samples at once; a rebase keeps the spell going */
static void test_protect_watchdog_rebase(void)
{
    static protect_wd_t wd;
    protect_wd_init(&wd, 60000, 0);
    for (int i = 0; i < PROTECT_WD_N; i++) frame[i] = (uint8_t)(i & 1 ? 200 : 20);   /* fine detail */
    protect_wd_feed(&wd, frame, true, 0);
    for (int i = 0; i < PROTECT_WD_N; i++) frame[i] = (uint8_t)(i & 1 ? 20 : 200);   /* moved by one sample */
    protect_wd_rebase(&wd, frame);
    CHECK(!protect_wd_feed(&wd, frame, true, 30000));
    CHECK(protect_wd_feed(&wd, frame, true, 60000));          /* the shift did not count as a change */
}

static void test_protect_sample(void)
{
    static uint16_t fb[480 * 480];
    static uint8_t luma[PROTECT_WD_N];
    for (int i = 0; i < 480 * 480; i++) fb[i] = 0xFFFF;
    protect_wd_sample_rgb565(fb, 480, 480, 480, luma);
    for (int i = 0; i < PROTECT_WD_N; i++) CHECK_EQ_INT(luma[i], 255);
    fb[8 * 480 + 8] = 0x0000;                                 /* the first cell's centre (16 px cells) */
    fb[(480 - 8) * 480 + (480 - 8)] = 0xF800;                 /* the last one: pure red */
    protect_wd_sample_rgb565(fb, 480, 480, 480, luma);
    CHECK_EQ_INT(luma[0], 0);
    CHECK_EQ_INT(luma[PROTECT_WD_N - 1], 2 * 255 / 8);
    CHECK_EQ_INT(luma[1], 255);
}

/* the ambient clock stays on screen, moves every step and wanders over the whole free area */
static void test_protect_ambient_walk(void)
{
    const int w = 130, h = 56, sw = 480, sh = 480;
    int minx = sw, maxx = 0, miny = sh, maxy = 0, px = -1, py = -1;
    for (uint32_t k = 0; k < 2000; k++) {
        int x, y;
        protect_ambient_pos(k, w, h, sw, sh, &x, &y);
        CHECK(x >= 0 && y >= 0 && x + w <= sw && y + h <= sh);
        CHECK(x != px || y != py);
        px = x;
        py = y;
        if (x < minx) minx = x;
        if (x > maxx) maxx = x;
        if (y < miny) miny = y;
        if (y > maxy) maxy = y;
    }
    CHECK(minx < 20 && maxx > sw - w - 20 && miny < 20 && maxy > sh - h - 20);
    int x0, y0;
    protect_ambient_pos(0, w, h, sw, sh, &x0, &y0);
    CHECK(iabs(x0 - (sw - w) / 2) < 40 && iabs(y0 - (sh - h) / 2) < 40); /* starts near the centre */
}

/* Property (DESIGN-sleep.md "Display protection" tests): for any sequence of frames sampled every 2 s -- small
 * changes in one corner (a clock), real changes, pixel-shift moves (rebased), periods not lit, touches -- a frame
 * never stays nearly unchanged while lit for static_limit without the watchdog firing, and it never fires more than
 * one sample period early (a spell after a touch or a dark period counts from then, not from the next sample). */
static void test_protect_watchdog_property(void)
{
    static protect_wd_t wd;
    static uint8_t cur[PROTECT_WD_N], moved[PROTECT_WD_N];
    unsigned seed = 0xA11CE5u;
    for (int run = 0; run < 200; run++) {
        const uint32_t limit = 60000u + (tt_rand(&seed) % 600) * 1000u;
        uint64_t t = 1000;
        protect_wd_init(&wd, limit, t);
        for (int i = 0; i < PROTECT_WD_N; i++) cur[i] = (uint8_t)(tt_rand(&seed) & 0xFF);
        uint64_t spell = t;              /* oracle: start of the current static spell */
        bool fired = false;
        for (int step = 0; step < 1500; step++) {
            t += 2000;
            const unsigned r = tt_rand(&seed) % 1000;
            bool lit = true;
            if (r < 3) {                                     /* a real change: most of the screen */
                for (int i = 0; i < PROTECT_WD_N; i++)
                    if (tt_rand(&seed) % 4) cur[i] = (uint8_t)(cur[i] + 64 + tt_rand(&seed) % 128);
                spell = t;
                fired = false;
            } else if (r < 40) {                             /* the clock ticks: a few samples in one corner */
                for (int i = 0; i < 40; i++) cur[(i / 8) * PROTECT_WD_GRID + i % 8] = (uint8_t)(tt_rand(&seed) & 0xFF);
            } else if (r < 45) {                             /* pixel shift: every sample moves, then rebase */
                for (int i = 0; i < PROTECT_WD_N; i++) moved[i] = cur[(i + 1) % PROTECT_WD_N];
                memcpy(cur, moved, sizeof cur);
                protect_wd_rebase(&wd, cur);
                continue;
            } else if (r < 50) {                             /* a touch */
                protect_wd_reset(&wd, t);
                spell = t;
                fired = false;
                continue;
            } else if (r < 60) {
                lit = false;                                 /* dim / off / ambient */
            }
            if (!lit) {
                spell = t;                                   /* the spell restarts while not lit */
                fired = false;
            }
            const bool f = protect_wd_feed(&wd, cur, lit, t);
            if (f) {
                CHECK(lit && !fired && t - spell + PROTECT_WD_SAMPLE_PERIOD_MS >= limit); /* not early, not twice */
                fired = true;
            }
            if (lit && t - spell >= limit) CHECK(fired);     /* never late (sampled every 2 s) */
        }
    }
}

TT_SUITE(run_protect_tests, 1000)
{
    RUN(test_protect_orbit);
    RUN(test_protect_watchdog_fires_on_static_frame);
    RUN(test_protect_watchdog_resets);
    RUN(test_protect_watchdog_rebase);
    RUN(test_protect_sample);
    RUN(test_protect_ambient_walk);
    RUN(test_protect_watchdog_property);
}
