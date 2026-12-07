/*
 * appstate_rx_age_ms(), the contact seam power-fw2 reads for D2 (docs/contracts/power/README.md "Overrides and lost
 * contact", "Follow-up lanes" item 2): UINT32_MAX before any frame, then the ms since the last valid frame, which
 * appstate_note_rx() (every valid frame, services_on_rx) and a HELLO (appstate_set_host) refresh.
 *
 * Built as its own binary against fakes of FreeRTOS and esp_timer (test_host/host.mk), so appstate.c and its fakes
 * stay out of the shared host_tests binary (whose suites may fake appstate functions themselves).
 */
#include <stdint.h>
#include "tiny_test.h"
#include "appstate.h"

static int64_t g_now_us;
int64_t esp_timer_get_time(void) { return g_now_us; }
static void at_ms(int64_t ms) { g_now_us = ms * 1000; }

static void test_rx_age_is_never_before_any_frame(void)
{
    appstate_init();
    at_ms(5000);
    CHECK(appstate_rx_age_ms() == UINT32_MAX);
    at_ms(500000);
    CHECK(appstate_rx_age_ms() == UINT32_MAX);
    CHECK(!appstate_linked());
}

static void test_rx_age_counts_from_the_last_frame(void)
{
    at_ms(1000000);
    appstate_note_rx();
    CHECK_EQ_INT(appstate_rx_age_ms(), 0);
    at_ms(1000000 + 89999);
    CHECK_EQ_INT(appstate_rx_age_ms(), 89999);
    at_ms(1000000 + 90000);
    CHECK_EQ_INT(appstate_rx_age_ms(), 90000); /* power-fw2: a link override ends here (POWER_CONTACT_MS) */
    appstate_note_rx();                       /* any frame, any channel, is contact */
    CHECK_EQ_INT(appstate_rx_age_ms(), 0);
    g_now_us += 1500;                         /* sub-ms rounds down */
    CHECK_EQ_INT(appstate_rx_age_ms(), 1);
}

static void test_rx_age_hello_is_contact(void)
{
    at_ms(2000000);
    CHECK_EQ_INT(appstate_rx_age_ms(), 2000000 - 1000000 - 90000);
    const uint8_t id[APPSTATE_HOST_ID_LEN] = { 1, 2, 3 };
    appstate_set_host("m80d", "1.0", id, "Work Mac");
    CHECK_EQ_INT(appstate_rx_age_ms(), 0);
    CHECK(appstate_linked());
    at_ms(2000000 + APPSTATE_LINK_TIMEOUT_MS);
    CHECK(!appstate_linked());                /* the 15 s link window is separate from contact */
    CHECK_EQ_INT(appstate_rx_age_ms(), APPSTATE_LINK_TIMEOUT_MS);
}

static void test_rx_age_saturates_below_never(void)
{
    at_ms(3000000);
    appstate_note_rx();
    at_ms(3000000 + 50LL * 24 * 3600 * 1000); /* 50 days: more than fits */
    CHECK(appstate_rx_age_ms() == UINT32_MAX - 1);
    at_ms(2999999);                           /* a clock behind the last frame never underflows */
    CHECK_EQ_INT(appstate_rx_age_ms(), 0);
}

TT_SUITE(run_appstate_rx_age_tests, 1000)
{
    RUN(test_rx_age_is_never_before_any_frame);
    RUN(test_rx_age_counts_from_the_last_frame);
    RUN(test_rx_age_hello_is_contact);
    RUN(test_rx_age_saturates_below_never);
}
