/*
 * The Deck's core with a fake clock (docs/contracts/deck/README.md "The Deck screen (firmware)", "Acceptance tests"
 * firmware): views; press timing (long at 500 ms, not at 499), the run event, press ids, no INPUT for folder, Back and
 * Unavailable tiles; the feedback table (flash, Finished only after running, failed with and without reason, a 60-byte
 * reason cut, "no reply" after 5 s and the late ACK ignored, unknown presses ignored, the ninth wait forgetting the
 * first, waits forgotten at an activation and at link loss); live state from the deck_state_set_* vectors (set, reset,
 * keep, unknown ids, cleared by every activation); the folder stack (open, Back, a 17th page, host PAGE to the root and
 * to a missing id, activations keeping or dropping the page shown); PAGE to the host; dbg.deck. Toast words come from
 * deck_strings.h, reasons from the fixtures.
 *
 * And the sender's queue full (the ops refuse an INPUT or a PAGE): a press whose INPUT could not be queued sends
 * nothing more, never looks acknowledged, and its run event gets the "no reply" feedback at 5 s like a press lost on
 * the wire; a PAGE that could not be queued is offered again at the next link tick.
 */
#include <string.h>
#include "deck_fixtures.h"
#include "deck_test_util.h"
#include "vectors.h"

#define SEC DECK_FIX_SECTION, DECK_FIX_SECTION_LEN

static void boot_example(void)
{
    dt_fresh();
    dt_activate(SEC, 0);
    deck_core_set_attached(true, 0);
    dt_clear();
}

static void ack(const char *button, uint32_t press, bool ok, bool running, const char *reason, uint32_t now)
{
    deck_ack_msg_t a = {.press = press, .ok = ok, .running = running, .has_reason = reason != NULL};
    snprintf(a.button, sizeof a.button, "%s", button);
    if (reason) deck_copy_cut(a.reason, reason, strlen(reason), DECK_REASON_MAX);
    deck_core_ack(&a, now);
}

static void state_vec(const char *name)
{
    const golden_vec_t *v = golden_find(name);
    m80_cbor_item_t it;
    deck_state_msg_t s;
    CHECK(v && m80_cbor_parse(v->payload, v->payload_len, &it));
    CHECK(deck_msg_state_set(it, &s));
    deck_core_state_set(&s);
}

static void state_cbor(const char *m, size_t n)
{
    m80_cbor_item_t it;
    deck_state_msg_t s;
    CHECK(m80_cbor_parse((const uint8_t *)m, n, &it));
    CHECK(deck_msg_state_set(it, &s));
    deck_core_state_set(&s);
}

#define STATE(lit) state_cbor(lit, sizeof(lit) - 1)

static void toast_is(int i, deck_toast_kind_t kind, const char *label, deck_text_t t, const char *reason)
{
    char want[DECK_TOAST_MAX];
    deck_toast_text(want, t, label, reason);
    CHECK(i < dt_rec.n_toasts);
    CHECK_EQ_INT(dt_rec.toasts[i].kind, kind);
    CHECK_STR(dt_rec.toasts[i].text, want);
}

/* ------------------------------------------------------------------------------------------------ views */

static void test_views(void)
{
    dt_fresh();
    deck_core_frame(&dt_frame);
    CHECK_EQ_INT(dt_frame.view, DECK_VIEW_NO_COMPUTER); /* no layout, no computer */
    CHECK_EQ_INT(dt_frame.n, 0);
    deck_core_set_attached(true, 0);
    deck_core_frame(&dt_frame);
    CHECK_EQ_INT(dt_frame.view, DECK_VIEW_NO_LAYOUT);   /* computer attached, no layout */
    dt_activate(SEC, 0);
    deck_core_frame(&dt_frame);
    CHECK_EQ_INT(dt_frame.view, DECK_VIEW_GRID);
    CHECK(dt_frame.attached && !dt_frame.folder && dt_frame.cols == 4 && dt_frame.rows == 4 && dt_frame.n == 7);
    CHECK_EQ_INT(dt_look("term"), DECK_LOOK_IDLE);
    CHECK_EQ_INT(dt_look("lights"), DECK_LOOK_OFF);     /* a toggle shows off until a STATE_SET says on */
    CHECK_EQ_INT(dt_look("lock"), DECK_LOOK_CUSTOM);    /* own colours */
    CHECK_EQ_INT(dt_look("more"), DECK_LOOK_IDLE);
    deck_core_set_attached(false, 10);                  /* a layout, no computer: Unavailable push and toggle tiles */
    deck_core_frame(&dt_frame);
    CHECK_EQ_INT(dt_frame.view, DECK_VIEW_GRID);
    CHECK(!dt_frame.attached);
    CHECK_EQ_INT(dt_look("term"), DECK_LOOK_UNAVAILABLE);
    CHECK_EQ_INT(dt_look("lights"), DECK_LOOK_UNAVAILABLE);
    CHECK_EQ_INT(dt_look("lock"), DECK_LOOK_UNAVAILABLE);
    CHECK_EQ_INT(dt_look("more"), DECK_LOOK_IDLE);      /* folders keep their look */
    /* the "no layout" reasons */
    dt_activate_status(PROFILE_SECTION_ABSENT, 20);
    CHECK_STR(deck_why_name(deck_core_layout()->why), "no_section");
    deck_core_frame(&dt_frame);
    CHECK_EQ_INT(dt_frame.view, DECK_VIEW_NO_COMPUTER);
    dt_activate_status(PROFILE_SECTION_NONE, 30);
    CHECK_STR(deck_why_name(deck_core_layout()->why), "neutral");
    dt_activate_status(PROFILE_SECTION_UNREADABLE, 40);
    CHECK_STR(deck_why_name(deck_core_layout()->why), "unreadable");
    dt_activate_status(PROFILE_SECTION_TOO_LARGE, 40);
    CHECK_STR(deck_why_name(deck_core_layout()->why), "unreadable");
    dt_activate((const uint8_t *)"\xa1\x61v\x02", 4, 50);
    CHECK_STR(deck_why_name(deck_core_layout()->why), "version");
    deck_core_frame(&dt_frame);
    CHECK_EQ_INT(dt_frame.n, 0);
}

/* ------------------------------------------------------------------------------------------------ presses */

static void test_press_timing_and_ids(void)
{
    boot_example();
    int x, y;
    dt_centre("term", &x, &y);
    deck_core_touch_down(x, y, 1000);
    CHECK_EQ_INT(dt_rec.n_inputs, 1);
    CHECK_STR(dt_rec.inputs[0].page, "main");
    CHECK_STR(dt_rec.inputs[0].button, "term");
    CHECK_EQ_INT(dt_rec.inputs[0].ev, DECK_EV_DOWN);
    CHECK_EQ_INT(dt_rec.inputs[0].t, 1000);
    CHECK_EQ_INT(dt_rec.inputs[0].press, 1);            /* press ids from 1 */
    CHECK_EQ_INT(dt_look("term"), DECK_LOOK_PRESSED);   /* pressed look at once */
    deck_core_tick(1499);
    CHECK_EQ_INT(dt_rec.n_inputs, 1);                   /* not at 499 */
    deck_core_touch_move(x + 10, y + 10, 1499);         /* still inside */
    CHECK_EQ_INT(dt_rec.n_inputs, 1);
    deck_core_tick(1500);
    CHECK_EQ_INT(dt_rec.n_inputs, 2);                   /* long at 500 */
    CHECK_EQ_INT(dt_rec.inputs[1].ev, DECK_EV_LONG);
    CHECK_EQ_INT(dt_rec.inputs[1].t, 1500);
    CHECK_EQ_INT(dt_rec.inputs[1].press, 1);
    CHECK_EQ_INT(dt_look("term"), DECK_LOOK_LONG);
    deck_core_tick(1600);
    CHECK_EQ_INT(dt_rec.n_inputs, 2);                   /* once */
    deck_core_touch_up(x, y, 1620);
    CHECK_EQ_INT(dt_rec.n_inputs, 3);
    CHECK_EQ_INT(dt_rec.inputs[2].ev, DECK_EV_UP);
    CHECK_EQ_INT(dt_rec.inputs[2].t, 1620);
    CHECK_EQ_INT(dt_rec.inputs[2].press, 1);
    CHECK_EQ_INT(dt_look("term"), DECK_LOOK_IDLE);
    /* the run event was the long: one wait, for press 1, started at 1500 (no reply at 6500) */
    deck_core_tick(6499);
    CHECK_EQ_INT(dt_rec.n_toasts, 0);
    deck_core_tick(6500);
    CHECK_EQ_INT(dt_rec.n_toasts, 1);
    /* the next press: id 2; moved off the tile before release: cancel, no run */
    dt_clear();
    deck_core_touch_down(x, y, 7000);
    deck_core_touch_move(x + 200, y, 7100);
    CHECK_EQ_INT(dt_rec.n_inputs, 2);
    CHECK_EQ_INT(dt_rec.inputs[0].press, 2);
    CHECK_EQ_INT(dt_rec.inputs[1].ev, DECK_EV_CANCEL);
    CHECK_EQ_INT(dt_rec.inputs[1].press, 2);
    CHECK_EQ_INT(dt_rec.inputs[1].t, 7100);
    CHECK_EQ_INT(dt_look("term"), DECK_LOOK_IDLE);
    deck_core_touch_up(x + 200, y, 7200);               /* nothing more */
    deck_core_tick(20000);
    CHECK_EQ_INT(dt_rec.n_inputs, 2);
    CHECK_EQ_INT(dt_rec.n_toasts, 0);                   /* a cancelled press waits for nothing */
    /* the pager starts to scroll: cancel */
    deck_core_touch_down(x, y, 21000);
    deck_core_touch_cancel(21050);
    CHECK_EQ_INT(dt_rec.n_inputs, 4);
    CHECK_EQ_INT(dt_rec.inputs[3].ev, DECK_EV_CANCEL);
    CHECK_EQ_INT(dt_rec.inputs[3].press, 3);
    /* a quick tap: down and up, up is the run event */
    dt_clear();
    dt_tap("deploy", 30000, 120);
    CHECK_EQ_INT(dt_rec.n_inputs, 2);
    CHECK_EQ_INT(dt_rec.inputs[0].press, 4);
    CHECK_STR(dt_rec.inputs[1].button, "deploy");
    CHECK_EQ_INT(dt_rec.inputs[1].ev, DECK_EV_UP);
    deck_core_tick(30120 + 4999);
    CHECK_EQ_INT(dt_rec.n_toasts, 0);
    deck_core_tick(30120 + 5000);
    CHECK_EQ_INT(dt_rec.n_toasts, 1);
    /* a release that comes exactly at 500 ms without a tick in between still sends long first */
    dt_clear();
    deck_core_touch_down(x, y, 40000);
    deck_core_touch_up(x, y, 40500);
    CHECK_EQ_INT(dt_rec.n_inputs, 3);
    CHECK_EQ_INT(dt_rec.inputs[1].ev, DECK_EV_LONG);
    CHECK_EQ_INT(dt_rec.inputs[2].ev, DECK_EV_UP);
    /* a touch in a gap or outside every tile presses nothing */
    dt_clear();
    deck_core_touch_down(125, 60, 50000); /* between term (16..119) and lights? no: between mute and term */
    deck_core_touch_up(125, 60, 50050);
    deck_core_touch_down(300, 300, 50100); /* (2, 2): an empty cell */
    deck_core_touch_up(300, 300, 50150);
    CHECK_EQ_INT(dt_rec.n_inputs, 0);
}

static void test_no_input_for_folder_back_unavailable(void)
{
    boot_example();
    int x, y;
    dt_centre("more", &x, &y);
    deck_core_touch_down(x, y, 100);
    CHECK_EQ_INT(dt_look("more"), DECK_LOOK_PRESSED);
    deck_core_tick(800);
    CHECK_EQ_INT(dt_look("more"), DECK_LOOK_PRESSED);   /* no long look: folders send nothing */
    deck_core_touch_up(x, y, 900);                      /* opens on release inside */
    CHECK_EQ_INT(dt_rec.n_inputs, 0);
    CHECK_EQ_INT(dt_rec.n_pages, 1);
    CHECK_STR(dt_rec.pages[0], "media");
    deck_core_frame(&dt_frame);
    CHECK(dt_frame.folder && dt_frame.n == 6);
    CHECK_EQ_INT(dt_frame.tiles[0].kind, DECK_TILE_BACK);
    CHECK_EQ_INT(dt_frame.tiles[0].look, DECK_LOOK_BACK);
    CHECK_STR(dt_frame.tiles[0].label, DECK_STR_BACK);
    dt_centre("", &x, &y);
    deck_core_touch_down(x, y, 1000);
    CHECK_EQ_INT(dt_look(""), DECK_LOOK_PRESSED);
    deck_core_touch_up(x, y, 1050);
    CHECK_EQ_INT(dt_rec.n_inputs, 0);
    CHECK_EQ_INT(dt_rec.n_pages, 2);
    CHECK_STR(dt_rec.pages[1], "main");
    /* Unavailable: no pressed look, no INPUT; a tap raises "<Label> needs the computer" */
    deck_core_set_attached(false, 2000);
    dt_centre("term", &x, &y);
    deck_core_touch_down(x, y, 2100);
    CHECK_EQ_INT(dt_look("term"), DECK_LOOK_UNAVAILABLE);
    deck_core_tick(2800);
    deck_core_touch_up(x, y, 2900);
    CHECK_EQ_INT(dt_rec.n_inputs, 0);
    CHECK_EQ_INT(dt_rec.n_toasts, 1);
    toast_is(0, DECK_TOAST_INFO, "Terminal", DECK_TEXT_NEEDS_COMPUTER, NULL);
    /* a drag off it is no tap */
    deck_core_touch_down(x, y, 3000);
    deck_core_touch_move(x, y + 150, 3050);
    deck_core_touch_up(x, y + 150, 3100);
    CHECK_EQ_INT(dt_rec.n_toasts, 1);
    /* folders and Back still work, and say so to nobody (no PAGE without a computer) */
    dt_tap("more", 4000, 50);
    deck_core_frame(&dt_frame);
    CHECK(dt_frame.folder);
    CHECK_EQ_INT(dt_rec.n_pages, 2);
    deck_core_set_attached(true, 5000);                 /* the page shown is told once the computer is back */
    CHECK_EQ_INT(dt_rec.n_pages, 3);
    CHECK_STR(dt_rec.pages[2], "media");
    deck_core_set_attached(true, 5100);
    CHECK_EQ_INT(dt_rec.n_pages, 3);
}

/* ------------------------------------------------------------------------------------------------ feedback */

static void test_quick_ok_flash_no_toast(void)
{
    boot_example();
    dt_tap("term", 1000, 100);                          /* press 1, run event at 1100 */
    ack("term", 1, true, false, NULL, 1300);
    CHECK_EQ_INT(dt_look("term"), DECK_LOOK_ACK_OK);
    deck_core_tick(1599);
    CHECK_EQ_INT(dt_look("term"), DECK_LOOK_ACK_OK);   /* 300 ms */
    deck_core_tick(1600);
    CHECK_EQ_INT(dt_look("term"), DECK_LOOK_IDLE);
    CHECK_EQ_INT(dt_rec.n_toasts, 0);                   /* quick runs flash only */
    deck_core_tick(9000);
    CHECK_EQ_INT(dt_rec.n_toasts, 0);
    ack("term", 1, true, false, NULL, 9100);            /* no longer awaited: ignored */
    CHECK_EQ_INT(dt_look("term"), DECK_LOOK_IDLE);
}

static void test_running_then_finished(void)
{
    boot_example();
    dt_tap("deploy", 1000, 100);                        /* press 1 */
    ack("deploy", 1, true, true, NULL, 3100);           /* running after 2 s */
    CHECK_EQ_INT(dt_look("deploy"), DECK_LOOK_ACK_OK);
    CHECK_EQ_INT(dt_rec.n_toasts, 0);
    deck_core_tick(3400);
    CHECK_EQ_INT(dt_look("deploy"), DECK_LOOK_IDLE);
    deck_core_tick(60000);                              /* keeps waiting with no time limit */
    CHECK_EQ_INT(dt_rec.n_toasts, 0);
    ack("deploy", 1, true, false, NULL, 61000);
    CHECK_EQ_INT(dt_look("deploy"), DECK_LOOK_ACK_OK);
    toast_is(0, DECK_TOAST_FINISHED, "Deploy", DECK_TEXT_FINISHED, NULL);
    /* running then failed */
    dt_clear();
    dt_tap("deploy", 70000, 100);                       /* press 2 */
    ack("deploy", 2, true, true, NULL, 72100);
    const golden_vec_t *v = golden_find("deck_ack_failed");
    m80_cbor_item_t it;
    deck_ack_msg_t a;
    CHECK(m80_cbor_parse(v->payload, v->payload_len, &it) && deck_msg_ack(it, &a));
    a.press = 2;
    deck_core_ack(&a, 80000);
    CHECK_EQ_INT(dt_look("deploy"), DECK_LOOK_ACK_FAILED);
    CHECK_EQ_INT(dt_rec.n_toasts, 1);
    toast_is(0, DECK_TOAST_FAILED, "Deploy", DECK_TEXT_FAILED, a.reason);
}

static void test_failed_with_and_without_reason(void)
{
    boot_example();
    dt_tap("term", 1000, 50);
    const golden_vec_t *v = golden_find("deck_ack_refused");
    m80_cbor_item_t it;
    deck_ack_msg_t a;
    CHECK(m80_cbor_parse(v->payload, v->payload_len, &it) && deck_msg_ack(it, &a));
    a.press = 1;
    deck_core_ack(&a, 1100);
    CHECK_EQ_INT(dt_look("term"), DECK_LOOK_ACK_FAILED);
    toast_is(0, DECK_TOAST_FAILED, "Terminal", DECK_TEXT_FAILED, a.reason);
    deck_core_tick(1400);
    CHECK_EQ_INT(dt_look("term"), DECK_LOOK_IDLE);
    dt_tap("mute", 2000, 50);
    ack("mute", 2, false, false, NULL, 2100);
    toast_is(1, DECK_TOAST_FAILED, "Mute", DECK_TEXT_FAILED, NULL);
    /* ok false with running: final failure; reason ignored with ok true */
    dt_tap("mute", 3000, 50);
    ack("mute", 3, false, true, NULL, 3100);
    CHECK_EQ_INT(dt_rec.n_toasts, 3);
    dt_tap("mute", 4000, 50);
    ack("mute", 4, true, false, "ignored", 4100);
    CHECK_EQ_INT(dt_rec.n_toasts, 3);
    /* a 60-byte reason is cut to 48 bytes at a character boundary (the reason of deck_ack_reason_cut) */
    dt_tap("term", 5000, 50);
    static const char head[] = "\xa4\x66" "button\x64" "term\x65" "press\x05\x62" "ok\xf4\x66" "reason\x78\x3c";
    static char m[128];
    size_t k = sizeof head - 1;
    memcpy(m, head, k);
    for (int i = 0; i < 30; i++) memcpy(m + k, "\xc3\xa9", 2), k += 2;
    CHECK(m80_cbor_parse((const uint8_t *)m, k, &it) && deck_msg_ack(it, &a));
    deck_core_ack(&a, 5100);
    deck_ack_msg_t cut;
    v = golden_find("deck_ack_reason_cut");
    CHECK(m80_cbor_parse(v->payload, v->payload_len, &it) && deck_msg_ack(it, &cut));
    toast_is(3, DECK_TOAST_FAILED, "Terminal", DECK_TEXT_FAILED, cut.reason);
    CHECK_EQ_INT(strlen(a.reason), 48);
}

static void test_no_reply_after_5s_and_late_ack_ignored(void)
{
    boot_example();
    dt_tap("lights", 1000, 100);                        /* run event at 1100 */
    deck_core_tick(6099);
    CHECK_EQ_INT(dt_rec.n_toasts, 0);
    deck_core_tick(6100);
    CHECK_EQ_INT(dt_look("lights"), DECK_LOOK_ACK_FAILED);
    toast_is(0, DECK_TOAST_FAILED, "Lights", DECK_TEXT_FAILED, DECK_STR_NO_REPLY);
    deck_core_tick(6400);
    CHECK_EQ_INT(dt_look("lights"), DECK_LOOK_OFF);
    ack("lights", 1, true, false, NULL, 6500);          /* later: ignored */
    CHECK_EQ_INT(dt_look("lights"), DECK_LOOK_OFF);
    CHECK_EQ_INT(dt_rec.n_toasts, 1);
    /* an ACK arriving at 5 s without a tick in between: the timeout decides first */
    dt_tap("lights", 10000, 100);
    ack("lights", 2, true, false, NULL, 15100);
    CHECK_EQ_INT(dt_rec.n_toasts, 2);
    toast_is(1, DECK_TOAST_FAILED, "Lights", DECK_TEXT_FAILED, DECK_STR_NO_REPLY);
    /* the label as shown: the live label; "Button" without one */
    STATE("\xa2\x66" "button\x64" "term\x65" "label\x65" "Shell");
    dt_tap("term", 20000, 50);
    deck_core_tick(25050);
    toast_is(2, DECK_TOAST_FAILED, "Shell", DECK_TEXT_FAILED, DECK_STR_NO_REPLY);
    deck_core_host_page("media", 26000);
    dt_tap("louder", 27000, 50);
    ack("louder", 4, false, false, "exit code 1", 27100);
    toast_is(3, DECK_TOAST_FAILED, "", DECK_TEXT_FAILED, "exit code 1");
    CHECK(strncmp(dt_rec.toasts[3].text, DECK_STR_NO_LABEL, strlen(DECK_STR_NO_LABEL)) == 0);
}

static void test_unknown_press_and_ninth_wait(void)
{
    boot_example();
    ack("term", 77, false, false, "exit code 1", 100);  /* never sent: ignored */
    CHECK_EQ_INT(dt_rec.n_toasts, 0);
    CHECK_EQ_INT(dt_look("term"), DECK_LOOK_IDLE);
    for (int i = 0; i < 9; i++) dt_tap("term", 1000 + 200u * (uint32_t)i, 50); /* presses 1..9 */
    ack("term", 1, false, false, "exit code 1", 3000);  /* the first was forgotten silently */
    CHECK_EQ_INT(dt_rec.n_toasts, 0);
    ack("term", 2, false, false, "exit code 1", 3010);
    CHECK_EQ_INT(dt_rec.n_toasts, 1);
    deck_core_tick(60000);                              /* 3..9 time out: seven "no reply" */
    CHECK_EQ_INT(dt_rec.n_toasts, 8);
}

static void test_waits_forgotten_at_activation_and_link_loss(void)
{
    boot_example();
    dt_tap("term", 1000, 50);
    dt_activate(SEC, 1200);                             /* an identical activation still forgets them */
    ack("term", 1, false, false, "exit code 1", 1300);
    deck_core_tick(20000);
    CHECK_EQ_INT(dt_rec.n_toasts, 0);
    dt_tap("term", 30000, 50);                          /* press 2 */
    deck_core_set_attached(false, 30500);
    deck_core_set_attached(true, 31000);
    ack("term", 2, true, false, NULL, 31100);
    CHECK_EQ_INT(dt_look("term"), DECK_LOOK_IDLE);
    deck_core_tick(60000);
    CHECK_EQ_INT(dt_rec.n_toasts, 0);
    /* a finger down at link loss: the press ends with nothing sent */
    int x, y;
    dt_centre("term", &x, &y);
    dt_clear();
    deck_core_touch_down(x, y, 70000);
    deck_core_set_attached(false, 70100);
    deck_core_touch_up(x, y, 70200);
    CHECK_EQ_INT(dt_rec.n_inputs, 1);                   /* the down only */
    CHECK_EQ_INT(dt_rec.n_toasts, 0);
    /* a finger down at an activation: cancel */
    deck_core_set_attached(true, 71000);
    dt_clear();
    deck_core_touch_down(x, y, 72000);
    dt_activate(SEC, 72100);
    CHECK_EQ_INT(dt_rec.n_inputs, 2);
    CHECK_EQ_INT(dt_rec.inputs[1].ev, DECK_EV_CANCEL);
}

static void test_flash_while_held_returns_to_pressed(void)
{
    boot_example();
    dt_tap("term", 1000, 50);                           /* press 1 */
    int x, y;
    dt_centre("term", &x, &y);
    deck_core_touch_down(x, y, 2000);                   /* press 2, held */
    ack("term", 1, true, false, NULL, 2100);
    CHECK_EQ_INT(dt_look("term"), DECK_LOOK_ACK_OK);
    deck_core_tick(2400);
    CHECK_EQ_INT(dt_look("term"), DECK_LOOK_PRESSED);
    deck_core_tick(2500);
    CHECK_EQ_INT(dt_look("term"), DECK_LOOK_LONG);
    ack("term", 2, true, false, NULL, 2600);
    CHECK_EQ_INT(dt_look("term"), DECK_LOOK_ACK_OK);
    deck_core_tick(2900);
    CHECK_EQ_INT(dt_look("term"), DECK_LOOK_LONG);
    deck_core_touch_up(x, y, 3000);
    CHECK_EQ_INT(dt_look("term"), DECK_LOOK_IDLE);
}

/* ------------------------------------------------------------------------------------------------ live state */

static void test_live_state_vectors(void)
{
    boot_example();
    uint32_t r0 = deck_core_rev();
    state_vec("deck_state_set_on");
    CHECK(deck_core_rev() != r0);
    CHECK_EQ_INT(dt_look("lights"), DECK_LOOK_ON);
    state_vec("deck_state_set_off");
    CHECK_EQ_INT(dt_look("lights"), DECK_LOOK_OFF);
    state_vec("deck_state_set_full");
    const deck_tile_t *t = dt_tile("mute");
    CHECK_STR(t->label, "Muted");
    CHECK_EQ_INT(t->hue, 1);
    CHECK_STR(t->badge, "3");
    CHECK_EQ_INT(t->progress, 40);
    uint8_t play[32], mic[32];
    dt_unhex("7a927512428dffa689789123a3e98c3c4ea02e18af8a3610b2e517a8607a5647", play, 32);
    dt_unhex(DECK_FIX_PAGES[0].b[0].icon, mic, 32);
    CHECK(t->has_icon && memcmp(t->icon, play, 32) == 0);
    CHECK(t->has_alt && memcmp(t->alt, mic, 32) == 0); /* the layout's icon, if the live one's file is unusable */
    /* absent keys keep their value */
    STATE("\xa2\x66" "button\x64" "mute\x65" "badge\x61" "7");
    t = dt_tile("mute");
    CHECK_STR(t->label, "Muted");
    CHECK_STR(t->badge, "7");
    CHECK_EQ_INT(t->progress, 40);
    /* null resets to the layout's value */
    state_vec("deck_state_set_reset");
    t = dt_tile("mute");
    CHECK_STR(t->label, "Mute");
    CHECK_EQ_INT(t->hue, 1);
    CHECK_STR(t->badge, "");
    CHECK_EQ_INT(t->progress, -1);
    CHECK(t->has_icon && memcmp(t->icon, mic, 32) == 0 && !t->has_alt);
    /* unknown ids are ignored */
    r0 = deck_core_rev();
    STATE("\xa2\x66" "button\x65" "ghost\x62" "on\xf5");
    CHECK_EQ_INT(deck_core_rev(), r0);
    /* badge "" hides it; only 3 characters drawn; on for a push tile changes nothing drawn; progress push only */
    STATE("\xa2\x66" "button\x64" "term\x65" "badge\x65" "12345");
    CHECK_STR(dt_tile("term")->badge, "123");
    STATE("\xa2\x66" "button\x64" "term\x65" "badge\x60");
    CHECK_STR(dt_tile("term")->badge, "");
    STATE("\xa2\x66" "button\x64" "term\x62" "on\xf5");
    CHECK_EQ_INT(dt_look("term"), DECK_LOOK_IDLE);
    STATE("\xa2\x66" "button\x66" "lights\x68" "progress\x18\x32");
    CHECK_EQ_INT(dt_tile("lights")->progress, -1);
    /* a toggle with own colours shows them when on, the standard off look when off */
    STATE("\xa2\x66" "button\x64" "lock\x62" "on\xf5");
    CHECK_EQ_INT(dt_look("lock"), DECK_LOOK_CUSTOM);
    /* every activation clears every live value */
    state_vec("deck_state_set_on");
    state_vec("deck_state_set_full");
    dt_activate(SEC, 100);
    CHECK_EQ_INT(dt_look("lights"), DECK_LOOK_OFF);
    CHECK_STR(dt_tile("mute")->label, "Mute");
    CHECK_STR(dt_tile("mute")->badge, "");
}

static void test_toggle_follows_state_set_only(void)
{
    boot_example();
    dt_tap("lights", 1000, 50);
    ack("lights", 1, true, false, NULL, 1100);
    deck_core_tick(1500);
    CHECK_EQ_INT(dt_look("lights"), DECK_LOOK_OFF);    /* the press never turns it on */
    state_vec("deck_state_set_on");
    CHECK_EQ_INT(dt_look("lights"), DECK_LOOK_ON);
    int x, y;
    dt_centre("lights", &x, &y);
    deck_core_touch_down(x, y, 2000);
    CHECK_EQ_INT(dt_look("lights"), DECK_LOOK_PRESSED);
    deck_core_touch_up(x, y, 2050);
    CHECK_EQ_INT(dt_look("lights"), DECK_LOOK_ON);
}

/* ------------------------------------------------------------------------------------------------ pages */

/* root (4 x 4): folders "to1" -> f1, "to2" -> f2; f1 (3 x 3): "a1" -> f1, "a2" -> f2; f2: "b1" -> f1, "b2" -> f2 */
static size_t stack_layout(uint8_t *buf, size_t cap, bool with_f2)
{
    m80_cbor_writer_t w;
    m80_cbor_writer_init(&w, buf, cap);
    m80_cbor_map_begin(&w);
    m80_cbor_kv_uint(&w, "v", 1);
    m80_cbor_put_text(&w, "pages");
    m80_cbor_array_begin(&w);
    static const char *const P[] = {"root", "f1", "f2"};
    for (int p = 0; p < (with_f2 ? 3 : 2); p++) {
        m80_cbor_map_begin(&w);
        m80_cbor_kv_text(&w, "id", P[p]);
        m80_cbor_kv_uint(&w, "cols", p ? 3 : 4);
        m80_cbor_kv_uint(&w, "rows", p ? 3 : 4);
        m80_cbor_put_text(&w, "buttons");
        m80_cbor_array_begin(&w);
        for (int b = 0; b < 2; b++) {
            char id[8];
            snprintf(id, sizeof id, "%s%d", p == 0 ? "to" : p == 1 ? "a" : "b", b + 1);
            m80_cbor_map_begin(&w);
            m80_cbor_kv_text(&w, "id", id);
            m80_cbor_kv_uint(&w, "x", (uint64_t)(1 + b));
            m80_cbor_kv_uint(&w, "y", 1);
            m80_cbor_kv_text(&w, "kind", "folder");
            m80_cbor_kv_text(&w, "target", P[1 + b]);
            m80_cbor_map_end(&w);
        }
        m80_cbor_array_end(&w);
        m80_cbor_map_end(&w);
    }
    m80_cbor_array_end(&w);
    m80_cbor_map_end(&w);
    return (size_t)m80_cbor_writer_finish(&w);
}

static void stack_is(const char *const *ids, int n)
{
    static uint8_t buf[4096];
    m80_cbor_writer_t w;
    m80_cbor_writer_init(&w, buf, sizeof buf);
    deck_core_dbg(&w);
    int len = m80_cbor_writer_finish(&w);
    m80_cbor_item_t top, st, it;
    CHECK(len > 0 && m80_cbor_parse(buf, (size_t)len, &top));
    CHECK(m80_cbor_map_get(top, "stack", &st));
    CHECK_EQ_INT(m80_cbor_count(st), n);
    for (int i = 0; i < n; i++) {
        char s[40];
        CHECK(m80_cbor_array_at(st, (size_t)i, &it) && m80_cbor_get_text_buf(it, s, sizeof s));
        CHECK_STR(s, ids[i]);
    }
    CHECK(m80_cbor_map_get(top, "page", &it));
    char s[40];
    CHECK(m80_cbor_get_text_buf(it, s, sizeof s));
    CHECK_STR(s, ids[n - 1]);
}

static void test_folder_stack(void)
{
    static uint8_t lay[1024], lay2[1024];
    size_t n = stack_layout(lay, sizeof lay, true), n2 = stack_layout(lay2, sizeof lay2, false);
    dt_fresh();
    deck_core_set_attached(true, 0);
    dt_activate(lay, n, 0);
    deck_core_set_attached(true, 0);
    CHECK_EQ_INT(dt_rec.n_pages, 1);                   /* once after the activation */
    CHECK_STR(dt_rec.pages[0], "root");
    stack_is((const char *[]){"root"}, 1);
    dt_tap("to1", 100, 30);                             /* open */
    stack_is((const char *[]){"root", "f1"}, 2);
    CHECK_STR(dt_rec.pages[1], "f1");
    dt_tap("a2", 200, 30);                              /* f1's folder to f2 */
    stack_is((const char *[]){"root", "f1", "f2"}, 3);
    dt_tap("", 300, 30);                                /* Back returns to the page it was opened from */
    stack_is((const char *[]){"root", "f1"}, 2);
    CHECK_STR(dt_rec.pages[3], "f1");
    /* host PAGE: the page shown changes nothing; a missing id changes nothing; others open as folder pages */
    int sent = dt_rec.n_pages;
    deck_core_host_page("f1", 400);
    deck_core_host_page("nope", 400);
    CHECK_EQ_INT(dt_rec.n_pages, sent);
    stack_is((const char *[]){"root", "f1"}, 2);
    deck_core_host_page("f2", 500);
    stack_is((const char *[]){"root", "f1", "f2"}, 3);
    CHECK_EQ_INT(dt_rec.n_pages, sent + 1);            /* a host PAGE applied is told back */
    deck_core_host_page("root", 600);                   /* the first page closes every folder */
    stack_is((const char *[]){"root"}, 1);
    /* 16 entries at most: opening a 17th forgets the oldest above the root */
    for (int i = 0; i < 15; i++) deck_core_host_page(i % 2 ? "f2" : "f1", 700u + (uint32_t)i);
    stack_is((const char *[]){"root", "f1", "f2", "f1", "f2", "f1", "f2", "f1", "f2", "f1", "f2", "f1", "f2", "f1",
                              "f2", "f1"}, 16);
    deck_core_host_page("f2", 800);
    stack_is((const char *[]){"root", "f2", "f1", "f2", "f1", "f2", "f1", "f2", "f1", "f2", "f1", "f2", "f1", "f2",
                              "f1", "f2"}, 16);
    /* an activation keeps the page shown with the entries that still exist; drops it when it is gone */
    deck_core_host_page("root", 900);
    dt_tap("to1", 1000, 30);
    dt_tap("a2", 1100, 30);
    stack_is((const char *[]){"root", "f1", "f2"}, 3);
    dt_activate(lay, n, 1200);                          /* identical: nothing moves */
    stack_is((const char *[]){"root", "f1", "f2"}, 3);
    deck_core_host_page("f1", 1300);
    stack_is((const char *[]){"root", "f1", "f2", "f1"}, 4);
    dt_clear();
    dt_activate(lay2, n2, 1400);                        /* f2 is gone: f1 (shown) stays, with the entries left */
    stack_is((const char *[]){"root", "f1", "f1"}, 3);
    deck_core_set_attached(true, 1400);
    CHECK_EQ_INT(dt_rec.n_pages, 1);
    CHECK_STR(dt_rec.pages[0], "f1");
    deck_core_host_page("f2", 1500);                    /* (no such page now) */
    dt_tap("", 1600, 30);
    stack_is((const char *[]){"root", "f1"}, 2);
    deck_core_host_page("root", 1700);
    dt_activate(lay, n, 1800);
    dt_tap("to2", 1900, 30);
    stack_is((const char *[]){"root", "f2"}, 2);
    dt_activate(lay2, n2, 2000);                        /* the page shown is gone: the first page */
    stack_is((const char *[]){"root"}, 1);
    /* a folder whose target is unusable does nothing; another layout resets to its first page */
    dt_activate(SEC, 2100);
    stack_is((const char *[]){"main"}, 1);
}

static void test_layout_gen_and_identical_activation(void)
{
    dt_fresh();
    deck_core_frame(&dt_frame);
    uint32_t g0 = dt_frame.layout_gen;
    dt_activate_status(PROFILE_SECTION_ABSENT, 0);      /* no layout to no layout: nothing to repaint */
    dt_activate_status(PROFILE_SECTION_NONE, 0);
    deck_core_frame(&dt_frame);
    CHECK_EQ_INT(dt_frame.layout_gen, g0);
    dt_activate(SEC, 0);
    deck_core_frame(&dt_frame);
    CHECK(dt_frame.layout_gen != g0);
    uint32_t g1 = dt_frame.layout_gen;
    dt_activate(SEC, 10);                               /* identical: no full repaint */
    deck_core_frame(&dt_frame);
    CHECK_EQ_INT(dt_frame.layout_gen, g1);
    dt_tap("more", 20, 30);                             /* a folder change: one */
    deck_core_frame(&dt_frame);
    CHECK(dt_frame.layout_gen != g1);
    uint32_t g2 = dt_frame.layout_gen;
    dt_activate_status(PROFILE_SECTION_ABSENT, 30);     /* the layout goes */
    deck_core_frame(&dt_frame);
    CHECK(dt_frame.layout_gen != g2);
}

static void test_dbg(void)
{
    boot_example();
    state_vec("deck_state_set_full");
    dt_tap("term", 1000, 50);
    static uint8_t buf[4096];
    m80_cbor_writer_t w;
    m80_cbor_writer_init(&w, buf, sizeof buf);
    deck_core_dbg(&w);
    int len = m80_cbor_writer_finish(&w);
    m80_cbor_item_t top, it, t;
    CHECK(len > 0 && m80_cbor_parse(buf, (size_t)len, &top));
    char s[64];
    uint64_t u;
    bool b;
    CHECK(m80_cbor_map_get(top, "why", &it) && it.p[0] == 0xF6);
    CHECK(m80_cbor_map_get(top, "view", &it) && m80_cbor_get_text_buf(it, s, sizeof s));
    CHECK_STR(s, "grid");
    CHECK(m80_cbor_map_get(top, "attached", &it) && m80_cbor_get_bool(it, &b) && b);
    CHECK(m80_cbor_map_get(top, "pages", &it) && m80_cbor_get_uint(it, &u) && u == 2);
    CHECK(m80_cbor_map_get(top, "press", &it) && m80_cbor_get_uint(it, &u) && u == 1);
    CHECK(m80_cbor_map_get(top, "inputs", &it) && m80_cbor_get_uint(it, &u) && u == 2);
    CHECK(m80_cbor_map_get(top, "acks", &it) && m80_cbor_get_uint(it, &u) && u == 0);
    CHECK(m80_cbor_map_get(top, "icons_removed", &it) && m80_cbor_get_uint(it, &u) && u == 0);
    CHECK(m80_cbor_map_get(top, "waiting", &it) && m80_cbor_count(it) == 1);
    CHECK(m80_cbor_array_at(it, 0, &t));
    CHECK(m80_cbor_map_get(t, "button", &it) && m80_cbor_get_text_buf(it, s, sizeof s));
    CHECK_STR(s, "term");
    CHECK(m80_cbor_map_get(top, "tiles", &it) && m80_cbor_count(it) == 7);
    CHECK(m80_cbor_array_at(it, 0, &t)); /* mute, with the full STATE_SET */
    CHECK(m80_cbor_map_get(t, "id", &it) && m80_cbor_get_text_buf(it, s, sizeof s));
    CHECK_STR(s, "mute");
    CHECK(m80_cbor_map_get(t, "label", &it) && m80_cbor_get_text_buf(it, s, sizeof s));
    CHECK_STR(s, "Muted");
    CHECK(m80_cbor_map_get(t, "badge", &it) && m80_cbor_get_text_buf(it, s, sizeof s));
    CHECK_STR(s, "3");
    CHECK(m80_cbor_map_get(t, "progress", &it) && m80_cbor_get_uint(it, &u) && u == 40);
    CHECK(m80_cbor_map_get(t, "kind", &it) && m80_cbor_get_text_buf(it, s, sizeof s));
    CHECK_STR(s, "push");
    CHECK(m80_cbor_map_get(t, "look", &it) && m80_cbor_get_text_buf(it, s, sizeof s));
    CHECK_STR(s, "idle");
    CHECK(m80_cbor_map_get(t, "icon", &it) && m80_cbor_get_text_buf(it, s, sizeof s));
    CHECK_STR(s, "missing");                            /* not drawn yet */
    deck_core_set_icon_state(0, DECK_ICON_GLYPH);
    deck_core_count_removed(3);
    m80_cbor_writer_init(&w, buf, sizeof buf);
    deck_core_dbg(&w);
    len = m80_cbor_writer_finish(&w);
    CHECK(len > 0 && m80_cbor_parse(buf, (size_t)len, &top));
    CHECK(m80_cbor_map_get(top, "tiles", &it) && m80_cbor_array_at(it, 0, &t));
    CHECK(m80_cbor_map_get(t, "icon", &it) && m80_cbor_get_text_buf(it, s, sizeof s));
    CHECK_STR(s, "glyph");
    CHECK(m80_cbor_map_get(top, "icons_removed", &it) && m80_cbor_get_uint(it, &u) && u == 3);
    /* without a layout */
    dt_activate_status(PROFILE_SECTION_ABSENT, 2000);
    m80_cbor_writer_init(&w, buf, sizeof buf);
    deck_core_dbg(&w);
    len = m80_cbor_writer_finish(&w);
    CHECK(len > 0 && m80_cbor_parse(buf, (size_t)len, &top));
    CHECK(m80_cbor_map_get(top, "why", &it) && m80_cbor_get_text_buf(it, s, sizeof s));
    CHECK_STR(s, "no_section");
    CHECK(m80_cbor_map_get(top, "view", &it) && m80_cbor_get_text_buf(it, s, sizeof s));
    CHECK_STR(s, "no_layout");
    CHECK(m80_cbor_map_get(top, "page", &it) && it.p[0] == 0xF6);
    CHECK(m80_cbor_map_get(top, "tiles", &it) && m80_cbor_count(it) == 0);
    CHECK(m80_cbor_map_get(top, "pages", &it) && m80_cbor_get_uint(it, &u) && u == 0);
    CHECK_EQ_INT(dt_rec.locks, 0);                      /* every lock released */
}


/* ------------------------------------------------------------------------------------------------ the queue full */

static void test_input_not_queued(void)
{
    uint32_t lost_inputs, lost_presses;
    /* the down cannot be queued: nothing of the press reaches the host; the tile still presses and releases; its run
     * event (the up) waits: no reply at 5 s, the failed flash -- never an acknowledged look */
    boot_example();
    dt_rec.refuse_inputs = 1;
    int x, y;
    dt_centre("term", &x, &y);
    deck_core_touch_down(x, y, 1000);
    CHECK_EQ_INT(dt_look("term"), DECK_LOOK_PRESSED);  /* the pressed look at once, all the same */
    deck_core_touch_up(x, y, 1100);
    CHECK_EQ_INT(dt_rec.n_inputs, 0);
    CHECK_EQ_INT(dt_rec.refused_inputs, 1);             /* the up was not even offered */
    CHECK_EQ_INT(dt_look("term"), DECK_LOOK_IDLE);
    deck_core_lost(&lost_inputs, &lost_presses);
    CHECK_EQ_INT(lost_inputs, 2);
    CHECK_EQ_INT(lost_presses, 1);
    deck_core_tick(6099);
    CHECK_EQ_INT(dt_rec.n_toasts, 0);
    CHECK_EQ_INT(dt_look("term"), DECK_LOOK_IDLE);
    deck_core_tick(6100);
    CHECK_EQ_INT(dt_look("term"), DECK_LOOK_ACK_FAILED);
    toast_is(0, DECK_TOAST_FAILED, "Terminal", DECK_TEXT_FAILED, DECK_STR_NO_REPLY);
    /* the next press is whole again (a new press id) */
    dt_clear();
    dt_tap("term", 7000, 50);
    CHECK_EQ_INT(dt_rec.n_inputs, 2);
    CHECK_EQ_INT(dt_rec.inputs[0].press, 2);
    CHECK_EQ_INT(dt_rec.inputs[1].ev, DECK_EV_UP);

    /* the down went out, the long could not: no up after it (the host never sees an up whose long it missed); the
     * long was the run event: no reply 5 s after it */
    boot_example();
    deck_core_touch_down(x, y, 1000);
    dt_rec.refuse_inputs = 1;
    deck_core_tick(1500);
    CHECK_EQ_INT(dt_look("term"), DECK_LOOK_LONG);
    deck_core_touch_up(x, y, 1700);
    CHECK_EQ_INT(dt_rec.n_inputs, 1);
    CHECK_EQ_INT(dt_rec.inputs[0].ev, DECK_EV_DOWN);
    deck_core_tick(6499);
    CHECK_EQ_INT(dt_rec.n_toasts, 0);
    deck_core_tick(6500);
    toast_is(0, DECK_TOAST_FAILED, "Terminal", DECK_TEXT_FAILED, DECK_STR_NO_REPLY);
    /* an ACK of that press, should one come after all (the host saw its down only, so it ran nothing): ignored */
    ack("term", 1, true, false, NULL, 6600);
    CHECK_EQ_INT(dt_look("term"), DECK_LOOK_ACK_FAILED);

    /* the up could not be queued: no reply as well */
    boot_example();
    deck_core_touch_down(x, y, 1000);
    dt_rec.refuse_inputs = 1;
    deck_core_touch_up(x, y, 1080);
    CHECK_EQ_INT(dt_rec.n_inputs, 1);
    deck_core_tick(6080);
    toast_is(0, DECK_TOAST_FAILED, "Terminal", DECK_TEXT_FAILED, DECK_STR_NO_REPLY);
    /* a cancel that cannot be queued just ends the press */
    boot_example();
    deck_core_touch_down(x, y, 1000);
    dt_rec.refuse_inputs = 1;
    deck_core_touch_move(x + 300, y, 1050);
    CHECK_EQ_INT(dt_rec.n_inputs, 1);
    deck_core_tick(20000);
    CHECK_EQ_INT(dt_rec.n_toasts, 0);                   /* no run event: nothing waits */
    CHECK_EQ_INT(dt_rec.locks, 0);
}

static void test_page_not_queued_is_offered_again(void)
{
    boot_example();
    dt_rec.refuse_pages = 1;
    dt_tap("more", 100, 30);                            /* opens media: its PAGE cannot be queued */
    CHECK_EQ_INT(dt_rec.n_pages, 0);
    CHECK_EQ_INT(dt_rec.refused_pages, 1);
    deck_core_set_attached(true, 200);                  /* the next link tick */
    CHECK_EQ_INT(dt_rec.n_pages, 1);
    CHECK_STR(dt_rec.pages[0], "media");
    deck_core_set_attached(true, 300);
    CHECK_EQ_INT(dt_rec.n_pages, 1);                    /* once */
}

TT_SUITE(run_deck_core_tests, 1000)
{
    RUN(test_views);
    RUN(test_press_timing_and_ids);
    RUN(test_no_input_for_folder_back_unavailable);
    RUN(test_quick_ok_flash_no_toast);
    RUN(test_running_then_finished);
    RUN(test_failed_with_and_without_reason);
    RUN(test_no_reply_after_5s_and_late_ack_ignored);
    RUN(test_unknown_press_and_ninth_wait);
    RUN(test_waits_forgotten_at_activation_and_link_loss);
    RUN(test_flash_while_held_returns_to_pressed);
    RUN(test_live_state_vectors);
    RUN(test_toggle_follows_state_set_only);
    RUN(test_folder_stack);
    RUN(test_layout_gen_and_identical_activation);
    RUN(test_dbg);
    RUN(test_input_not_queued);
    RUN(test_page_not_queued_is_offered_again);
}
