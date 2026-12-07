/*
 * Channel 9 of sound through the registry and a real link endpoint, against the contract's golden vectors
 * (docs/contracts/sound/fixtures/vectors.json): every STATE request vector is answered sound_state_rsp byte for byte
 * (with its seq), an ill-typed `on` is sound_state_err_on on the wire, the device's requests are sound_set_*_req on the
 * wire, and their answer vectors (ok, quantised, refused, the ERRs, none within 1 s) give the drawn values and the
 * toasts of channel.md. A SET_* arriving at the device and unknown methods are ERR 1. The rules: test_sound.c.
 */
#include "tiny_test.h"
#include "m80_frame.h"
#include "m80_link.h"
#include "m80_reg.h"
#include "sound_core.h"
#include "sound_fake.h"
#include "vectors.h"

typedef struct { uint8_t out[4096]; size_t len; } wire_t;
static wire_t g_wire;
static m80_link_t g_link;

static int wire_write(void *ctx, const uint8_t *d, size_t n)
{
    wire_t *w = (wire_t *)ctx;
    if (n > sizeof w->out - w->len) return -1;
    memcpy(w->out + w->len, d, n);
    w->len += n;
    return (int)n;
}

static uint32_t link_now(void) { return F.now; }

/* The fake device, but the requests go out over the test link (their answers come back through sound_core_answer). */
static void on_answer(void *ctx, int kind, const uint8_t *payload, size_t plen)
{
    sound_core_answer((uint32_t)(uintptr_t)ctx, kind, payload, plen);
}

static int link_request(uint16_t method, const uint8_t *payload, size_t n, uint32_t timeout_ms, uint32_t token)
{
    return m80_link_request(&g_link, SOUND_CHAN, method, payload, n, timeout_ms, on_answer, (void *)(uintptr_t)token);
}

static sound_ops_t g_ops;

static void setup(void)
{
    fake_setup();
    g_ops = FAKE_OPS;
    g_ops.request = link_request;
    sound_core_init(&g_ops);
    g_wire.len = 0;
    const m80_link_port_t port = { .write = wire_write, .write_ctx = &g_wire, .now_ms = link_now };
    m80_link_init(&g_link, &port);
    m80_reg_attach(&g_link);
}

static void teardown(void) { sound_core_init(NULL); }

static void feed(const golden_vec_t *v)
{
    g_wire.len = 0;
    if (v) m80_link_feed(&g_link, v->wire, v->wire_len);
}

/* A vector's payload at another seq (the device's own requests take the link's seq). */
static void feed_at(const golden_vec_t *v, uint16_t seq)
{
    uint8_t frame[300];
    const m80_hdr_t h = { M80_PROTO_VER, v->chan, v->kind, seq, v->method };
    const int n = m80_frame_encode(&h, v->payload, v->payload_len, M80_MAX_FRAME, frame, sizeof frame);
    g_wire.len = 0;
    if (n > 0) m80_link_feed(&g_link, frame, (size_t)n);
}

static void test_sound_chan_registered(void)
{
    const m80_reg_channel_t *c = m80_reg_channel(SOUND_CHAN);
    CHECK(c != NULL);
    CHECK_STR(c->name, "sound");
    CHECK(c->cap != NULL);
    CHECK_STR(c->cap, "sound");                                 /* channel.md: HELLO capability "sound" */
    const char *caps[M80_REG_MAX_CAPS];
    const size_t n = m80_reg_caps(caps, M80_REG_MAX_CAPS);
    bool found = false;
    for (size_t i = 0; i < n; i++) found |= strcmp(caps[i], "sound") == 0;
    CHECK(found);
}

/* Each STATE request vector gets sound_state_rsp (at its seq) byte for byte, and is applied. */
static void test_sound_chan_state_vectors(void)
{
    setup();
    const golden_vec_t *req = golden_find("sound_state_full_req"), *rsp = golden_find("sound_state_rsp");
    CHECK(req != NULL && rsp != NULL);
    feed(req);
    CHECK_MEM(g_wire.out, g_wire.len, rsp->wire, rsp->wire_len);
    sound_view_t v;
    sound_core_view(&v);
    CHECK(v.applied && v.st.on && v.vol == 50);
    CHECK_STR(v.st.name, "MacBook Pro Speakers");
    static const char *const REQS[] = {"sound_state_muted_live_req", "sound_state_mic_muted_req",
                                       "sound_state_no_mic_req", "sound_state_no_volume_req",
                                       "sound_state_use_unknown_req", "sound_state_off_req",
                                       "sound_state_longest_req"};
    for (size_t i = 0; i < sizeof REQS / sizeof REQS[0]; i++) {
        const golden_vec_t *x = golden_find(REQS[i]);
        CHECK(x != NULL);
        feed(x);
        uint8_t want[64];
        const m80_hdr_t h = { M80_PROTO_VER, SOUND_CHAN, M80_KIND_RSP, x->seq, SOUND_M_STATE };
        const int n = m80_frame_encode(&h, rsp->payload, rsp->payload_len, M80_MAX_FRAME, want, sizeof want);
        CHECK(n > 0);
        CHECK_MEM(g_wire.out, g_wire.len, want, (size_t)n);
    }
    /* the last one, longest: every key, the name at 64 bytes (128 bytes decoded) */
    CHECK_EQ_INT(golden_find("sound_state_longest_req")->decoded_len, 128);
    sound_core_view(&v);
    CHECK(v.st.on && v.vol == 100 && v.muted == 1 && v.st.mic && v.mic_muted == 1 && v.st.mic_use == 1);
    CHECK_EQ_INT((long long)strlen(v.st.name), 64);
    /* a HELLO: the state is discarded */
    sound_core_hello();
    sound_core_view(&v);
    CHECK(!v.applied && !v.st.on);
    teardown();
}

/* sound_state_err_on: a STATE whose `on` is not a bool, at the vector's seq: ERR 2 "on" byte for byte; a SET_* sent
 * to the device and unknown methods: ERR 1; host EVTs: ignored. */
static void test_sound_chan_errors(void)
{
    setup();
    const golden_vec_t *v = golden_find("sound_state_err_on");
    CHECK(v != NULL);
    static const uint8_t BAD[] = {0xA1, 0x62, 'o', 'n', 0x01};   /* {"on": 1} */
    uint8_t frame[64];
    const m80_hdr_t h = { M80_PROTO_VER, SOUND_CHAN, M80_KIND_REQ, v->seq, SOUND_M_STATE };
    const int fl = m80_frame_encode(&h, BAD, sizeof BAD, M80_MAX_FRAME, frame, sizeof frame);
    CHECK(fl > 0);
    g_wire.len = 0;
    m80_link_feed(&g_link, frame, (size_t)fl);
    CHECK_MEM(g_wire.out, g_wire.len, v->wire, v->wire_len);
    const m80_reg_channel_t *c = m80_reg_channel(SOUND_CHAN);
    const golden_vec_t *set = golden_find("sound_set_volume_req");
    uint8_t buf[64];
    m80_reply_t r;
    m80_msg_t m = { 0 };
    m.chan = SOUND_CHAN;
    m.kind = M80_KIND_REQ;
    m.payload = set->payload;
    m.plen = set->payload_len;
    m80_cbor_parse(set->payload, set->payload_len, &m.body);
    for (uint16_t method = SOUND_M_SET_VOLUME; method <= SOUND_M_SET_MIC_MUTE; method++) {
        m.method = method;
        m80_cbor_writer_init(&r.w, buf, sizeof buf);
        r.err_msg = NULL;
        CHECK_EQ_INT(c->handler(c->ctx, &m, &r), M80_ERR_UNKNOWN_METHOD);
        CHECK(r.err_msg == NULL);                               /* the link sends its "unknown method" */
    }
    m.method = 0x7FFF;
    CHECK_EQ_INT(c->handler(c->ctx, &m, &r), M80_ERR_UNKNOWN_METHOD);
    m.kind = M80_KIND_EVT;
    m.method = SOUND_M_STATE;
    CHECK_EQ_INT(c->handler(c->ctx, &m, &r), 0);
    teardown();
}

/* The device's requests on the wire, byte for byte at the vectors' seqs, and what their answers do. */
static void test_sound_chan_requests(void)
{
    setup();
    feed(golden_find("sound_state_full_req"));                  /* 50 %, mute off, microphone idle */
    sound_view_t v;
    /* 35, answered ok (sound_set_volume_rsp): the thumb on 35 */
    g_link.next_seq = 0x0041;
    sound_core_down(35);
    sound_core_up();
    g_wire.len = 0;
    sound_core_tick();
    const golden_vec_t *x = golden_find("sound_set_volume_req");
    CHECK_MEM(g_wire.out, g_wire.len, x->wire, x->wire_len);
    feed(golden_find("sound_set_volume_rsp"));
    CHECK_EQ_INT(g_wire.len, 0);                                /* an answer is not answered */
    sound_core_view(&v);
    CHECK(v.vol == 35 && v.vol_shown == 35 && v.muted == 0 && F.n_toasts == 0);
    /* 37, quantised to 38 by the computer: its answer places the thumb */
    g_link.next_seq = 0x0043;
    sound_core_down(37);
    sound_core_up();
    g_wire.len = 0;
    sound_core_tick();
    x = golden_find("sound_set_volume_quantised_req");
    CHECK_MEM(g_wire.out, g_wire.len, x->wire, x->wire_len);
    feed(golden_find("sound_set_volume_quantised_rsp"));
    sound_core_view(&v);
    CHECK(v.vol == 38 && v.vol_shown == 38);
    /* the output mute (sound_set_mute_req / _rsp): nothing drawn changes before the answer, volx after it */
    g_link.next_seq = 0x0046;
    sound_core_tap(SOUND_CTL_MUTED);
    g_wire.len = 0;
    sound_core_tick();
    x = golden_find("sound_set_mute_req");
    CHECK_MEM(g_wire.out, g_wire.len, x->wire, x->wire_len);
    sound_core_view(&v);
    CHECK_EQ_INT(v.muted, 0);
    feed(golden_find("sound_set_mute_rsp"));
    sound_core_view(&v);
    CHECK_EQ_INT(v.muted, 1);
    sound_look_t L;
    sound_view_look(&v, &L);
    CHECK_STR(L.speaker, "volx");
    /* unmute on the HDMI output: refused, "Unmute failed: no mute control" */
    g_link.next_seq = 0x0047;
    sound_core_tap(SOUND_CTL_MUTED);
    g_wire.len = 0;
    sound_core_tick();
    x = golden_find("sound_set_unmute_hdmi_req");
    CHECK_MEM(g_wire.out, g_wire.len, x->wire, x->wire_len);
    feed(golden_find("sound_set_mute_refused_rsp"));
    CHECK_EQ_INT(F.n_toasts, 1);
    CHECK_STR(F.toast[0], "Unmute failed: no mute control");
    sound_core_view(&v);
    CHECK_EQ_INT(v.muted, 1);
    /* the microphone (sound_set_mic_mute_req / _rsp) */
    g_link.next_seq = 0x0049;
    sound_core_tap(SOUND_CTL_MIC_MUTED);
    g_wire.len = 0;
    sound_core_tick();
    x = golden_find("sound_set_mic_mute_req");
    CHECK_MEM(g_wire.out, g_wire.len, x->wire, x->wire_len);
    feed(golden_find("sound_set_mic_mute_rsp"));
    sound_core_view(&v);
    CHECK_EQ_INT(v.mic_muted, 1);
    /* ... unmuted with none present: "Mic unmute failed: no microphone" */
    g_link.next_seq = 0x004A;
    sound_core_tap(SOUND_CTL_MIC_MUTED);
    g_wire.len = 0;
    sound_core_tick();
    x = golden_find("sound_set_mic_unmute_req");
    CHECK_MEM(g_wire.out, g_wire.len, x->wire, x->wire_len);
    feed(golden_find("sound_set_mic_mute_refused_rsp"));
    CHECK_EQ_INT(F.n_toasts, 2);
    CHECK_STR(F.toast[1], "Mic unmute failed: no microphone");
    /* 60 on the HDMI output (sound_set_volume_hdmi_req): refused, back to 38 with "Volume failed: no volume control" */
    g_link.next_seq = 0x0044;
    sound_core_down(60);
    sound_core_up();
    g_wire.len = 0;
    sound_core_tick();
    x = golden_find("sound_set_volume_hdmi_req");
    CHECK_MEM(g_wire.out, g_wire.len, x->wire, x->wire_len);
    sound_core_view(&v);
    CHECK_EQ_INT(v.vol_shown, 60);
    feed(golden_find("sound_set_volume_refused_rsp"));
    sound_core_view(&v);
    CHECK_EQ_INT(v.vol_shown, 38);
    CHECK_EQ_INT(F.n_toasts, 3);
    CHECK_STR(F.toast[2], "Volume failed: no volume control");
    /* sound turned off on the computer (sound_set_off_rsp, the frame's earlier wording): whatever reason arrives */
    sound_core_down(70);
    sound_core_up();
    g_wire.len = 0;
    const uint16_t seq = g_link.next_seq;
    sound_core_tick();
    feed_at(golden_find("sound_set_off_rsp"), seq);
    CHECK_EQ_INT(F.n_toasts, 4);
    CHECK_STR(F.toast[3], "Volume failed: sound is off");
    /* the ERR answers: "not accepted" */
    sound_core_down(71);
    sound_core_up();
    const uint16_t s2 = g_link.next_seq;
    sound_core_tick();
    feed_at(golden_find("sound_set_volume_err_vol"), s2);
    CHECK_EQ_INT(F.n_toasts, 5);
    CHECK_STR(F.toast[4], "Volume failed: not accepted");
    sound_core_tap(SOUND_CTL_MUTED);                            /* (the computer reports muted: asks unmute) */
    const uint16_t s3 = g_link.next_seq;
    sound_core_tick();
    feed_at(golden_find("sound_set_mute_err_muted"), s3);
    CHECK_EQ_INT(F.n_toasts, 6);
    CHECK_STR(F.toast[5], "Unmute failed: not accepted");
    /* no answer: the link's 1 s ends it, "Volume failed: no reply", never retried */
    sound_core_down(72);
    sound_core_up();
    g_wire.len = 0;
    sound_core_tick();
    const size_t sent = g_wire.len;
    CHECK(sent > 0);
    F.now += 999;
    m80_link_poll(&g_link);
    sound_core_tick();
    CHECK_EQ_INT(F.n_toasts, 6);
    CHECK_EQ_INT(g_wire.len, sent);                              /* nothing more on the wire */
    F.now += 1;
    m80_link_poll(&g_link);
    sound_core_tick();
    CHECK_EQ_INT(F.n_toasts, 7);
    CHECK_STR(F.toast[6], "Volume failed: no reply");
    CHECK_EQ_INT(g_wire.len, sent);
    teardown();
}

TT_SUITE(run_sound_chan_tests, 1000)
{
    RUN(test_sound_chan_registered);
    RUN(test_sound_chan_state_vectors);
    RUN(test_sound_chan_errors);
    RUN(test_sound_chan_requests);
}
