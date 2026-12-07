/*
 * @name@ -- <one line: what this feature does on the device>. Contract: docs/contracts/@name@/.
 *
 * Everything the feature adds registers itself from this component (firmware/components/m80reg/include/m80_reg.h);
 * no file outside firmware/components/@name@/ changes. As scaffolded it does nothing observable.
 *
 * Portable C here (no ESP-IDF or LVGL headers) is compiled into the host unit tests as well: test_host/host.mk
 * takes every .c at the root of this component. Once you add ESP-IDF- or LVGL-only files (a screen, a driver),
 * list the portable files in host.mk instead.
 */
#include "m80_reg.h"

/* Boot hook: once, after every channel is registered and before the link task handles anything. Other phases:
 * M80_PHASE_SETTINGS (NVS loaded), M80_PHASE_UI (UI built, LVGL lock held). Order 1000 = after built-ins. */
static void @name@_start(m80_link_t *link)
{
    (void)link; /* keep it to send EVTs later (any task may call m80_link_send_evt); also m80_reg_link() */
}
M80_INIT(@name@_start, M80_PHASE_LINK, 1000, @name@_start);

/*
 * The other seams, all usable from any file of this component:
 *
 * Periodic work on the link task, at most every M80_TICK_MS (the task that runs channel handlers, so state shared
 * with your handler needs no lock; use now_ms for timing, never block):
 *     static void @name@_tick(m80_link_t *link, uint32_t now_ms) { ... }
 *     M80_TICK(@name@_tick, 1000, @name@_tick);
 *
 * Every accepted HELLO (new host session): reset per-session state. Do not send frames from it (they would precede
 * the HELLO response); send from the tick. Needs PRIV_REQUIRES services for hello_codec.h (the request fields).
 *     #include "hello_codec.h"
 *     static void @name@_hello(m80_link_t *link, const struct m80_hello_req *req) { ... }
 *     M80_ON_HELLO(@name@_hello, 1000, @name@_hello);
 *
 * A control GET/SET key (shorter than M80_SETTING_KEY_MAX; omit .set for a read-only key -> SET is ERR 4):
 *     static int get_x(void *ctx, const m80_msg_t *m, m80_reply_t *r) { m80_cbor_put_uint(&r->w, 1); return 0; }
 *     static int set_x(void *ctx, const m80_msg_t *m, m80_cbor_item_t value, m80_reply_t *r)
 *     {
 *         uint64_t v;
 *         if (!m80_cbor_get_uint(value, &v)) { r->err_msg = "x must be a uint"; return M80_ERR_BAD_PAYLOAD; }
 *         ...apply...
 *         return 0;   // reply {}
 *     }
 *     M80_SETTING(@name@_x, .key = "@name@.x", .get = get_x, .set = set_x);
 *
 * A screen (pager page + dock button), in its own file since LVGL is not host-compiled (e.g. screen_@name@.c, and
 * REQUIRES ui in CMakeLists.txt). Order: home 100, stats 200, features 300+:
 *     #include "ui_screen.h"
 *     static lv_obj_t *s_label;
 *     static void create(lv_obj_t *page) { s_label = ui_label(page, ui_font(UI_TYPE_TEXT_M), UI_TK_TEXT, ""); }
 *     static void refresh(void) { ui_label_update(s_label, "@NAME@", "@name@"); }   // "@name@" -> GET dbg.ui
 *     UI_SCREEN(@name@, .order = 300, .name = "@name@", .title = "@NAME@", .icon = LV_SYMBOL_LIST,
 *               .create = create, .refresh = refresh);
 *
 * A device channel: tools/new-feature.sh --chan N adds @name@_chan.c.
 */
