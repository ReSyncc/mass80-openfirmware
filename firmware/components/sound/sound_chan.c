/*
 * Channel 9 (sound): the device side of docs/contracts/sound/channel.md, with the HELLO capability "sound".
 *
 *   1 STATE         host -> device REQ: the sound state (sound_core_state: the device rules) -> {} | ERR 2 "<key>"
 *   2 SET_VOLUME    device -> host REQ: sent by sound_core_tick (the volume band); arriving here: ERR 1
 *   3 SET_MUTE      device -> host REQ (the output's mute button); arriving here: ERR 1
 *   4 SET_MIC_MUTE  device -> host REQ (the microphone's pill); arriving here: ERR 1
 *
 * The handler runs on the link task, like the tick and the HELLO hook (sound_esp.c). Portable: host-tested.
 */
#include "m80_reg.h"
#include "sound_core.h"

static int sound_handler(void *ctx, const m80_msg_t *m, m80_reply_t *r)
{
    (void)ctx;
    if (m->kind != M80_KIND_REQ) return 0; /* host EVTs: none defined */
    if (m->method != SOUND_M_STATE) return M80_ERR_UNKNOWN_METHOD;
    const char *bad = NULL;
    const int e = sound_core_state(m->body, &bad);
    if (e) {
        r->err_msg = bad;
        return e;
    }
    m80_cbor_map_begin(&r->w);
    m80_cbor_map_end(&r->w);
    return 0;
}
M80_CHANNEL(sound, .chan = SOUND_CHAN, .name = "sound", .handler = sound_handler, .cap = "sound");
