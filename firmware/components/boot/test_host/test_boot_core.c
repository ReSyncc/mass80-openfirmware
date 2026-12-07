/* The start-up screen's portable core (boot_core.c, boot_stages.c): the fill rule, the ring's geometry, the stored
 * theme's fallback, the stage registry and its signals, and the view over time -- pulse, slow stage, long wait,
 * minimum time on screen, hold, cut, restart. The LVGL side is covered by the emulator (tests/test_m80fw_boot*.py). */
#include <math.h>
#include "tiny_test.h"
#include "boot_core.h"

/* ------------------------------------------------------------------------------------------------ fixtures */
static boot_core_state_t s_saved;
static bool s_swapped;

/* An empty registry (the real one, with the built-in stages, is put back by end()). */
static void begin(void)
{
    memset(&s_saved, 0, sizeof s_saved);
    boot_core_swap_state(&s_saved);
    s_swapped = true;
}

static void end(void)
{
    if (s_swapped) boot_core_swap_state(&s_saved);
    s_swapped = false;
}

#define MAX_FAKE 12
static boot_stage_t s_fake[MAX_FAKE];
static char s_ids[MAX_FAKE][8];
static char s_names[MAX_FAKE][16];

/* n stages "s0".."s<n-1>", orders 10, 20, ... registered last first. */
static void stages(int n)
{
    memset(s_fake, 0, sizeof s_fake);
    for (int i = n - 1; i >= 0; i--) {
        snprintf(s_ids[i], sizeof s_ids[i], "s%d", i);
        snprintf(s_names[i], sizeof s_names[i], "STAGE %d", i);
        s_fake[i].id = s_ids[i];
        s_fake[i].name = s_names[i];
        s_fake[i].order = 10 * (i + 1);
        boot_stage_register(&s_fake[i]);
    }
}

static boot_view_t view(uint32_t now)
{
    boot_view_t v;
    boot_core_view(now, &v);
    return v;
}

/* The stage line at `now` (a static copy: CHECK_STR keeps a pointer to it). */
static const char *line_at(uint32_t now)
{
    static boot_view_t v;
    boot_core_view(now, &v);
    return v.line;
}

static int count_seg(const boot_view_t *v, boot_seg_t k)
{
    int n = 0;
    for (int i = 0; i < BOOT_SEGMENTS; i++) n += v->seg[i] == k;
    return n;
}

/* ------------------------------------------------------------------------------------------------ fill rule */
static void test_fill_rule_every_s_and_k(void)
{
    for (unsigned S = 1; S <= 12; S++) {
        CHECK_EQ_INT(boot_fill(0, S), 0);
        unsigned prev = 0;
        for (unsigned k = 1; k <= S; k++) {
            const unsigned want = (unsigned)floor(12.0 * k / S + 0.5);        /* round, halves up */
            CHECK_EQ_INT(boot_fill(k, S), want);
            CHECK(want >= prev);                                               /* only ever from unlit to lit */
            prev = want;
        }
        CHECK_EQ_INT(boot_fill(S, S), 12);                                     /* the last stage lights them all */
    }
    /* the five standard stages: 2, 5, 7, 10, 12 (boot-ring.md) */
    static const int FIVE[] = {2, 5, 7, 10, 12};
    for (unsigned k = 1; k <= 5; k++) CHECK_EQ_INT(boot_fill(k, 5), FIVE[k - 1]);
    CHECK_EQ_INT(boot_fill(1, 8), 2);                                          /* 1.5: halves round up */
    CHECK_EQ_INT(boot_fill(3, 8), 5);                                          /* 4.5 */
    CHECK_EQ_INT(boot_fill(0, 0), 12);                                         /* no stage at all: done */
    CHECK_EQ_INT(boot_fill(7, 5), 12);
}

/* ------------------------------------------------------------------------------------------------ geometry */
static void test_segments_clockwise_from_the_top_left(void)
{
    /* boot-ring.md "Anatomy" */
    static const int XY[12][2] = {{164, 136}, {204, 136}, {244, 136}, {284, 136}, {284, 176}, {284, 216},
                                  {284, 256}, {244, 256}, {204, 256}, {164, 256}, {164, 216}, {164, 176}};
    for (int i = 0; i < 12; i++) {
        int x, y;
        boot_segment_xy(i, &x, &y);
        CHECK_EQ_INT(x, XY[i][0]);
        CHECK_EQ_INT(y, XY[i][1]);
    }
    CHECK_EQ_INT(BOOT_RING_X + UI_SIZE_BOOT_RING, 316);                        /* the ring box, centred on x 240 */
    CHECK_EQ_INT(BOOT_RING_Y + UI_SIZE_BOOT_RING, 288);
    CHECK_EQ_INT(3 * (UI_SIZE_BOOT_SEGMENT + UI_SIZE_BOOT_GAP) + UI_SIZE_BOOT_SEGMENT, UI_SIZE_BOOT_RING);
}

/* ------------------------------------------------------------------------------------------------ theme */
static void test_theme_stored_builtin_else_graphite(void)
{
    static const char *const IDS[] = {"graphite", "slate", "midnight", "ember", "paper"};
    for (int i = 0; i < 5; i++) CHECK_STR(boot_theme_pick(IDS[i])->id, IDS[i]);
    CHECK_STR(boot_theme_pick(NULL)->id, "graphite");                         /* nothing stored */
    CHECK_STR(boot_theme_pick("")->id, "graphite");
    CHECK_STR(boot_theme_pick("aurora")->id, "graphite");                     /* a user theme is never used */
    CHECK_STR(boot_theme_pick("Slate")->id, "graphite");                      /* ids are exact */
    CHECK_STR(boot_theme_pick("slate ")->id, "graphite");
    /* radius.badge of each theme's own radius set: graphite soft 6, slate round 8, paper soft 6 */
    CHECK_EQ_INT(boot_badge_radius(boot_theme_pick("graphite")), 6);
    CHECK_EQ_INT(boot_badge_radius(boot_theme_pick("slate")), 8);
    CHECK_EQ_INT(boot_badge_radius(boot_theme_pick("paper")), 6);
    ui_builtin_theme_t sharp = *boot_theme_pick("ember");
    sharp.switches[UI_SWITCH_RADIUS] = UI_RADIUS_SET_SHARP;
    CHECK_EQ_INT(boot_badge_radius(&sharp), 2);
    sharp.switches[UI_SWITCH_RADIUS] = 7;                                      /* unknown: the default set */
    CHECK_EQ_INT(boot_badge_radius(&sharp), UI_RADIUS_TABLE[UI_THEME_DEFAULT_RADIUS][UI_RADIUS_BADGE]);
}

/* ------------------------------------------------------------------------------------------------ registry */
static void test_builtin_stages(void)
{
    static const char *const ID[] = {"display", "storage", "settings", "profile", "screens"};
    static const char *const NAME[] = {"STARTING THE SCREEN", "READING THE CARD", "LOADING SETTINGS",
                                       "LOADING PROFILE", "DRAWING THE SCREENS"};
    CHECK_EQ_INT(boot_core_count(), 5);
    int i = 0;
    for (const boot_stage_t *s = boot_core_first(); s; s = s->next, i++) {
        CHECK_STR(s->id, ID[i]);
        CHECK_STR(s->name, NAME[i]);
        CHECK(strlen(s->name) <= BOOT_STAGE_NAME_MAX);
        CHECK(strlen(BOOT_LONG_PREFIX) + strlen(s->name) < BOOT_LINE_MAX);
        CHECK_EQ_INT(boot_core_index(s), i);
    }
    CHECK_EQ_INT(boot_core_check(NULL, NULL), 0);
    CHECK_STR(boot_core_find(BOOT_STAGE_PROFILE)->name, "LOADING PROFILE");
    CHECK(boot_core_find("wifi") == NULL);
}

static void test_registry_sorted_by_order_then_id(void)
{
    begin();
    static boot_stage_t a = {.id = "zeta", .order = 300, .name = "Z"};
    static boot_stage_t b = {.id = "alpha", .order = 300, .name = "A"};
    static boot_stage_t c = {.id = "first", .order = 50, .name = "F"};
    static boot_stage_t d = {.id = "last", .order = 900, .name = "L"};
    boot_stage_register(&a);
    boot_stage_register(&d);
    boot_stage_register(&b);
    boot_stage_register(&c);
    static const char *const WANT[] = {"first", "alpha", "zeta", "last"};
    int i = 0;
    for (const boot_stage_t *s = boot_core_first(); s; s = s->next) CHECK_STR(s->id, WANT[i++]);
    CHECK_EQ_INT(i, 4);
    end();
}

static void test_name_check(void)
{
    begin();
    static boot_stage_t ok = {.id = "ok", .order = 1, .name = "ABCDEFGHIJKLMNOPQRSTUVWXYZ1234"};      /* 30 */
    static boot_stage_t longer = {.id = "long", .order = 2, .name = "ABCDEFGHIJKLMNOPQRSTUVWXYZ12345"}; /* 31 */
    static boot_stage_t none = {.id = "none", .order = 3};
    boot_stage_register(&ok);
    boot_stage_register(&longer);
    boot_stage_register(&none);
    CHECK_EQ_INT(boot_core_check(NULL, NULL), 2);
    end();
}

/* ------------------------------------------------------------------------------------------------ signals */
static void test_start_completes_every_earlier_stage(void)
{
    begin();
    stages(5);
    uint32_t mask;
    CHECK(boot_core_start("s0", 100, &mask));
    CHECK_EQ_INT(mask, 0);
    CHECK_EQ_INT(boot_core_completed(), 0);
    CHECK(boot_core_start("s3", 200, &mask));                  /* s0, s1, s2 are over */
    CHECK_EQ_INT(mask, 0x7);
    CHECK_EQ_INT(boot_core_completed(), 3);
    CHECK(s_fake[1].started && s_fake[1].started_ms == 200 && s_fake[1].done_ms == 200); /* never signalled */
    CHECK_EQ_INT(s_fake[0].started_ms, 100);
    CHECK_EQ_INT(s_fake[3].started_ms, 200);
    CHECK(!s_fake[3].done);
    CHECK(!boot_core_start("nope", 300, &mask));                 /* unknown: ignored */
    CHECK_EQ_INT(mask, 0);
    CHECK(!boot_core_done(NULL, 300, NULL));
    CHECK_EQ_INT(boot_core_completed(), 3);
    CHECK(boot_core_done("s3", 400, &mask));
    CHECK_EQ_INT(mask, 0x8);
    CHECK(boot_core_start("s1", 500, &mask));                    /* going back changes nothing */
    CHECK_EQ_INT(mask, 0);
    CHECK_EQ_INT(boot_core_completed(), 4);
    CHECK_EQ_INT(boot_core_finish(600), 0x10);                   /* the end of start-up completes the rest */
    CHECK_EQ_INT(boot_core_completed(), 5);
    boot_times_t t;
    boot_core_times(&t);
    CHECK(t.finished && t.finished_ms == 600);
    end();
}

static void test_ring_shows_the_completed_prefix(void)
{
    begin();
    stages(5);
    boot_core_start("s0", 0, NULL);
    boot_core_shown(10);
    boot_core_lit(20);
    boot_view_t v = view(20);
    CHECK_EQ_INT(v.look, BOOT_LOOK_PROGRESS);
    CHECK_EQ_INT(v.lit, 0);
    CHECK_EQ_INT(v.waiting, 0);
    CHECK_EQ_INT(v.seg[0], BOOT_SEG_WAITING);                    /* boot-start: segment 1 waiting, in color.off */
    CHECK_EQ_INT(count_seg(&v, BOOT_SEG_UNLIT), 11);
    CHECK_STR(v.line, "");
    CHECK(v.version && !v.second_line && !v.wordmark_off && !v.handover);
    CHECK_STR(v.stage->id, "s0");
    boot_core_done("s2", 100, NULL);                             /* s2 done: s0 and s1 with it */
    v = view(100);
    CHECK_EQ_INT(v.lit, 7);
    boot_core_view(100, &v);
    CHECK_EQ_INT(count_seg(&v, BOOT_SEG_LIT), 7);
    CHECK_EQ_INT(v.waiting, 7);
    CHECK_STR(v.stage->id, "s3");
    end();

    begin();                                                      /* a later stage done first: nothing lights */
    stages(5);
    boot_core_lit(0);
    s_fake[3].done = true;                                        /* (as if signalled out of order) */
    CHECK_EQ_INT(view(10).lit, 0);
    boot_core_done("s0", 20, NULL);
    CHECK_EQ_INT(view(20).lit, 2);
    end();
}

static void test_fill_through_the_sequence_every_s(void)
{
    for (int S = 1; S <= 12; S++) {
        begin();
        stages(S);
        boot_core_lit(0);
        int prev = 0;
        for (int k = 1; k <= S; k++) {
            char id[8];
            snprintf(id, sizeof id, "s%d", k - 1);
            boot_core_done(id, (uint32_t)(10 * k), NULL);
            const boot_view_t v = view((uint32_t)(10 * k));
            const int want = boot_fill((unsigned)k, (unsigned)S);
            if (k < S) {
                CHECK_EQ_INT(v.look, BOOT_LOOK_PROGRESS);
                CHECK_EQ_INT(v.lit, want);
                CHECK_EQ_INT(count_seg(&v, BOOT_SEG_LIT), want);
                CHECK_EQ_INT(v.waiting, want < 12 ? want : -1);
                for (int i = 0; i < want; i++) CHECK_EQ_INT(v.seg[i], BOOT_SEG_LIT); /* 1..n, in order */
            } else {
                CHECK_EQ_INT(v.look, BOOT_LOOK_DONE);
                CHECK_EQ_INT(count_seg(&v, BOOT_SEG_LIT), 12);
                CHECK_EQ_INT(v.waiting, -1);
            }
            CHECK(want >= prev);
            prev = want;
        }
        end();
    }
}

/* ------------------------------------------------------------------------------------------------ timers */
static void test_pulse_every_500_ms_and_restarts_when_the_segment_moves(void)
{
    begin();
    stages(5);
    boot_core_start("s0", 0, NULL);
    boot_core_shown(1000);
    boot_core_lit(1010);
    CHECK_EQ_INT(view(1000).seg[0], BOOT_SEG_WAITING);
    CHECK_EQ_INT(view(1499).seg[0], BOOT_SEG_WAITING);
    CHECK_EQ_INT(view(1500).seg[0], BOOT_SEG_UNLIT);
    CHECK_EQ_INT(view(1999).seg[0], BOOT_SEG_UNLIT);
    CHECK_EQ_INT(view(2000).seg[0], BOOT_SEG_WAITING);
    CHECK_EQ_INT(view(2700).seg[0], BOOT_SEG_UNLIT);
    boot_core_start("s1", 2700, NULL);                           /* 2 lit; segment 3 waits, from color.off */
    boot_view_t v = view(2700);
    CHECK_EQ_INT(v.waiting, 2);
    CHECK_EQ_INT(v.seg[2], BOOT_SEG_WAITING);
    CHECK_EQ_INT(view(3199).seg[2], BOOT_SEG_WAITING);
    CHECK_EQ_INT(view(3200).seg[2], BOOT_SEG_UNLIT);
    CHECK_EQ_INT(view(3200).seg[1], BOOT_SEG_LIT);
    end();
}

static void test_stage_names_itself_after_3_s(void)
{
    begin();
    stages(5);
    boot_core_start("s0", 0, NULL);
    boot_core_shown(5);
    boot_core_lit(10);
    boot_core_start("s1", 100, NULL);
    CHECK_STR(line_at(100 + UI_MOTION_BOOT_STAGE_HINT_MS - 1), "");
    CHECK_STR(line_at(100 + UI_MOTION_BOOT_STAGE_HINT_MS), "STAGE 1");
    CHECK_STR(line_at(5000), "STAGE 1");
    CHECK_EQ_INT(view(5000).lit, 2);
    boot_core_done("s1", 5000, NULL);                            /* the line goes when the stage completes */
    CHECK_STR(line_at(5000), "");
    /* s2 never signalled: it runs from the end of s1 */
    CHECK_STR(line_at(5000 + UI_MOTION_BOOT_STAGE_HINT_MS - 1), "");
    CHECK_STR(line_at(5000 + UI_MOTION_BOOT_STAGE_HINT_MS), "STAGE 2");
    end();
}

static void test_long_wait_look_and_its_end(void)
{
    begin();
    stages(5);
    boot_core_start("s0", 0, NULL);
    boot_core_lit(1000);
    boot_core_start("s3", 1200, NULL);                           /* 7 lit, segment 8 waiting */
    const uint32_t enter = 1000 + UI_MOTION_BOOT_LONG_MS;
    boot_view_t v = view(enter - 1);
    CHECK_EQ_INT(v.look, BOOT_LOOK_PROGRESS);
    CHECK_STR(v.line, "STAGE 3");
    v = view(enter);
    CHECK_EQ_INT(v.look, BOOT_LOOK_LONG);
    CHECK_EQ_INT(count_seg(&v, BOOT_SEG_LIT), 0);                /* no accent anywhere */
    CHECK_EQ_INT(count_seg(&v, BOOT_SEG_WAITING), 0);
    CHECK_EQ_INT(count_seg(&v, BOOT_SEG_TRAVEL), 1);
    CHECK_EQ_INT(v.travel, 7);                                   /* from where the waiting segment was */
    CHECK_EQ_INT(v.waiting, -1);
    CHECK(v.wordmark_off && v.second_line && !v.version);
    CHECK_STR(v.line, "STILL STARTING: STAGE 3");
    CHECK_STR(v.stage->id, "s3");
    for (uint32_t step = 0; step < 30; step++) {                  /* one position clockwise every second, around */
        v = view(enter + step * UI_MOTION_BOOT_TRAVEL_MS + UI_MOTION_BOOT_TRAVEL_MS - 1);
        CHECK_EQ_INT(v.travel, (7 + step) % 12);
        CHECK_EQ_INT(v.seg[(7 + step) % 12], BOOT_SEG_TRAVEL);
    }
    /* the stage completes after all: the progress look with the real lit count, the version back */
    const uint32_t t = enter + 45000;
    boot_core_done("s3", t, NULL);
    v = view(t);
    CHECK_EQ_INT(v.look, BOOT_LOOK_PROGRESS);
    CHECK_EQ_INT(v.lit, 10);
    CHECK(v.version && !v.wordmark_off && !v.second_line);
    CHECK_STR(v.line, "");
    CHECK_EQ_INT(view(t + UI_MOTION_BOOT_STAGE_HINT_MS).line[0] != 0, 1);  /* the next stage can be slow too */
    CHECK_EQ_INT(view(t + UI_MOTION_BOOT_LONG_MS - 1).look, BOOT_LOOK_PROGRESS);
    CHECK_EQ_INT(view(t + UI_MOTION_BOOT_LONG_MS).look, BOOT_LOOK_LONG);   /* its own long wait, 20 s on */
    CHECK_EQ_INT(view(t + UI_MOTION_BOOT_LONG_MS).travel, 10);
    /* and the last stage ending in the long wait: the done look, then the cut */
    const uint32_t f = t + UI_MOTION_BOOT_LONG_MS + 5000;
    boot_core_finish(f);
    v = view(f);
    CHECK_EQ_INT(v.look, BOOT_LOOK_DONE);
    CHECK(!v.handover);
    CHECK(view(f + UI_MOTION_BOOT_HOLD_MS).handover);
    end();
}

static void test_no_long_wait_before_the_backlight(void)
{
    begin();
    stages(2);
    boot_core_start("s0", 0, NULL);
    CHECK_EQ_INT(view(60000).look, BOOT_LOOK_PROGRESS);          /* (nothing visible yet) */
    boot_core_lit(60000);
    CHECK_EQ_INT(view(60000 + UI_MOTION_BOOT_LONG_MS - 1).look, BOOT_LOOK_PROGRESS);
    CHECK_EQ_INT(view(60000 + UI_MOTION_BOOT_LONG_MS).look, BOOT_LOOK_LONG);
    end();
}

static void test_minimum_time_hold_and_cut(void)
{
    /* finished early: the minimum time from the backlight wins */
    begin();
    stages(5);
    boot_core_start("s0", 0, NULL);
    boot_core_shown(400);
    boot_core_lit(410);
    boot_core_finish(500);
    boot_view_t v = view(500);
    CHECK_EQ_INT(v.look, BOOT_LOOK_DONE);
    CHECK_EQ_INT(count_seg(&v, BOOT_SEG_LIT), 12);
    CHECK_EQ_INT(v.waiting, -1);
    CHECK_STR(v.line, "");
    CHECK(v.version && !v.second_line);
    CHECK(!view(650).handover);                                  /* the hold is over, the minimum is not */
    CHECK(!view(410 + UI_MOTION_BOOT_MIN_MS - 1).handover);
    CHECK(view(410 + UI_MOTION_BOOT_MIN_MS).handover);
    boot_core_home(910);
    CHECK_EQ_INT(view(910).look, BOOT_LOOK_HOME);
    CHECK(!view(910).handover);                                  /* once */
    end();

    /* finished late: all twelve lit for the hold, then the cut */
    begin();
    stages(5);
    boot_core_start("s0", 0, NULL);
    boot_core_lit(400);
    boot_core_start("s4", 800, NULL);
    CHECK_EQ_INT(view(1300).look, BOOT_LOOK_PROGRESS);
    boot_core_done("s4", 1400, NULL);
    CHECK(!view(1400 + UI_MOTION_BOOT_HOLD_MS - 1).handover);
    CHECK(view(1400 + UI_MOTION_BOOT_HOLD_MS).handover);
    end();

    /* never lit (no display): never handed over */
    begin();
    stages(1);
    boot_core_finish(10);
    CHECK(!view(100000).handover);
    end();
}

static void test_restart_look(void)
{
    begin();
    stages(5);
    boot_core_start("s0", 0, NULL);
    boot_core_lit(0);
    boot_core_finish(100);
    boot_core_home(600);
    boot_core_restart(BOOT_RESTART_NORMAL);
    boot_view_t v = view(9000);
    CHECK_EQ_INT(v.look, BOOT_LOOK_RESTART);
    CHECK_EQ_INT(count_seg(&v, BOOT_SEG_UNLIT), 12);             /* all unlit, no waiting segment */
    CHECK_EQ_INT(v.waiting, -1);
    CHECK_EQ_INT(v.travel, -1);
    CHECK_STR(v.line, "RESTARTING");
    CHECK(v.version && !v.second_line && !v.wordmark_off && !v.handover);
    boot_core_restart(BOOT_RESTART_SAFE);                        /* the first request stands */
    CHECK_STR(line_at(9000), "RESTARTING");
    end();

    begin();                                                      /* from the long wait, in safe mode */
    stages(5);
    boot_core_start("s0", 0, NULL);
    boot_core_lit(0);
    CHECK_EQ_INT(view(UI_MOTION_BOOT_LONG_MS).look, BOOT_LOOK_LONG);
    boot_core_restart(BOOT_RESTART_SAFE);
    v = view(UI_MOTION_BOOT_LONG_MS);
    CHECK_EQ_INT(v.look, BOOT_LOOK_RESTART);
    CHECK_STR(v.line, "RESTARTING IN SAFE MODE");
    CHECK(v.version && !v.wordmark_off);
    CHECK_EQ_INT(count_seg(&v, BOOT_SEG_UNLIT), 12);
    boot_core_finish(UI_MOTION_BOOT_LONG_MS + 10);               /* ... and start-up ending never cuts to Home */
    CHECK_EQ_INT(view(UI_MOTION_BOOT_LONG_MS + 1000).look, BOOT_LOOK_RESTART);
    CHECK(!view(UI_MOTION_BOOT_LONG_MS + 1000).handover);
    end();

    begin();                                                      /* flash mode (boot.md "Flash mode requested") */
    stages(5);
    boot_core_start("s0", 0, NULL);
    boot_core_lit(0);
    boot_core_finish(100);
    boot_core_home(600);
    boot_core_restart(BOOT_RESTART_FLASH);
    v = view(9000);
    CHECK_EQ_INT(v.look, BOOT_LOOK_RESTART);
    CHECK_STR(v.line, "RESTARTING IN FLASH MODE");
    CHECK_STR(v.line, BOOT_RESTART_FLASH_TEXT);
    CHECK_EQ_INT(count_seg(&v, BOOT_SEG_UNLIT), 12);             /* all unlit, no waiting segment, the version */
    CHECK_EQ_INT(v.waiting, -1);
    CHECK_EQ_INT(v.travel, -1);
    CHECK_EQ_INT(v.lit, 0);
    CHECK(v.version && !v.second_line && !v.wordmark_off && !v.handover);
    boot_core_restart(BOOT_RESTART_SAFE);                        /* the first request stands, across the three */
    CHECK_STR(line_at(9000), "RESTARTING IN FLASH MODE");
    boot_core_restart(BOOT_RESTART_NORMAL);
    CHECK_STR(line_at(9000), "RESTARTING IN FLASH MODE");
    boot_core_restart(BOOT_RESTART_NONE);                        /* (NONE never clears one) */
    CHECK_STR(line_at(9000), "RESTARTING IN FLASH MODE");
    end();

    static const struct {
        boot_restart_t first, then;
        const char *line;
    } STANDS[] = {
        {BOOT_RESTART_NORMAL, BOOT_RESTART_FLASH, "RESTARTING"},
        {BOOT_RESTART_SAFE, BOOT_RESTART_FLASH, "RESTARTING IN SAFE MODE"},
        {BOOT_RESTART_FLASH, BOOT_RESTART_SAFE, "RESTARTING IN FLASH MODE"},
    };
    for (size_t i = 0; i < sizeof STANDS / sizeof STANDS[0]; i++) {
        begin();                                                  /* mid start-up: the restart look all the same */
        stages(5);
        boot_core_start("s0", 0, NULL);
        boot_core_lit(0);
        boot_core_restart(STANDS[i].first);
        boot_core_restart(STANDS[i].then);
        v = view(50);
        CHECK_EQ_INT(v.look, BOOT_LOOK_RESTART);
        CHECK_STR(v.line, STANDS[i].line);
        CHECK_EQ_INT(count_seg(&v, BOOT_SEG_UNLIT), 12);
        boot_times_t t;
        boot_core_times(&t);
        CHECK_EQ_INT(t.restart, STANDS[i].first);
        end();
    }
}

/* The long-wait line (boot.md "Long wait"; safemode trigger 4's wording: "plug in, then hold") and the restart lines
 * fit the stage line's buffer. */
static void test_texts(void)
{
    CHECK_STR(BOOT_LONG_HINT, "FOR SAFE MODE: PLUG IN, THEN HOLD THE SCREEN");
    CHECK(strlen(BOOT_LONG_HINT) < BOOT_LINE_MAX);
    CHECK(strlen(BOOT_RESTART_SAFE_TEXT) < BOOT_LINE_MAX && strlen(BOOT_RESTART_FLASH_TEXT) < BOOT_LINE_MAX);
}

TT_SUITE(run_boot_core_tests, 1000)
{
    RUN(test_fill_rule_every_s_and_k);
    RUN(test_segments_clockwise_from_the_top_left);
    RUN(test_theme_stored_builtin_else_graphite);
    RUN(test_builtin_stages);
    RUN(test_registry_sorted_by_order_then_id);
    end();
    RUN(test_name_check);
    end();
    RUN(test_start_completes_every_earlier_stage);
    end();
    RUN(test_ring_shows_the_completed_prefix);
    end();
    RUN(test_fill_through_the_sequence_every_s);
    end();
    RUN(test_pulse_every_500_ms_and_restarts_when_the_segment_moves);
    end();
    RUN(test_stage_names_itself_after_3_s);
    end();
    RUN(test_long_wait_look_and_its_end);
    end();
    RUN(test_no_long_wait_before_the_backlight);
    end();
    RUN(test_minimum_time_hold_and_cut);
    end();
    RUN(test_restart_look);
    end();
    RUN(test_texts);
}
