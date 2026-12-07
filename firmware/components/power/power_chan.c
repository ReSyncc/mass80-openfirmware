/*
 * Channel 6 (power): the device side of docs/contracts/power/channel.md -- with docs/contracts/gaps1/ "Row 6" (POLICY_SET
 * and POLICY_GET carry the user's `brightness`) and "Row 9" (method 7 REFRESH) -- plus the link-task hooks that drive
 * the state machine's timers (M80_TICK) and drop the previous host's word on a new session (M80_ON_HELLO).
 *
 * Runs on the link task. Portable (host-tested through the registry, against the golden vectors).
 */
#include <string.h>
#include "m80_reg.h"
#include "hello_codec.h"
#include "power_core.h"

static int on_user_state(const m80_msg_t *m, m80_reply_t *r)
{
    m80_cbor_item_t v;
    const char *s;
    size_t n;
    power_user_t u;
    uint64_t idle_s = 0;
    if (m80_cbor_type(m->body) != M80_CBOR_MAP || !m80_cbor_map_get(m->body, "state", &v) ||
        !m80_cbor_get_text(v, &s, &n) || !power_user_parse(s, n, &u)) {
        r->err_msg = "state";
        return M80_ERR_BAD_PAYLOAD; /* ignored for an EVT (the normal case) */
    }
    if (m80_cbor_map_get(m->body, "idle_s", &v) && !m80_cbor_get_uint(v, &idle_s)) {
        r->err_msg = "idle_s";
        return M80_ERR_BAD_PAYLOAD;
    }
    power_core_user_state(u, idle_s > UINT32_MAX ? UINT32_MAX : (uint32_t)idle_s);
    if (m->kind == M80_KIND_REQ) { /* USER_STATE is an EVT; acknowledge if a host sends it as a REQ */
        m80_cbor_map_begin(&r->w);
        m80_cbor_map_end(&r->w);
    }
    return 0;
}

static int on_override(const m80_msg_t *m, m80_reply_t *r)
{
    m80_cbor_item_t v;
    char mode[8];
    uint64_t for_s = 0;
    power_ovr_t o;
    if (m80_cbor_type(m->body) != M80_CBOR_MAP || !m80_cbor_map_get(m->body, "mode", &v) ||
        !m80_cbor_get_text_buf(v, mode, sizeof mode)) {
        r->err_msg = "mode";
        return M80_ERR_BAD_PAYLOAD;
    }
    if (strcmp(mode, "awake") == 0) o = POWER_OVR_AWAKE;
    else if (strcmp(mode, "sleep") == 0) o = POWER_OVR_SLEEP;
    else if (strcmp(mode, "none") == 0) o = POWER_OVR_NONE;
    else {
        r->err_msg = "mode";
        return M80_ERR_BAD_PAYLOAD;
    }
    /* for_s: optional; absent (or null) = until "none" */
    if (m80_cbor_map_get(m->body, "for_s", &v) && !(v.n == 1 && v.p[0] == 0xF6) &&
        (!m80_cbor_get_uint(v, &for_s) || for_s > 30u * 86400)) {
        r->err_msg = "for_s";
        return M80_ERR_BAD_PAYLOAD;
    }
    power_core_override(o, (uint32_t)for_s);
    m80_cbor_map_begin(&r->w);
    m80_cbor_map_end(&r->w);
    return 0;
}

static int on_history(const m80_msg_t *m, m80_reply_t *r)
{
    static power_sm_t snap; /* link task only */
    power_core_snapshot(&snap);
    /* keep the reply within the peer's negotiated frame size (256 at the least): <= 52 bytes per event */
    unsigned max = POWER_HISTORY_LEN;
    if (m->link) {
        const unsigned room = m->link->peer_max_frame > 64 ? m->link->peer_max_frame - 64u : 0u;
        if (room / 52 < max) max = room / 52;
    }
    power_history_write(&r->w, &snap, max);
    return 0;
}

static int power_handler(void *ctx, const m80_msg_t *m, m80_reply_t *r)
{
    (void)ctx;
    if (m->method == POWER_M_USER_STATE) return on_user_state(m, r);
    if (m->kind != M80_KIND_REQ) return 0; /* no other host EVTs exist */
    switch (m->method) {
    case POWER_M_POLICY_SET: {
        const char *msg = NULL;
        const int rc = power_core_set_policy_cbor(m->body, &msg);
        if (rc) {
            r->err_msg = msg;
            return rc;
        }
        m80_cbor_map_begin(&r->w);
        m80_cbor_map_end(&r->w);
        return 0;
    }
    case POWER_M_POLICY_GET: power_core_policy_write(&r->w); return 0; /* with the level in force */
    case POWER_M_OVERRIDE: return on_override(m, r);
    case POWER_M_HISTORY: return on_history(m, r);
    case POWER_M_REFRESH: { /* any payload (a map is ignored); answered at once, the pass runs on */
        const char *msg = NULL;
        const int rc = power_core_refresh(&msg);
        if (rc) {
            r->err_msg = msg;
            return rc;
        }
        m80_cbor_map_begin(&r->w);
        m80_cbor_map_end(&r->w);
        return 0;
    }
    default: return M80_ERR_UNKNOWN_METHOD; /* DISPLAY (4) is device -> host only */
    }
}
M80_CHANNEL(power, .chan = POWER_CHAN, .name = "power", .handler = power_handler, .cap = "power");

/* Timers: inactivity, touch window, override expiry, host heartbeat loss. Link task, every ~100 ms. */
static void power_tick(m80_link_t *link, uint32_t now_ms)
{
    (void)link;
    (void)now_ms; /* the platform's 64-bit clock is used instead (never wraps) */
    power_core_tick();
}
M80_TICK(power_tick, 1000, power_tick);

/* A new host session: what the previous host said no longer holds (KVM switch, service restart). */
static void power_hello(m80_link_t *link, const struct m80_hello_req *req)
{
    (void)link;
    (void)req;
    power_core_hello();
}
M80_ON_HELLO(power_hello, 1000, power_hello);
