/*
 * ui_page core (docs/contracts/gaps1/README.md "Row 3"): PAGE_SHOWN follows a change of the page while linked, only the
 * last of several changes within one tick, nothing while not linked (and not later), nothing after a HELLO by itself or
 * for "" (before the UI); the payload is the golden frames' (gaps1_control_page_shown_evt, _settings_evt).
 */
#include <string.h>
#include "tiny_test.h"
#include "vectors.h"
#include "ui_page_core.h"

static void test_changes_while_linked_are_sent(void)
{
    ui_page_state_t s;
    memset(&s, 0, sizeof s);
    CHECK(!ui_page_step(&s, "", false));     /* before the UI: nothing */
    CHECK(!ui_page_step(&s, "home", false)); /* the UI started before the link: remembered, not sent */
    CHECK(!ui_page_step(&s, "home", true));  /* a HELLO by itself: the value did not change */
    CHECK(ui_page_step(&s, "stats", true));  /* a switch while linked */
    CHECK(!ui_page_step(&s, "stats", true)); /* once */
    CHECK_STR(s.seen, "stats");
    CHECK_EQ_INT(s.sent, 1);
}

static void test_changes_while_not_linked_are_not_sent_later(void)
{
    ui_page_state_t s;
    memset(&s, 0, sizeof s);
    CHECK(ui_page_step(&s, "home", true)); /* the first value seen while linked is a change: sent */
    CHECK(!ui_page_step(&s, "settings", false));
    CHECK(!ui_page_step(&s, "settings", true)); /* the link comes back: the earlier change is not sent */
    CHECK(ui_page_step(&s, "home", true));
    CHECK(!ui_page_step(&s, NULL, false));      /* (a missing value counts as "") */
    CHECK(!ui_page_step(&s, "", true));
}

static void test_payload_is_the_vector(void)
{
    uint8_t b[32];
    const golden_vec_t *v = golden_find("gaps1_control_page_shown_evt");
    const golden_vec_t *w = golden_find("gaps1_control_page_shown_settings_evt");
    CHECK(v != NULL && w != NULL);
    CHECK_EQ_INT(v->chan, 0);
    CHECK_EQ_INT(v->kind, 2);
    CHECK_EQ_INT(v->method, 9);
    int n = ui_page_payload("stats", b, sizeof b);
    CHECK_MEM(b, (size_t)n, v->payload, v->payload_len);
    n = ui_page_payload("settings", b, sizeof b);
    CHECK_MEM(b, (size_t)n, w->payload, w->payload_len);
    CHECK_EQ_INT(ui_page_payload("stats", b, 4), -1);
}

TT_SUITE(run_ui_page_tests, 1000)
{
    RUN(test_changes_while_linked_are_sent);
    RUN(test_changes_while_not_linked_are_not_sent_later);
    RUN(test_payload_is_the_vector);
}
