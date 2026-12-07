/*
 * The toast's one slot (sd_toast_q.c): what the toast's LVGL timer draws at each tick, and sd_toast_dismiss() /
 * a tap (sd_tq_end), with a fake clock in microseconds. The box shared with the sound level bar (a toast replaces a
 * shown level bar, a level bar replaces a shown toast; sound contract S19, request R4) as drawn in the emulator:
 * tests/test_m80fw_sound.py.
 */
#include <string.h>
#include "tiny_test.h"
#include "../sd_toast_q.h"

#define MS 1000LL

static sd_tq_t Q;
static uint8_t s_kind;
static char s_text[SD_TQ_TEXT];
static uint32_t s_seq;

static sd_tq_do_t tick(int64_t now_ms)
{
    s_kind = 0xFF;
    s_text[0] = '\0';
    s_seq = 0;
    return sd_tq_tick(&Q, now_ms * MS, &s_kind, s_text, sizeof s_text, &s_seq);
}

/* the toast now as dbg.settings reads it ("toast"; "toast_drawn" with drawn), "" if none */
static const char *now_text(int64_t now_ms, bool drawn)
{
    static char out[SD_TQ_DRAWN];
    if (!sd_tq_text(&Q, now_ms * MS, drawn, out, sizeof out)) out[0] = '\0';
    return out;
}

static void ask(uint8_t kind, const char *text, int64_t now_ms, int64_t hold_ms)
{
    sd_tq_ask(&Q, kind, text, (now_ms + hold_ms) * MS);
}

static void test_a_toast_shows_holds_and_leaves(void)
{
    memset(&Q, 0, sizeof Q);
    CHECK_EQ_INT(tick(0), SD_TQ_KEEP);                                   /* nothing asked */
    ask(1, "Mute failed: no reply", 0, 5000);
    CHECK_STR(now_text(10, false), "Mute failed: no reply");             /* asked: dbg.settings "toast" at once ... */
    CHECK_STR(now_text(10, true), "");                                   /* ... "toast_drawn" only once drawn */
    CHECK_EQ_INT(tick(40), SD_TQ_SHOW);
    CHECK_EQ_INT(s_kind, 1);
    CHECK_STR(s_text, "Mute failed: no reply");
    CHECK_EQ_INT(s_seq, 1);
    sd_tq_drawn(&Q, s_seq, "Mute failed: no reply");
    CHECK_STR(now_text(50, true), "Mute failed: no reply");
    CHECK_EQ_INT(tick(90), SD_TQ_KEEP);                                  /* held: nothing to draw */
    CHECK_EQ_INT(tick(4990), SD_TQ_KEEP);
    CHECK_EQ_INT(tick(5000), SD_TQ_HIDE);                                /* its 5 s are over: leaves */
    CHECK_STR(now_text(5000, false), "");
    CHECK_STR(now_text(5000, true), "");
    CHECK_EQ_INT(tick(5050), SD_TQ_KEEP);
}

static void test_a_new_toast_replaces_the_shown_one(void)
{
    memset(&Q, 0, sizeof Q);
    ask(1, "Next failed: nothing playing", 0, 5000);
    CHECK_EQ_INT(tick(50), SD_TQ_SHOW);
    sd_tq_drawn(&Q, s_seq, s_text);
    ask(0, "Deploy finished", 1000, 3000);                               /* its own hold: 3 s from now */
    CHECK_STR(now_text(1010, false), "Deploy finished");
    CHECK_STR(now_text(1010, true), "");                                 /* (the earlier one is not this one) */
    CHECK_EQ_INT(tick(1050), SD_TQ_SHOW);                                /* the box is up: replaced in place */
    CHECK_EQ_INT(s_kind, 0);
    CHECK_STR(s_text, "Deploy finished");
    CHECK_EQ_INT(s_seq, 2);
    CHECK_EQ_INT(tick(3990), SD_TQ_KEEP);
    CHECK_EQ_INT(tick(4000), SD_TQ_HIDE);                                /* the new one's 3 s, not the first's 5 */
}

static void test_a_toast_over_before_its_tick_never_shows(void)
{
    memset(&Q, 0, sizeof Q);
    sd_tq_ask(&Q, 2, "Lock needs the computer", 100 * MS);
    CHECK_EQ_INT(tick(100), SD_TQ_KEEP);
    CHECK_EQ_INT(tick(150), SD_TQ_KEEP);
    CHECK_STR(now_text(150, false), "");
    /* with one up: the up one leaves (the newest request is over) */
    ask(1, "Mute failed: no reply", 200, 5000);
    CHECK_EQ_INT(tick(250), SD_TQ_SHOW);
    sd_tq_ask(&Q, 0, "Saved", 300 * MS);
    CHECK_EQ_INT(tick(300), SD_TQ_HIDE);
    CHECK_EQ_INT(tick(350), SD_TQ_KEEP);
}

static void test_dismiss_without_a_toast_is_a_no_op(void)
{
    memset(&Q, 0, sizeof Q);
    sd_tq_t before;
    memcpy(&before, &Q, sizeof Q);
    CHECK(!sd_tq_end(&Q));
    CHECK(memcmp(&before, &Q, sizeof Q) == 0);
    ask(1, "Mute failed: no reply", 0, 5000);                            /* one that has left by its time */
    CHECK_EQ_INT(tick(50), SD_TQ_SHOW);
    CHECK_EQ_INT(tick(5050), SD_TQ_HIDE);
    memcpy(&before, &Q, sizeof Q);
    CHECK(!sd_tq_end(&Q));
    CHECK(memcmp(&before, &Q, sizeof Q) == 0);
    CHECK_EQ_INT(tick(5100), SD_TQ_KEEP);
}

/* The level bar takes the box (sd_toast_dismiss): the toast leaves now and does not come back when the level bar
 * leaves, even with time of its own left. A tap on the toast ends it the same way. */
static void test_dismiss_hides_the_toast_up(void)
{
    memset(&Q, 0, sizeof Q);
    ask(1, "Next failed: nothing playing", 0, 5000);
    CHECK_EQ_INT(tick(50), SD_TQ_SHOW);
    sd_tq_drawn(&Q, s_seq, s_text);
    CHECK(sd_tq_end(&Q));                                                /* hide it now */
    CHECK_STR(now_text(60, false), "");
    CHECK_STR(now_text(60, true), "");
    CHECK_EQ_INT(tick(100), SD_TQ_KEEP);                                 /* not shown again ... */
    CHECK_EQ_INT(tick(2100), SD_TQ_KEEP);                                /* ... when the level bar has left ... */
    CHECK_EQ_INT(tick(5100), SD_TQ_KEEP);                                /* ... nor hidden twice */
    CHECK(!sd_tq_end(&Q));
    /* the next toast shows (its show hook makes the level bar leave) */
    ask(1, "Play failed: not accepted", 6000, 5000);
    CHECK_EQ_INT(tick(6050), SD_TQ_SHOW);
    CHECK_STR(s_text, "Play failed: not accepted");
}

/* A toast asked for after the one up and not drawn yet stays: the drawn one leaves now, the next tick shows the newer
 * one (which, through the show hook, takes the box back). */
static void test_dismiss_keeps_a_newer_request(void)
{
    memset(&Q, 0, sizeof Q);
    ask(1, "Mute failed: no reply", 0, 5000);
    CHECK_EQ_INT(tick(50), SD_TQ_SHOW);
    sd_tq_drawn(&Q, s_seq, s_text);
    ask(1, "Next failed: nothing playing", 1000, 5000);
    CHECK(sd_tq_end(&Q));                                                /* the drawn one: hide it */
    CHECK_STR(now_text(1010, false), "Next failed: nothing playing");    /* the newer one is still asked for */
    CHECK_STR(now_text(1010, true), "");
    CHECK(!sd_tq_end(&Q));                                               /* nothing up any more */
    CHECK_EQ_INT(tick(1050), SD_TQ_SHOW);
    CHECK_STR(s_text, "Next failed: nothing playing");
    CHECK_EQ_INT(s_seq, 2);
    CHECK_EQ_INT(tick(6000), SD_TQ_HIDE);                                /* with its own 5 s */
}

/* Nothing drawn yet: dismiss is a no-op, the request shows at the next tick. */
static void test_dismiss_before_the_first_tick(void)
{
    memset(&Q, 0, sizeof Q);
    ask(0, "Deploy finished", 0, 3000);
    CHECK(!sd_tq_end(&Q));
    CHECK_STR(now_text(10, false), "Deploy finished");
    CHECK_EQ_INT(tick(50), SD_TQ_SHOW);
    CHECK_STR(s_text, "Deploy finished");
}

static void test_texts_cut_and_null(void)
{
    memset(&Q, 0, sizeof Q);
    sd_tq_ask(&Q, 1, NULL, 5000 * MS);
    CHECK_EQ_INT(tick(0), SD_TQ_SHOW);
    CHECK_STR(s_text, "");
    char longer[160];
    memset(longer, 'a', sizeof longer - 1);
    longer[sizeof longer - 1] = '\0';
    sd_tq_ask(&Q, 1, longer, 5000 * MS);
    CHECK_EQ_INT(tick(10), SD_TQ_SHOW);
    CHECK_EQ_INT(strlen(s_text), SD_TQ_TEXT - 1);                        /* the slot keeps 95 bytes */
    char small[4] = "xyz";
    CHECK(sd_tq_text(&Q, 20 * MS, false, small, sizeof small));
    CHECK_STR(small, "aaa");
    CHECK(sd_tq_text(&Q, 20 * MS, false, small, 0));                     /* (no room: nothing written) */
    CHECK_STR(small, "aaa");
    CHECK(sd_tq_text(&Q, 20 * MS, false, NULL, 0));
    CHECK_EQ_INT(sd_tq_tick(&Q, 30 * MS, NULL, NULL, 0, NULL), SD_TQ_KEEP);
    sd_tq_ask(&Q, 2, "Lock needs the computer", 3000 * MS);
    CHECK_EQ_INT(sd_tq_tick(&Q, 40 * MS, NULL, NULL, 0, NULL), SD_TQ_SHOW);   /* out parameters optional */
}

TT_SUITE(run_sd_toast_q_tests, 1000)
{
    RUN(test_a_toast_shows_holds_and_leaves);
    RUN(test_a_new_toast_replaces_the_shown_one);
    RUN(test_a_toast_over_before_its_tick_never_shows);
    RUN(test_dismiss_without_a_toast_is_a_no_op);
    RUN(test_dismiss_hides_the_toast_up);
    RUN(test_dismiss_keeps_a_newer_request);
    RUN(test_dismiss_before_the_first_tick);
    RUN(test_texts_cut_and_null);
}
