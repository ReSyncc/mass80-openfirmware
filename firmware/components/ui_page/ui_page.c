/*
 * ui_page -- the page the keyboard shows now (docs/contracts/gaps1/README.md "Row 3", device side):
 *
 *   GET ui.page          the .name of the pager page shown now (a sub-page counts as its page; overlays and the display
 *                        being off do not change it): the appstate UI text "screen" the pager publishes, "" only before
 *                        the UI has started. No .set: SET ui.page is ERR 4 "unknown key". dbg.screen stays as it is.
 *   PAGE_SHOWN (EVT 9)   {"page"} from the link task's tick within 200 ms of a change while a session is live
 *                        (appstate_linked); the rules are ui_page_core.c's.
 */
#include <stdint.h>
#include "appstate.h"
#include "m80_reg.h"
#include "ui_page_core.h"
#include "ui_screen.h"

#define CONTROL_PAGE_SHOWN 9

M80_SETTING(ui_page, .key = "ui.page", .get = ui_get_text_setting, .ctx = (void *)"screen");

static ui_page_state_t s_page; /* link task */

static void ui_page_tick(m80_link_t *link, uint32_t now_ms)
{
    (void)now_ms;
    char page[UI_PAGE_NAME_MAX] = "";
    appstate_get_ui_text("screen", page, sizeof page);
    if (!ui_page_step(&s_page, page, appstate_linked())) return;
    uint8_t buf[32];
    const int n = ui_page_payload(page, buf, sizeof buf);
    if (!link) link = m80_reg_link();
    if (link && n > 0) m80_link_send_evt(link, M80_CH_CONTROL, CONTROL_PAGE_SHOWN, buf, (size_t)n);
}
M80_TICK(ui_page_tick, 1200, ui_page_tick);
