/* Dispatcher / link endpoint over an in-memory loopback transport. */
#include <stdlib.h>
#include "tiny_test.h"
#include "vectors.h"
#include "m80_link.h"

typedef struct {
    uint8_t out[64 * 1024];
    size_t len;
    int fail_writes;
} wire_t;

static int wire_write(void *ctx, const uint8_t *d, size_t n)
{
    wire_t *w = (wire_t *)ctx;
    if (w->fail_writes) return -1;
    if (n > sizeof w->out - w->len) return -1;
    memcpy(w->out + w->len, d, n);
    w->len += n;
    return (int)n;
}

static uint32_t g_now;
static uint32_t fake_now(void) { return g_now; }
static int g_locks;
static void fake_lock(void *c) { (void)c; g_locks++; }
static void fake_unlock(void *c) { (void)c; g_locks--; }

/* Collect the frames the device sent. */
typedef struct { int n; m80_hdr_t h[16]; uint8_t p[16][1024]; size_t pl[16]; } frames_t;
static void collect(void *ctx, const m80_hdr_t *h, const uint8_t *p, size_t n)
{
    frames_t *f = (frames_t *)ctx;
    if (f->n >= 16) return;
    f->h[f->n] = *h;
    memcpy(f->p[f->n], p, n < 1024 ? n : 1024);
    f->pl[f->n] = n;
    f->n++;
}

static m80_deframer_t g_out_df;
static frames_t g_frames;
static wire_t g_wire;
static m80_link_t g_link;

static void drain(void)
{
    memset(&g_frames, 0, sizeof g_frames);
    m80_deframer_init(&g_out_df, collect, &g_frames);
    m80_deframer_feed(&g_out_df, g_wire.out, g_wire.len);
    g_wire.len = 0;
}

/* control-like test handler: PING echoes, method 7 replies a map, method 8 returns ERR 2 with message. */
static int test_handler(void *ctx, const m80_msg_t *m, m80_reply_t *r)
{
    int *evts = (int *)ctx;
    if (m->kind == M80_KIND_EVT) { (*evts)++; return 0; }
    switch (m->method) {
    case 2:
        if (m->plen) m80_cbor_put_raw(&r->w, m->payload, m->plen);
        return 0;
    case 7:
        m80_cbor_map_begin(&r->w);
        m80_cbor_kv_uint(&r->w, "value", 42);
        m80_cbor_map_end(&r->w);
        return 0;
    case 8:
        r->err_msg = "no good";
        return M80_ERR_BAD_PAYLOAD;
    case 9: { /* reply larger than a small negotiated max_frame */
        static uint8_t big[2000];
        m80_cbor_put_bytes(&r->w, big, sizeof big);
        return 0;
    }
    case 10: { /* a byte string whose whole CBOR item is exactly the requested number of bytes (24..2000) */
        static uint8_t bytes[2000];
        uint64_t total = 0;
        if (!m80_cbor_get_uint(m->body, &total) || total < 100 || total > sizeof bytes || total == 258)
            return M80_ERR_BAD_PAYLOAD;
        m80_cbor_put_bytes(&r->w, bytes, total - 2 <= 255 ? total - 2 : total - 3); /* (header 2 or 3 bytes) */
        return 0;
    }
    default:
        return M80_ERR_UNKNOWN_METHOD;
    }
}

static int g_evts;

static void setup(void)
{
    memset(&g_wire, 0, sizeof g_wire);
    m80_link_port_t port = { .write = wire_write, .write_ctx = &g_wire, .lock = fake_lock, .unlock = fake_unlock,
                             .now_ms = fake_now };
    m80_link_init(&g_link, &port);
    g_evts = 0;
    m80_link_register(&g_link, 0, test_handler, &g_evts);
}

static const golden_vec_t *vec(const char *name)
{
    for (int i = 0; i < GOLDEN_COUNT; i++)
        if (strcmp(GOLDEN[i].name, name) == 0) return &GOLDEN[i];
    return NULL;
}

static void send_req(uint8_t chan, uint8_t kind, uint16_t seq, uint16_t method, const uint8_t *p, size_t n)
{
    static uint8_t w[M80_MAX_WIRE];
    m80_hdr_t h = { 1, chan, kind, seq, method };
    int len = m80_frame_encode(&h, p, n, M80_MAX_FRAME, w, sizeof w);
    m80_link_feed(&g_link, w, (size_t)len);
}

static void test_ping_echo_from_golden(void)
{
    setup();
    const golden_vec_t *v = vec("ping_req");
    m80_link_feed(&g_link, v->wire, v->wire_len);
    drain();
    CHECK_EQ_INT(g_frames.n, 1);
    CHECK_EQ_INT(g_frames.h[0].kind, M80_KIND_RSP);
    CHECK_EQ_INT(g_frames.h[0].seq, v->seq);
    CHECK_EQ_INT(g_frames.h[0].method, 2);
    CHECK_MEM(g_frames.p[0], g_frames.pl[0], v->payload, v->payload_len);
    CHECK_EQ_INT(g_locks, 0);

    v = vec("ping_empty");
    m80_link_feed(&g_link, v->wire, v->wire_len);
    drain();
    CHECK_EQ_INT(g_frames.n, 1);
    CHECK_EQ_INT(g_frames.pl[0], 0);
}

static void test_unknown_method_matches_golden_err(void)
{
    setup();
    send_req(0, M80_KIND_REQ, 9, 999, NULL, 0);
    const golden_vec_t *v = vec("err_unknown_method");
    CHECK_MEM(g_wire.out, g_wire.len, v->wire, v->wire_len); /* byte-exact ERR frame */
}

static void test_errors_and_unknown_channel(void)
{
    setup();
    send_req(0, M80_KIND_REQ, 1, 8, NULL, 0);           /* handler error with custom message */
    send_req(5, M80_KIND_REQ, 2, 1, NULL, 0);           /* no handler on channel 5 */
    const uint8_t junk_cbor[] = { 0xA1, 0x61 };         /* truncated map */
    send_req(0, M80_KIND_REQ, 3, 7, junk_cbor, sizeof junk_cbor);
    send_req(0, M80_KIND_REQ, 4, 7, NULL, 0);           /* still works */
    drain();
    CHECK_EQ_INT(g_frames.n, 4);
    m80_cbor_item_t root, v;
    uint64_t code;
    char msg[32];
    CHECK_EQ_INT(g_frames.h[0].kind, M80_KIND_ERR);
    CHECK(m80_cbor_parse(g_frames.p[0], g_frames.pl[0], &root));
    CHECK(m80_cbor_map_get(root, "code", &v) && m80_cbor_get_uint(v, &code) && code == 2);
    CHECK(m80_cbor_map_get(root, "msg", &v) && m80_cbor_get_text_buf(v, msg, sizeof msg));
    CHECK_STR(msg, "no good");
    CHECK_EQ_INT(g_frames.h[1].kind, M80_KIND_ERR);
    CHECK_EQ_INT(g_frames.h[1].chan, 5);
    CHECK(m80_cbor_parse(g_frames.p[1], g_frames.pl[1], &root));
    CHECK(m80_cbor_map_get(root, "code", &v) && m80_cbor_get_uint(v, &code) && code == 1);
    CHECK_EQ_INT(g_frames.h[2].kind, M80_KIND_ERR);
    CHECK(m80_cbor_parse(g_frames.p[2], g_frames.pl[2], &root));
    CHECK(m80_cbor_map_get(root, "code", &v) && m80_cbor_get_uint(v, &code) && code == 2);
    CHECK_EQ_INT(g_frames.h[3].kind, M80_KIND_RSP);
    CHECK_EQ_INT(g_frames.h[3].seq, 4);
}

static void test_events_get_no_reply(void)
{
    setup();
    send_req(0, M80_KIND_EVT, 1, 2, NULL, 0);
    send_req(0, M80_KIND_EVT, 2, 999, NULL, 0);         /* unknown method as EVT: silently ignored */
    send_req(9, M80_KIND_EVT, 3, 1, NULL, 0);           /* unknown channel as EVT */
    send_req(0, 7, 4, 2, NULL, 0);                      /* invalid kind */
    CHECK_EQ_INT(g_wire.len, 0);
    CHECK_EQ_INT(g_evts, 2);
    CHECK_EQ_INT(g_link.stats.rx_unhandled, 2);
}

static void test_garbage_then_valid(void)
{
    setup();
    unsigned seed = 31337;
    uint8_t junk[5000];
    for (size_t i = 0; i < sizeof junk; i++) junk[i] = (uint8_t)tt_rand(&seed);
    m80_link_feed(&g_link, junk, sizeof junk);
    m80_link_feed(&g_link, (const uint8_t *)"\0", 1);
    g_wire.len = 0; /* whatever the junk provoked (it may contain valid-looking frames) is irrelevant */
    send_req(0, M80_KIND_REQ, 77, 7, NULL, 0);
    drain();
    CHECK_EQ_INT(g_frames.n, 1);
    CHECK_EQ_INT(g_frames.h[0].seq, 77);
    CHECK(g_link.stats.rx_dropped > 0);
}

typedef struct { int calls; int kind; uint8_t p[64]; size_t n; } rsp_t;
static void on_rsp(void *ctx, int kind, const uint8_t *p, size_t n)
{
    rsp_t *r = (rsp_t *)ctx;
    r->calls++;
    r->kind = kind;
    r->n = n < sizeof r->p ? n : sizeof r->p;
    if (p) memcpy(r->p, p, r->n);
}

static void test_device_request_response_and_timeout(void)
{
    setup();
    g_now = 1000;
    rsp_t a = { 0 }, b = { 0 };
    int seq_a = m80_link_request(&g_link, 1, 2, NULL, 0, 500, on_rsp, &a);
    int seq_b = m80_link_request(&g_link, 1, 2, NULL, 0, 500, on_rsp, &b);
    CHECK(seq_a > 0 && seq_b > 0 && seq_a != seq_b);
    drain();
    CHECK_EQ_INT(g_frames.n, 2);
    CHECK_EQ_INT(g_frames.h[0].kind, M80_KIND_REQ);
    CHECK_EQ_INT(g_frames.h[0].seq, seq_a);

    const uint8_t empty_map[] = { 0xA0 };
    send_req(1, M80_KIND_RSP, (uint16_t)seq_a, 2, empty_map, 1);
    CHECK_EQ_INT(a.calls, 1);
    CHECK_EQ_INT(a.kind, M80_KIND_RSP);
    CHECK_MEM(a.p, a.n, empty_map, 1);
    send_req(1, M80_KIND_RSP, (uint16_t)seq_a, 2, empty_map, 1); /* duplicate reply: ignored */
    CHECK_EQ_INT(a.calls, 1);

    g_now = 1499;
    m80_link_poll(&g_link);
    CHECK_EQ_INT(b.calls, 0);
    g_now = 1500;
    m80_link_poll(&g_link);
    CHECK_EQ_INT(b.calls, 1);
    CHECK_EQ_INT(b.kind, -1);
    CHECK_EQ_INT(g_wire.len, 0); /* replies never produce output */

    /* pending table exhaustion */
    rsp_t c = { 0 };
    for (int i = 0; i < M80_LINK_MAX_PENDING; i++) CHECK(m80_link_request(&g_link, 1, 2, NULL, 0, 100, on_rsp, &c) > 0);
    CHECK_EQ_INT(m80_link_request(&g_link, 1, 2, NULL, 0, 100, on_rsp, &c), M80_E_SPACE);
    g_now += 100;
    m80_link_poll(&g_link);
    CHECK_EQ_INT(c.calls, M80_LINK_MAX_PENDING);
}

static void test_evt_seq_and_max_frame(void)
{
    setup();
    const golden_vec_t *log = vec("log_evt");
    for (int i = 0; i < 43; i++) m80_link_send_evt(&g_link, M80_CH_LOG, 1, log->payload, log->payload_len);
    /* the 43rd EVT has seq 42 and therefore matches the golden log_evt frame byte for byte */
    CHECK(g_wire.len >= log->wire_len);
    CHECK_MEM(g_wire.out + g_wire.len - log->wire_len, log->wire_len, log->wire, log->wire_len);

    g_wire.len = 0;
    m80_link_set_peer_max_frame(&g_link, 10);              /* clamped up to M80_MIN_NEGOTIATED_FRAME */
    CHECK_EQ_INT(g_link.peer_max_frame, M80_MIN_NEGOTIATED_FRAME);
    m80_link_set_peer_max_frame(&g_link, 100000);          /* clamped down to the protocol maximum */
    CHECK_EQ_INT(g_link.peer_max_frame, M80_MAX_FRAME);
    m80_link_set_peer_max_frame(&g_link, 256);
    send_req(0, M80_KIND_REQ, 5, 9, NULL, 0); /* 2000-byte reply does not fit */
    drain();
    CHECK_EQ_INT(g_frames.n, 1);
    CHECK_EQ_INT(g_frames.h[0].kind, M80_KIND_ERR);
    CHECK_EQ_INT(g_frames.h[0].seq, 5);

    g_wire.fail_writes = 1;
    uint32_t errs = g_link.stats.tx_errors;
    CHECK_EQ_INT(m80_link_send_evt(&g_link, 1, 1, NULL, 0), M80_E_IO);
    CHECK_EQ_INT(g_link.stats.tx_errors, errs + 1);
}

/* A reply the transport refuses (e.g. USB CDC dropping a whole frame because the host stopped reading) is counted,
 * not cached and not replaced by an ERR "reply exceeds max_frame" (that substitution is for encode failures only);
 * the host's retry with the same seq runs the handler again once the transport takes frames again. */
static void test_dropped_reply_is_counted_and_retry_answered(void)
{
    setup();
    static const uint8_t ping[] = { 0x61, 0x78 }; /* CBOR "x" */
    g_wire.fail_writes = 1;
    uint32_t errs = g_link.stats.tx_errors, frames = g_link.stats.tx_frames;
    send_req(0, M80_KIND_REQ, 21, 2, ping, sizeof ping);
    CHECK_EQ_INT(g_wire.len, 0);
    CHECK_EQ_INT(g_link.stats.tx_errors, errs + 1);       /* one failed write: no substituted ERR attempt */
    CHECK_EQ_INT(g_link.stats.tx_frames, frames);
    g_wire.fail_writes = 0;
    send_req(0, M80_KIND_REQ, 21, 2, ping, sizeof ping);  /* retry, same seq */
    drain();
    CHECK_EQ_INT(g_frames.n, 1);
    CHECK_EQ_INT(g_frames.h[0].kind, M80_KIND_RSP);
    CHECK_EQ_INT(g_frames.h[0].seq, 21);
    CHECK_MEM(g_frames.p[0], g_frames.pl[0], ping, sizeof ping);
    CHECK_EQ_INT(g_link.stats.rx_replayed, 0);            /* nothing was cached for the dropped reply */
}

/* handler with a side effect, to observe duplicate suppression */
static int g_calls;
static int counting_handler(void *ctx, const m80_msg_t *m, m80_reply_t *r)
{
    (void)ctx;
    g_calls++;
    if (m->method == 3) { r->err_msg = "nope"; return M80_ERR_BUSY; }
    m80_cbor_map_begin(&r->w);
    m80_cbor_kv_uint(&r->w, "n", (uint64_t)g_calls);
    m80_cbor_map_end(&r->w);
    return 0;
}

static void test_retried_request_is_answered_from_cache(void)
{
    setup();
    g_now = 5000;
    g_calls = 0;
    m80_link_register(&g_link, 1, counting_handler, NULL);
    const uint8_t pa[] = { 0x61, 'a' }, pb[] = { 0x61, 'b' };
    send_req(1, M80_KIND_REQ, 10, 1, pa, sizeof pa);
    send_req(1, M80_KIND_REQ, 10, 1, pa, sizeof pa);      /* retry: same chan, seq, method, payload */
    send_req(1, M80_KIND_REQ, 11, 3, NULL, 0);            /* ERR replies are remembered too */
    send_req(1, M80_KIND_REQ, 11, 3, NULL, 0);
    drain();
    CHECK_EQ_INT(g_calls, 2);
    CHECK_EQ_INT(g_frames.n, 4);
    CHECK_MEM(g_frames.p[0], g_frames.pl[0], g_frames.p[1], g_frames.pl[1]);
    CHECK_EQ_INT(g_frames.h[1].kind, M80_KIND_RSP);
    CHECK_EQ_INT(g_frames.h[1].seq, 10);
    CHECK_EQ_INT(g_frames.h[3].kind, M80_KIND_ERR);
    CHECK_MEM(g_frames.p[2], g_frames.pl[2], g_frames.p[3], g_frames.pl[3]);
    CHECK_EQ_INT(g_link.stats.rx_replayed, 2);

    /* same seq but a different payload or method is a new request; so is the same request on another channel */
    send_req(1, M80_KIND_REQ, 10, 1, pb, sizeof pb);
    send_req(1, M80_KIND_REQ, 10, 2, pa, sizeof pa);
    m80_link_register(&g_link, 2, counting_handler, NULL);
    send_req(2, M80_KIND_REQ, 10, 1, pa, sizeof pa);
    drain();
    CHECK_EQ_INT(g_calls, 5);

    /* entries expire after the window */
    send_req(1, M80_KIND_REQ, 20, 1, pa, sizeof pa);
    g_now += M80_LINK_DEDUPE_WINDOW_MS - 1;
    send_req(1, M80_KIND_REQ, 20, 1, pa, sizeof pa);
    CHECK_EQ_INT(g_calls, 6);
    g_now += 1;
    send_req(1, M80_KIND_REQ, 20, 1, pa, sizeof pa);
    CHECK_EQ_INT(g_calls, 7);
}

static void test_dedupe_cleared_explicitly_and_bounded(void)
{
    setup();
    g_now = 0;
    g_calls = 0;
    m80_link_register(&g_link, 1, counting_handler, NULL);
    send_req(1, M80_KIND_REQ, 1, 1, NULL, 0);
    m80_link_dedupe_clear(&g_link);                       /* what the control service does on HELLO */
    send_req(1, M80_KIND_REQ, 1, 1, NULL, 0);
    CHECK_EQ_INT(g_calls, 2);
    /* only the last M80_LINK_DEDUPE_SLOTS replies are remembered */
    for (uint16_t s = 100; s < 100 + M80_LINK_DEDUPE_SLOTS + 1; s++) send_req(1, M80_KIND_REQ, s, 1, NULL, 0);
    CHECK_EQ_INT(g_calls, 2 + M80_LINK_DEDUPE_SLOTS + 1);
    send_req(1, M80_KIND_REQ, 100 + M80_LINK_DEDUPE_SLOTS, 1, NULL, 0); /* newest: cached */
    CHECK_EQ_INT(g_calls, 2 + M80_LINK_DEDUPE_SLOTS + 1);
    send_req(1, M80_KIND_REQ, 100, 1, NULL, 0);                         /* oldest: evicted */
    CHECK_EQ_INT(g_calls, 2 + M80_LINK_DEDUPE_SLOTS + 2);
    /* large replies are not cached: the handler runs again (handlers are idempotent) */
    g_wire.len = 0;
    send_req(0, M80_KIND_REQ, 50, 9, NULL, 0);
    send_req(0, M80_KIND_REQ, 50, 9, NULL, 0);
    drain();
    CHECK_EQ_INT(g_frames.n, 2);
    CHECK_EQ_INT(g_link.stats.rx_replayed, 1);
}

/* The cache keeps replies up to M80_LINK_DEDUPE_MAX_PAYLOAD bytes: INFO with the clock contract's "clock" entry
 * (243-261 bytes, at most ~316) is remembered again; one byte more than the limit is not. */
static void test_dedupe_keeps_info_sized_replies(void)
{
    static const uint16_t sizes[] = { 256, 261, 316, M80_LINK_DEDUPE_MAX_PAYLOAD, M80_LINK_DEDUPE_MAX_PAYLOAD + 1 };
    CHECK(M80_LINK_DEDUPE_MAX_PAYLOAD >= 320);
    for (size_t i = 0; i < sizeof sizes / sizeof sizes[0]; i++) {
        setup();
        g_now = 1000;
        uint8_t req[3] = { 0x19, (uint8_t)(sizes[i] >> 8), (uint8_t)sizes[i] };     /* uint16 */
        const uint32_t replayed = g_link.stats.rx_replayed;
        send_req(0, M80_KIND_REQ, (uint16_t)(60 + i), 10, req, sizeof req);
        send_req(0, M80_KIND_REQ, (uint16_t)(60 + i), 10, req, sizeof req);     /* a retry */
        drain();
        CHECK_EQ_INT(g_frames.n, 2);
        CHECK_EQ_INT(g_frames.h[0].kind, M80_KIND_RSP);
        CHECK_EQ_INT(g_frames.pl[0], sizes[i]);
        CHECK_MEM(g_frames.p[0], g_frames.pl[0], g_frames.p[1], g_frames.pl[1]);
        CHECK_EQ_INT(g_link.stats.rx_replayed - replayed, sizes[i] <= M80_LINK_DEDUPE_MAX_PAYLOAD ? 1 : 0);
    }
    /* at the minimum negotiated frame (256) a reply has at most 247 payload bytes: a larger one is ERR 7 instead,
     * and that answer is what a retry gets */
    setup();
    m80_link_set_peer_max_frame(&g_link, M80_MIN_NEGOTIATED_FRAME);
    uint8_t req[3] = { 0x19, 0x01, 0x04 };                                       /* 260 */
    send_req(0, M80_KIND_REQ, 70, 10, req, sizeof req);
    send_req(0, M80_KIND_REQ, 70, 10, req, sizeof req);
    drain();
    CHECK_EQ_INT(g_frames.n, 2);
    CHECK_EQ_INT(g_frames.h[0].kind, M80_KIND_ERR);
    CHECK_MEM(g_frames.p[0], g_frames.pl[0], g_frames.p[1], g_frames.pl[1]);
    CHECK_EQ_INT(g_link.stats.rx_replayed, 1);
    uint8_t fits[2] = { 0x18, 247 };                                              /* 247: the largest that fits */
    send_req(0, M80_KIND_REQ, 71, 10, fits, sizeof fits);
    drain();
    CHECK_EQ_INT(g_frames.n, 1);
    CHECK_EQ_INT(g_frames.h[0].kind, M80_KIND_RSP);
    CHECK_EQ_INT(g_frames.pl[0], 247);
    uint8_t over[2] = { 0x18, 248 };
    send_req(0, M80_KIND_REQ, 72, 10, over, sizeof over);
    drain();
    CHECK_EQ_INT(g_frames.n, 1);
    CHECK_EQ_INT(g_frames.h[0].kind, M80_KIND_ERR);
}

static void test_unknown_channel_matches_golden_err(void)
{
    setup();
    send_req(42, M80_KIND_REQ, 5, 1, NULL, 0);
    const golden_vec_t *v = vec("err_unknown_channel");
    CHECK(v != NULL);
    CHECK_MEM(g_wire.out, g_wire.len, v->wire, v->wire_len); /* ERR 1 "unknown channel", byte-exact */
    g_wire.len = 0;
    send_req(42, M80_KIND_REQ, 5, 1, NULL, 0);               /* a retry gets the same bytes */
    CHECK_MEM(g_wire.out, g_wire.len, v->wire, v->wire_len);
}

TT_SUITE(run_link_tests, 300)
{
    RUN(test_retried_request_is_answered_from_cache);
    RUN(test_dedupe_cleared_explicitly_and_bounded);
    RUN(test_dedupe_keeps_info_sized_replies);
    RUN(test_unknown_channel_matches_golden_err);
    RUN(test_ping_echo_from_golden);
    RUN(test_unknown_method_matches_golden_err);
    RUN(test_errors_and_unknown_channel);
    RUN(test_events_get_no_reply);
    RUN(test_garbage_then_valid);
    RUN(test_device_request_response_and_timeout);
    RUN(test_evt_seq_and_max_frame);
    RUN(test_dropped_reply_is_counted_and_retry_answered);
}
