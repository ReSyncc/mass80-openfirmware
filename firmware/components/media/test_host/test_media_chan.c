/*
 * Channel 8 of media through the registry and a real link endpoint, against the contract's golden vectors
 * (docs/contracts/media/fixtures/vectors.json): every STATE request vector is answered RSP {} byte for byte
 * (media_state_rsp for the first), a bad form is media_state_err_form on the wire, the device's COMMANDs are
 * media_command_*_req on the wire, and the answers (ok, refused, not supported, the ERR, none within 5 s) give the
 * toasts of channel.md "COMMAND". The rules themselves: test_media.c.
 */
#include "tiny_test.h"
#include "m80_frame.h"
#include "m80_link.h"
#include "m80_reg.h"
#include "media_core.h"
#include "media_fake.h"
#include "vectors.h"

typedef struct { uint8_t out[8192]; size_t len; } wire_t;
static wire_t g_wire;
static m80_link_t g_link;
static uint32_t g_now;

static int wire_write(void *ctx, const uint8_t *d, size_t n)
{
    wire_t *w = (wire_t *)ctx;
    if (n > sizeof w->out - w->len) return -1;
    memcpy(w->out + w->len, d, n);
    w->len += n;
    return (int)n;
}

static uint32_t link_now(void) { return g_now; }

/* The fake device, but COMMANDs go out over the test link (their answers come back through media_core_answer). */
static void on_answer(void *ctx, int kind, const uint8_t *payload, size_t plen)
{
    media_core_answer((int)(intptr_t)ctx, kind, payload, plen);
}

static int link_request(const uint8_t *payload, size_t n, uint32_t timeout_ms, int slot)
{
    return m80_link_request(&g_link, MEDIA_CHAN, MEDIA_M_COMMAND, payload, n, timeout_ms, on_answer,
                            (void *)(intptr_t)slot);
}

static media_ops_t g_ops;

static void setup(void)
{
    fake_setup();
    g_ops = FAKE_OPS;
    g_ops.request = link_request;
    media_core_init(&g_ops);
    g_wire.len = 0;
    g_now = 1000;
    const m80_link_port_t port = { .write = wire_write, .write_ctx = &g_wire, .now_ms = link_now };
    m80_link_init(&g_link, &port);
    m80_reg_attach(&g_link);
}

static void teardown(void) { media_core_init(NULL); }

static void feed(const golden_vec_t *v)
{
    g_wire.len = 0;
    if (v) m80_link_feed(&g_link, v->wire, v->wire_len);
}

static void test_media_chan_registered(void)
{
    const m80_reg_channel_t *c = m80_reg_channel(MEDIA_CHAN);
    CHECK(c != NULL);
    CHECK_STR(c->name, "media");
    CHECK(c->cap != NULL);
    CHECK_STR(c->cap, "media");                                 /* channel.md: HELLO capability "media" */
    const char *caps[M80_REG_MAX_CAPS];
    const size_t n = m80_reg_caps(caps, M80_REG_MAX_CAPS);
    bool found = false;
    for (size_t i = 0; i < n; i++) found |= strcmp(caps[i], "media") == 0;
    CHECK(found);
}

/* Each request vector gets its response vector byte for byte. */
static void test_media_chan_state_vectors(void)
{
    setup();
    const golden_vec_t *req = golden_find("media_state_full_req"), *rsp = golden_find("media_state_rsp");
    CHECK(req != NULL && rsp != NULL);
    feed(req);
    CHECK_MEM(g_wire.out, g_wire.len, rsp->wire, rsp->wire_len);
    CHECK_EQ_INT(media_core_current()->track, 7);
    /* every other STATE request: RSP {} with its seq */
    static const char *const REQS[] = {"media_state_paused_req", "media_state_no_artwork_req",
                                       "media_state_transport_req", "media_state_transport_bare_req",
                                       "media_state_absent_req", "media_state_longest_req", "media_state_can_req",
                                       "media_state_can_empty_req", "media_state_longest_can_req"};
    for (size_t i = 0; i < sizeof REQS / sizeof REQS[0]; i++) {
        const golden_vec_t *v = golden_find(REQS[i]);
        CHECK(v != NULL);
        feed(v);
        uint8_t want[64];
        const m80_hdr_t h = { M80_PROTO_VER, MEDIA_CHAN, M80_KIND_RSP, v->seq, MEDIA_M_STATE };
        const int n = m80_frame_encode(&h, rsp->payload, rsp->payload_len, M80_MAX_FRAME, want, sizeof want);
        CHECK(n > 0);
        CHECK_MEM(g_wire.out, g_wire.len, want, (size_t)n);
    }
    CHECK(media_core_current()->has_can && media_core_current()->can == MEDIA_CAN_ALL);   /* longest_can applied */
    /* the largest STATE (554 bytes decoded) within a negotiated max_frame of 1024 */
    CHECK_EQ_INT(golden_find("media_state_longest_can_req")->decoded_len, 554);
    m80_link_set_peer_max_frame(&g_link, 1024);
    feed(golden_find("media_state_longest_can_req"));            /* the same seq again: the link's duplicate cache */
    CHECK(g_wire.len > 0 && g_wire.len < 32);
    media_core_hello();                                          /* a HELLO: the state goes, so does the cache */
    m80_link_dedupe_clear(&g_link);
    CHECK_EQ_INT(media_core_current()->track, 0);
    feed(golden_find("media_state_longest_can_req"));
    CHECK(g_wire.len > 0 && g_wire.len < 32);                   /* RSP {} */
    CHECK_EQ_INT(media_core_current()->track, 4294967295u);
    teardown();
}

/* media_state_err_form: a STATE whose form is not text, at the vector's seq: ERR 2 "form" byte for byte. */
static void test_media_chan_state_err_form(void)
{
    setup();
    const golden_vec_t *v = golden_find("media_state_err_form");
    CHECK(v != NULL);
    static const uint8_t BAD[] = {0xA1, 0x64, 'f', 'o', 'r', 'm', 0x01};   /* {"form": 1} */
    uint8_t frame[64];
    const m80_hdr_t h = { M80_PROTO_VER, MEDIA_CHAN, M80_KIND_REQ, v->seq, MEDIA_M_STATE };
    const int fl = m80_frame_encode(&h, BAD, sizeof BAD, M80_MAX_FRAME, frame, sizeof frame);
    CHECK(fl > 0);
    g_wire.len = 0;
    m80_link_feed(&g_link, frame, (size_t)fl);
    CHECK_MEM(g_wire.out, g_wire.len, v->wire, v->wire_len);
    /* a COMMAND sent to the device, and unknown methods: ERR 1; host EVTs: ignored */
    static const uint8_t CMD[] = {0xA1, 0x63, 'c', 'm', 'd', 0x64, 'n', 'e', 'x', 't'};
    const m80_reg_channel_t *c = m80_reg_channel(MEDIA_CHAN);
    uint8_t buf[64];
    m80_reply_t r;
    m80_msg_t m = { 0 };
    m.chan = MEDIA_CHAN;
    m.kind = M80_KIND_REQ;
    m.method = MEDIA_M_COMMAND;
    m.payload = CMD;
    m.plen = sizeof CMD;
    m80_cbor_parse(CMD, sizeof CMD, &m.body);
    m80_cbor_writer_init(&r.w, buf, sizeof buf);
    r.err_msg = NULL;
    CHECK_EQ_INT(c->handler(c->ctx, &m, &r), M80_ERR_UNKNOWN_METHOD);
    m.method = 0x7FFF;
    CHECK_EQ_INT(c->handler(c->ctx, &m, &r), M80_ERR_UNKNOWN_METHOD);
    CHECK(r.err_msg == NULL);
    m.kind = M80_KIND_EVT;
    m.method = MEDIA_M_STATE;
    CHECK_EQ_INT(c->handler(c->ctx, &m, &r), 0);
    teardown();
}

/* The device's COMMANDs on the wire, and the toasts of their answers. */
static void test_media_chan_commands(void)
{
    setup();
    /* next at seq 0x0021 (media_command_next_req), answered ok: no toast */
    g_link.next_seq = 0x0021;
    CHECK(media_core_press(MEDIA_CMD_NEXT, true));
    g_wire.len = 0;
    media_core_tick();
    const golden_vec_t *v = golden_find("media_command_next_req");
    CHECK(v != NULL);
    CHECK_MEM(g_wire.out, g_wire.len, v->wire, v->wire_len);
    feed(golden_find("media_command_ok_rsp"));
    CHECK_EQ_INT(F.n_toasts, 0);
    CHECK_EQ_INT(g_wire.len, 0);                                 /* an answer is not answered */
    /* play/pause (the pause glyph) at 0x0022, refused: nothing playing */
    CHECK(media_core_press(MEDIA_CMD_PLAY_PAUSE, true));
    g_wire.len = 0;
    media_core_tick();
    v = golden_find("media_command_play_pause_req");
    CHECK_MEM(g_wire.out, g_wire.len, v->wire, v->wire_len);
    feed(golden_find("media_command_refused_rsp"));
    CHECK_EQ_INT(F.n_toasts, 1);
    CHECK_STR(F.toast[0], "Pause failed: nothing playing");
    /* previous at 0x0023, answered not supported (a press that crossed the STATE disabling it): no toast */
    CHECK(media_core_press(MEDIA_CMD_PREVIOUS, true));
    g_wire.len = 0;
    media_core_tick();
    v = golden_find("media_command_previous_req");
    CHECK_MEM(g_wire.out, g_wire.len, v->wire, v->wire_len);
    feed(golden_find("media_command_not_supported_rsp"));
    CHECK_EQ_INT(F.n_toasts, 1);
    /* next at 0x0024 answered with media_command_err_cmd: "Next failed: not accepted" */
    CHECK(media_core_press(MEDIA_CMD_NEXT, false));
    media_core_tick();
    feed(golden_find("media_command_err_cmd"));
    CHECK_EQ_INT(F.n_toasts, 2);
    CHECK_STR(F.toast[1], "Next failed: not accepted");
    /* play (the play glyph) with no answer: "Play failed: no reply" after 5 s, not before; never retried */
    CHECK(media_core_press(MEDIA_CMD_PLAY_PAUSE, false));
    g_wire.len = 0;
    media_core_tick();
    const size_t sent = g_wire.len;
    CHECK(sent > 0);
    g_now += 4999;
    m80_link_poll(&g_link);
    media_core_tick();
    CHECK_EQ_INT(F.n_toasts, 2);
    CHECK_EQ_INT(g_wire.len, sent);                              /* nothing more on the wire */
    g_now += 1;
    m80_link_poll(&g_link);
    CHECK_EQ_INT(F.n_toasts, 3);
    CHECK_STR(F.toast[2], "Play failed: no reply");
    teardown();
}

TT_SUITE(run_media_chan_tests, 1000)
{
    RUN(test_media_chan_registered);
    RUN(test_media_chan_state_vectors);
    RUN(test_media_chan_state_err_form);
    RUN(test_media_chan_commands);
}
