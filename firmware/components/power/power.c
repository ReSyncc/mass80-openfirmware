/*
 * power -- the end of start-up for the display power state machine. Contract: docs/contracts/power/.
 *
 * The state machine starts at power's boot hook (power_esp.c, M80_PHASE_SETTINGS), while the start-up screen is up
 * (components/boot): the UI is built and the link is opened after it, and a slow card or profile recovery can take
 * seconds. Its inactivity timers must not count that time -- the start-up screen is activity while it shows -- so
 * they run from the end of start-up: this hook is the last thing before the link task starts and the start-up
 * screen cuts to Home (main.c: M80_PHASE_LINK, m80_link_esp_run, boot_finish). Nothing evaluates the timers before it
 * (they tick on the link task); a touch during start-up is activity on its own.
 *
 * Portable (no ESP-IDF or LVGL headers). The rule itself is power_sm_started (host-tested in test_host/).
 */
#include "m80_reg.h"
#include "power_core.h"

static void power_start(m80_link_t *link)
{
    (void)link;
    power_core_started();
}
M80_INIT(power_start, M80_PHASE_LINK, 9000, power_start); /* after every other link hook (profile's boot check: 500) */
