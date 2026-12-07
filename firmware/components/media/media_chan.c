/*
 * Channel 8 (media): the device side of docs/contracts/media/channel.md, with the HELLO capability "media".
 *
 *   1 STATE    host -> device REQ: the now-playing state (media_core_state: the device rules) -> {} | ERR 2 "<key>"
 *   2 COMMAND  device -> host REQ: sent by media_core_tick (a tap on the widget); a COMMAND arriving here is ERR 1
 *
 * The handler runs on the link task, like the tick and the HELLO hook (media_esp.c). Portable: host-tested.
 */
#include "m80_reg.h"
#include "media_core.h"

static int media_handler(void *ctx, const m80_msg_t *m, m80_reply_t *r)
{
    (void)ctx;
    if (m->kind != M80_KIND_REQ) return 0; /* host EVTs: none defined */
    if (m->method != MEDIA_M_STATE) return M80_ERR_UNKNOWN_METHOD;
    const char *bad = NULL;
    const int e = media_core_state(m->body, &bad);
    if (e) {
        r->err_msg = bad;
        return e;
    }
    m80_cbor_map_begin(&r->w);
    m80_cbor_map_end(&r->w);
    return 0;
}
M80_CHANNEL(media, .chan = MEDIA_CHAN, .name = "media", .handler = media_handler, .cap = "media");
