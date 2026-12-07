/*
 * The clock's texts (clock_core.c) against fixtures/rows_text.json: clock_format_hm() (seam CK1: Home and the ambient
 * clock), the Keyboard page's Time, Clock and Time zone rows, the 24-hour switch's level; and the zone's offset as
 * localtime_r() and gmtime_r() give it.
 */
#include <string.h>
#include <time.h>
#include "tiny_test.h"
#include "clock.h"
#include "clock_core.h"
#include "clock_fixtures.h"

static clock_state_t state_of(const char *s)
{
    return strcmp(s, "synced") == 0 ? CLOCK_SYNCED : strcmp(s, "kept") == 0 ? CLOCK_KEPT : CLOCK_NONE;
}

static struct tm tm_of(const clock_fix_tm_t *t)
{
    struct tm r;
    memset(&r, 0, sizeof r);
    r.tm_year = t->year - 1900;
    r.tm_mon = t->month - 1;
    r.tm_mday = t->day;
    r.tm_wday = t->wday;
    r.tm_hour = t->hour;
    r.tm_min = t->minute;
    return r;
}

static void test_format_hm_cases(void)
{
    CHECK(CLOCK_FIX_NHM >= 10);
    for (int i = 0; i < CLOCK_FIX_NHM; i++) {
        const clock_fix_hm_t *c = &CLOCK_FIX_HM[i];
        char buf[6];
        memset(buf, 'x', sizeof buf);
        size_t n = clock_format_hm(buf, sizeof buf, c->hour, c->minute, c->h12);   /* at most 6 bytes with the NUL */
        CHECK_STR(buf, c->text);
        CHECK_EQ_INT(n, strlen(c->text));
    }
}

static void test_time_rows(void)
{
    for (int i = 0; i < CLOCK_FIX_NTIME_ROWS; i++) {
        const clock_fix_time_row_t *r = &CLOCK_FIX_TIME_ROWS[i];
        struct tm t = tm_of(&r->local);
        char buf[48];
        clock_row_time(buf, sizeof buf, state_of(r->state), &t, r->h12);
        CHECK_STR(buf, r->text);
    }
}

static void test_clock_rows(void)
{
    for (int i = 0; i < CLOCK_FIX_NCLOCK_ROWS; i++) {
        const clock_fix_clock_row_t *r = &CLOCK_FIX_CLOCK_ROWS[i];
        struct tm now = tm_of(&r->now), at = tm_of(&r->synced);
        char buf[48];
        clock_row_clock(buf, sizeof buf, state_of(r->state), r->has_now ? &now : NULL, r->has_synced ? &at : NULL,
                        r->h12);
        CHECK_STR(buf, r->text);
    }
}

static void test_tz_rows(void)
{
    for (int i = 0; i < CLOCK_FIX_NTZ_ROWS; i++) {
        const clock_fix_tz_row_t *r = &CLOCK_FIX_TZ_ROWS[i];
        char buf[48];
        clock_row_tz(buf, sizeof buf, state_of(r->state), r->offset_min, r->name);
        CHECK_STR(buf, r->text);
    }
}

static void test_switch_level(void)
{
    for (int i = 0; i < CLOCK_FIX_NSWITCH; i++)
        CHECK_EQ_INT(clock_switch_level(CLOCK_FIX_SWITCH[i].h12), CLOCK_FIX_SWITCH[i].level);
}

static void test_offset_from_local_and_utc(void)
{
    struct tm lt, gt;
    memset(&lt, 0, sizeof lt);
    memset(&gt, 0, sizeof gt);
    /* 2026-11-14 03:41 UTC; MST (UTC-7) is 20:41 the day before */
    gt.tm_year = lt.tm_year = 126;
    gt.tm_yday = 317;
    gt.tm_hour = 3;
    gt.tm_min = 41;
    lt.tm_yday = 316;
    lt.tm_hour = 20;
    lt.tm_min = 41;
    CHECK_EQ_INT(clock_offset_min(&lt, &gt), -420);
    /* +05:45 across the year's end: 31 Dec 20:00 UTC is 1 Jan 01:45 */
    gt.tm_year = 125;
    gt.tm_yday = 364;
    gt.tm_hour = 20;
    gt.tm_min = 0;
    lt.tm_year = 126;
    lt.tm_yday = 0;
    lt.tm_hour = 1;
    lt.tm_min = 45;
    CHECK_EQ_INT(clock_offset_min(&lt, &gt), 345);
    lt = gt;
    CHECK_EQ_INT(clock_offset_min(&lt, &gt), 0);
}

static void test_state_and_why_names(void)
{
    CHECK_STR(clock_state_name(CLOCK_NONE), "none");
    CHECK_STR(clock_state_name(CLOCK_SYNCED), "synced");
    CHECK_STR(clock_state_name(CLOCK_KEPT), "kept");
    static const char *const why[] = {"kept", "power_loss", "no_record", "counter_reset", "gap_too_long", "not_kept"};
    for (int i = 0; i < 6; i++) CHECK_STR(clock_why_name((clock_why_t)i), why[i]);
}

TT_SUITE(run_clock_text_tests, 1001)
{
    RUN(test_format_hm_cases);
    RUN(test_time_rows);
    RUN(test_clock_rows);
    RUN(test_tz_rows);
    RUN(test_switch_level);
    RUN(test_offset_from_local_and_utc);
    RUN(test_state_and_why_names);
}
