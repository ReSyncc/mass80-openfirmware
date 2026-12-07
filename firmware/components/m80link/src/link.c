#include "m80_link.h"
#include <string.h>
#include "m80_crc16.h"

static void lock(m80_link_t *l) { if (l->port.lock) l->port.lock(l->port.lock_ctx); }
static void unlock(m80_link_t *l) { if (l->port.unlock) l->port.unlock(l->port.lock_ctx); }
static uint32_t now_ms(m80_link_t *l) { return l->port.now_ms ? l->port.now_ms() : 0; }

/* Encode + write one frame. Caller must hold the lock (txbuf is shared). */
static int send_locked(m80_link_t *l, uint8_t chan, uint8_t kind, uint16_t seq, uint16_t method,
                       const uint8_t *payload, size_t plen)
{
    m80_hdr_t h = { M80_PROTO_VER, chan, kind, seq, method };
    int n = m80_frame_encode(&h, payload, plen, l->peer_max_frame, l->txbuf, sizeof l->txbuf);
    if (n < 0) {
        l->stats.tx_errors++;
        return n;
    }
    if (!l->port.write || l->port.write(l->port.write_ctx, l->txbuf, (size_t)n) < 0) {
        l->stats.tx_errors++;
        return M80_E_IO;   /* not M80_E_ARG: reply_send() must not turn a dropped reply into "exceeds max_frame" */
    }
    l->stats.tx_frames++;
    return M80_OK;
}

static int send(m80_link_t *l, uint8_t chan, uint8_t kind, uint16_t seq, uint16_t method,
                const uint8_t *payload, size_t plen)
{
    lock(l);
    int r = send_locked(l, chan, kind, seq, method, payload, plen);
    unlock(l);
    return r;
}

/* ERR payload {"code", "msg"}; returns its length or < 0. */
static int build_err(uint8_t *buf, size_t cap, int code, const char *msg)
{
    m80_cbor_writer_t w;
    m80_cbor_writer_init(&w, buf, cap);
    m80_cbor_map_begin(&w);
    m80_cbor_kv_uint(&w, "code", (uint64_t)code);
    char m[96];
    size_t ml = msg ? strlen(msg) : 0;
    if (ml >= sizeof m) ml = sizeof m - 1;
    if (ml) memcpy(m, msg, ml);
    m[ml] = 0;
    m80_cbor_kv_text(&w, "msg", m);
    m80_cbor_map_end(&w);
    return m80_cbor_writer_finish(&w);
}

int m80_link_send_err(m80_link_t *l, uint8_t chan, uint16_t seq, uint16_t method, int code, const char *msg)
{
    uint8_t buf[160];
    int n = build_err(buf, sizeof buf, code, msg);
    if (n < 0) return M80_E_SPACE;
    return send(l, chan, M80_KIND_ERR, seq, method, buf, (size_t)n);
}

int m80_link_reply(m80_link_t *l, uint8_t chan, uint16_t seq, uint16_t method, uint8_t kind,
                   const uint8_t *payload, size_t plen)
{
    if (kind != M80_KIND_RSP && kind != M80_KIND_ERR) return M80_E_ARG;
    int r = send(l, chan, kind, seq, method, payload, plen);
    if (r == M80_E_ARG && kind == M80_KIND_RSP) /* exceeds the peer's max_frame */
        return m80_link_send_err(l, chan, seq, method, M80_ERR_INTERNAL, "reply exceeds max_frame");
    return r;
}

/* ------------------------------------------------------------------ duplicate-request cache */

typedef struct {
    const m80_hdr_t *h;
    uint16_t crc;     /* over method (LE) + payload */
    uint16_t len;     /* request payload length */
} req_key_t;

static req_key_t req_key(const m80_hdr_t *h, const uint8_t *payload, size_t plen)
{
    const uint8_t m[2] = { (uint8_t)(h->method & 0xFF), (uint8_t)(h->method >> 8) };
    req_key_t k = { h, m80_crc16_update(m80_crc16(m, 2), payload, plen), (uint16_t)plen };
    return k;
}

static bool dedupe_live(m80_link_t *l, const m80_dedupe_entry_t *e)
{
    return e->used && (uint32_t)(now_ms(l) - e->at_ms) < M80_LINK_DEDUPE_WINDOW_MS;
}

/* A retried REQ (same chan, seq, method and payload) is answered with the remembered reply. */
static bool dedupe_replay(m80_link_t *l, const req_key_t *k)
{
    for (int i = 0; i < M80_LINK_DEDUPE_SLOTS; i++) {
        m80_dedupe_entry_t *e = &l->dedupe[i];
        if (dedupe_live(l, e) && e->chan == k->h->chan && e->seq == k->h->seq && e->method == k->h->method &&
            e->req_crc == k->crc && e->req_len == k->len) {
            l->stats.rx_replayed++;
            send(l, e->chan, e->kind, e->seq, e->method, e->payload, e->len);
            return true;
        }
    }
    return false;
}

static void dedupe_store(m80_link_t *l, const req_key_t *k, uint8_t kind, const uint8_t *p, size_t n)
{
    if (n > M80_LINK_DEDUPE_MAX_PAYLOAD) return;
    m80_dedupe_entry_t *e = &l->dedupe[l->dedupe_next];
    l->dedupe_next = (uint8_t)((l->dedupe_next + 1) % M80_LINK_DEDUPE_SLOTS);
    e->used = true;
    e->chan = k->h->chan;
    e->kind = kind;
    e->seq = k->h->seq;
    e->method = k->h->method;
    e->req_crc = k->crc;
    e->req_len = k->len;
    e->len = (uint16_t)n;
    e->at_ms = now_ms(l);
    if (n) memcpy(e->payload, p, n);
}

void m80_link_dedupe_clear(m80_link_t *l)
{
    memset(l->dedupe, 0, sizeof l->dedupe);
    l->dedupe_next = 0;
}

/* Reply to a REQ and remember the reply for retries. */
static void reply_send(m80_link_t *l, const req_key_t *k, uint8_t kind, const uint8_t *p, size_t n)
{
    const m80_hdr_t *h = k->h;
    int r = send(l, h->chan, kind, h->seq, h->method, p, n);
    if (r == M80_E_ARG && kind == M80_KIND_RSP) { /* exceeds the peer's max_frame */
        uint8_t buf[160];
        int en = build_err(buf, sizeof buf, M80_ERR_INTERNAL, "reply exceeds max_frame");
        if (en < 0) return;
        send(l, h->chan, M80_KIND_ERR, h->seq, h->method, buf, (size_t)en);
        dedupe_store(l, k, M80_KIND_ERR, buf, (size_t)en);
        return;
    }
    if (r == M80_OK) dedupe_store(l, k, kind, p, n);
}

static void reply_err(m80_link_t *l, const req_key_t *k, int code, const char *msg)
{
    uint8_t buf[160];
    int n = build_err(buf, sizeof buf, code, msg);
    if (n >= 0) reply_send(l, k, M80_KIND_ERR, buf, (size_t)n);
}

static const char *default_err_msg(int code)
{
    switch (code) {
    case M80_ERR_UNKNOWN_METHOD: return "unknown method";
    case M80_ERR_BAD_PAYLOAD: return "bad payload";
    case M80_ERR_BUSY: return "busy";
    case M80_ERR_NOT_FOUND: return "not found";
    case M80_ERR_DENIED: return "denied";
    case M80_ERR_NO_SPACE: return "no space";
    case M80_ERR_INTERNAL: return "internal error";
    case M80_ERR_UNSUPPORTED: return "unsupported";
    default: return "error";
    }
}

static void handle_reply(m80_link_t *l, const m80_hdr_t *h, const uint8_t *payload, size_t plen)
{
    m80_response_cb_t cb = NULL;
    void *ctx = NULL;
    lock(l);
    for (int i = 0; i < M80_LINK_MAX_PENDING; i++) {
        if (l->pending[i].used && l->pending[i].chan == h->chan && l->pending[i].seq == h->seq) {
            cb = l->pending[i].cb;
            ctx = l->pending[i].ctx;
            l->pending[i].used = false;
            break;
        }
    }
    unlock(l);
    if (cb) cb(ctx, h->kind, payload, plen);
    else l->stats.rx_unhandled++;
}

static void on_frame(void *arg, const m80_hdr_t *h, const uint8_t *payload, size_t plen)
{
    m80_link_t *l = (m80_link_t *)arg;
    l->stats.rx_frames++;
    if (l->port.on_rx) l->port.on_rx(l->port.on_rx_ctx, h);

    if (h->kind == M80_KIND_RSP || h->kind == M80_KIND_ERR) {
        handle_reply(l, h, payload, plen);
        return;
    }
    if (h->kind != M80_KIND_REQ && h->kind != M80_KIND_EVT) {
        l->stats.rx_unhandled++;
        return;
    }
    const bool is_req = h->kind == M80_KIND_REQ;
    const req_key_t key = req_key(h, payload, plen);
    if (is_req && dedupe_replay(l, &key)) return;

    m80_msg_t msg = {
        .link = l, .chan = h->chan, .kind = h->kind, .seq = h->seq, .method = h->method,
        .payload = payload, .plen = plen, .body = { NULL, 0 },
    };
    if (plen && !m80_cbor_parse(payload, plen, &msg.body)) {
        if (is_req) reply_err(l, &key, M80_ERR_BAD_PAYLOAD, "malformed CBOR");
        else l->stats.rx_unhandled++;
        return;
    }

    m80_handler_t fn = l->handlers[h->chan].fn;
    if (!fn) {
        if (is_req) reply_err(l, &key, M80_ERR_UNKNOWN_METHOD, "unknown channel");
        else l->stats.rx_unhandled++;
        return;
    }

    m80_reply_t reply;
    m80_cbor_writer_init(&reply.w, l->replybuf, sizeof l->replybuf);
    reply.err_msg = NULL;
    int code = fn(l->handlers[h->chan].ctx, &msg, &reply);
    if (!is_req || code == M80_REPLY_DEFERRED) return; /* deferred: m80_link_reply() follows */

    if (code == 0) {
        int n = m80_cbor_writer_finish(&reply.w);
        if (n < 0) {
            reply_err(l, &key, M80_ERR_INTERNAL, "reply too large");
            return;
        }
        reply_send(l, &key, M80_KIND_RSP, l->replybuf, (size_t)n);
    } else {
        reply_err(l, &key, code, reply.err_msg ? reply.err_msg : default_err_msg(code));
    }
}

void m80_link_init(m80_link_t *l, const m80_link_port_t *port)
{
    memset(l, 0, sizeof(*l));
    l->port = *port;
    l->peer_max_frame = M80_MAX_FRAME;
    l->next_seq = 1;
    m80_deframer_init(&l->rx, on_frame, l);
}

void m80_link_register(m80_link_t *l, uint8_t chan, m80_handler_t fn, void *ctx)
{
    l->handlers[chan].fn = fn;
    l->handlers[chan].ctx = ctx;
}

void m80_link_feed(m80_link_t *l, const uint8_t *data, size_t n)
{
    uint32_t before = l->rx.dropped;
    m80_deframer_feed(&l->rx, data, n);
    l->stats.rx_dropped += l->rx.dropped - before;
}

void m80_link_set_peer_max_frame(m80_link_t *l, uint32_t max_frame)
{
    if (max_frame < M80_MIN_NEGOTIATED_FRAME) max_frame = M80_MIN_NEGOTIATED_FRAME; /* HELLO/ERR replies must fit */
    if (max_frame > M80_MAX_FRAME) max_frame = M80_MAX_FRAME;
    lock(l);
    l->peer_max_frame = (uint16_t)max_frame;
    unlock(l);
}

void m80_link_poll(m80_link_t *l)
{
    uint32_t now = now_ms(l);
    for (;;) {
        m80_response_cb_t cb = NULL;
        void *ctx = NULL;
        lock(l);
        for (int i = 0; i < M80_LINK_MAX_PENDING; i++) {
            if (l->pending[i].used && (int32_t)(now - l->pending[i].deadline_ms) >= 0) {
                cb = l->pending[i].cb;
                ctx = l->pending[i].ctx;
                l->pending[i].used = false;
                break;
            }
        }
        unlock(l);
        if (!cb) break;
        cb(ctx, -1, NULL, 0);
    }
}

int m80_link_send_evt(m80_link_t *l, uint8_t chan, uint16_t method, const uint8_t *payload, size_t plen)
{
    lock(l);
    uint16_t seq = l->evt_seq++;
    int r = send_locked(l, chan, M80_KIND_EVT, seq, method, payload, plen);
    unlock(l);
    return r;
}

int m80_link_request(m80_link_t *l, uint8_t chan, uint16_t method, const uint8_t *payload, size_t plen,
                     uint32_t timeout_ms, m80_response_cb_t cb, void *ctx)
{
    lock(l);
    int slot = -1;
    for (int i = 0; i < M80_LINK_MAX_PENDING; i++) {
        if (!l->pending[i].used) { slot = i; break; }
    }
    if (slot < 0) {
        unlock(l);
        return M80_E_SPACE;
    }
    uint16_t seq = l->next_seq++;
    if (l->next_seq == 0) l->next_seq = 1;
    int r = send_locked(l, chan, M80_KIND_REQ, seq, method, payload, plen);
    if (r == M80_OK) {
        l->pending[slot].used = true;
        l->pending[slot].chan = chan;
        l->pending[slot].seq = seq;
        l->pending[slot].deadline_ms = now_ms(l) + timeout_ms;
        l->pending[slot].cb = cb;
        l->pending[slot].ctx = ctx;
    }
    unlock(l);
    return r == M80_OK ? (int)seq : r;
}
