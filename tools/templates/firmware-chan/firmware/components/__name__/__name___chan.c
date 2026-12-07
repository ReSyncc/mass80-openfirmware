/*
 * Channel @chan@ (@name@): the device side of docs/contracts/@name@/channel.md.
 *
 * As scaffolded, every request is answered ERR 1 "unknown method", events are ignored and no HELLO capability is
 * advertised, so nothing changes for a host. Implement the contract's methods, then add .cap = "@name@" to the
 * registration so hosts see the channel in HELLO "caps" (listed in ascending channel order).
 *
 * The handler runs on the link task, like the M80_TICK and M80_ON_HELLO hooks: state shared only with those needs
 * no lock. State the UI (LVGL task) reads needs one (or copies behind a mutex, like appstate).
 */
#include "m80_reg.h"

/* method numbers, from the contract:  enum { @NAME@_GET = 1, @NAME@_SET = 2 }; */

static int @name@_handler(void *ctx, const m80_msg_t *m, m80_reply_t *r)
{
    (void)ctx;
    (void)r;
    if (m->kind != M80_KIND_REQ) return 0; /* host EVTs: none handled yet (the return value of an EVT is ignored) */
    switch (m->method) {
    /* case @NAME@_GET:
     *     reply: write one CBOR item to r->w (m80_cbor_map_begin, m80_cbor_kv_uint, ..., m80_cbor_map_end; the
     *            request body is m->body, read with m80_cbor_map_get/m80_cbor_get_*) and return 0;
     *     error: optionally set r->err_msg and return M80_ERR_BAD_PAYLOAD, M80_ERR_BUSY, ... (m80_frame.h) */
    default:
        return M80_ERR_UNKNOWN_METHOD;
    }
}
M80_CHANNEL(@name@, .chan = @chan@, .name = "@name@", .handler = @name@_handler);
