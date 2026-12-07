/*
 * Channel 6 (power) through the registry and a real link endpoint, against the contract's golden vectors
 * (docs/contracts/power/fixtures/vectors.json): POLICY_SET/GET, USER_STATE, OVERRIDE, HISTORY, DISPLAY payloads,
 * the error payload for a bad policy value; plus the core's touch / platform behaviour.
 */
#include <stdlib.h>
#include "tiny_test.h"
#include "vectors.h"
#include "m80_reg.h"
#include "power_core.h"

/* ---- fake platform: a settable clock, captured transitions and policy saves, a contact source ---- */
static uint64_t g_now;
static uint32_t g_contact_age;
static int g_transitions, g_saves, g_policy_calls;
static power_event_t g_last;
static uint64_t fake_now(void) { return g_now; }
static uint32_t fake_contact_age(void) { return g_contact_age; }
static void fake_transition(const power_sm_t *sm)
{
    g_transitions++;
    g_last = (power_event_t){ .state = (uint8_t)sm->state, .why = (uint8_t)sm->why, .t_ms = sm->since_ms };
}
static void fake_policy(const power_policy_t *p, bool persist)
{
    (void)p;
    g_policy_calls++;
    if (persist) g_saves++;
}
static const power_platform_t FAKE = { .now_ms = fake_now, .on_transition = fake_transition, .on_policy = fake_policy,
                                       .contact_age_ms = fake_contact_age };

static void setup(void)
{
    power_policy_t p;
    power_policy_default(&p);
    g_now = 1000;
    g_contact_age = UINT32_MAX;                               /* no frame yet */
    power_core_set_platform(&FAKE);
    power_core_init(&p);
    g_transitions = g_saves = g_policy_calls = 0;
}

static void teardown(void) { power_core_set_platform(NULL); }

/* ---- calling the registered handler directly ---- */
static uint8_t g_reply[4096];

static int call(uint8_t kind, uint16_t method, const uint8_t *payload, size_t n, m80_reply_t *r, size_t *out_len)
{
    const m80_reg_channel_t *c = m80_reg_channel(POWER_CHAN);
    m80_msg_t m = { 0 };
    m.chan = POWER_CHAN;
    m.kind = kind;
    m.method = method;
    m.payload = payload;
    m.plen = n;
    if (n) m80_cbor_parse(payload, n, &m.body);
    m80_cbor_writer_init(&r->w, g_reply, sizeof g_reply);
    r->err_msg = NULL;
    int rc = c->handler(c->ctx, &m, r);
    *out_len = (size_t)m80_cbor_writer_finish(&r->w);
    return rc;
}

static int call_vec(const char *name, m80_reply_t *r, size_t *n)
{
    const golden_vec_t *v = golden_find(name);
    if (!v) return -100;
    return call(v->kind, v->method, v->payload, v->payload_len, r, n);
}

static void test_power_chan_registered(void)
{
    const m80_reg_channel_t *c = m80_reg_channel(POWER_CHAN);
    CHECK(c != NULL);
    CHECK_STR(c->name, "power");
    CHECK_STR(c->cap, "power");                       /* channel.md: HELLO capability "power" */
    CHECK(m80_reg_hook("power_tick") != NULL && m80_reg_hook("power_tick")->kind == M80_REG_HOOK_TICK);
    CHECK(m80_reg_hook("power_hello") != NULL && m80_reg_hook("power_hello")->kind == M80_REG_HOOK_HELLO);
}

static void test_power_chan_policy_get_matches_vector(void)
{
    setup();
    m80_reply_t r;
    size_t n;
    const golden_vec_t *rsp = golden_find("power_policy_get_rsp");
    CHECK(rsp != NULL);
    CHECK_EQ_INT(call_vec("power_policy_get_req", &r, &n), 0);
    CHECK_MEM(g_reply, n, rsp->payload, rsp->payload_len);   /* the defaults, canonical CBOR, byte for byte */
    teardown();
}

static void test_power_chan_policy_set_roundtrip(void)
{
    setup();
    m80_reply_t r;
    size_t n;
    const golden_vec_t *ok = golden_find("power_policy_set_rsp");
    CHECK_EQ_INT(call_vec("power_policy_set_req", &r, &n), 0);
    CHECK_MEM(g_reply, n, ok->payload, ok->payload_len);     /* {} */
    CHECK_EQ_INT(g_saves, 0);                                /* same as in force: NVS untouched */

    /* a partial map changes only its keys and is persisted */
    uint8_t buf[128];
    m80_cbor_writer_t w;
    m80_cbor_writer_init(&w, buf, sizeof buf);
    m80_cbor_map_begin(&w);
    m80_cbor_kv_uint(&w, "dim_after_s", 10);
    m80_cbor_kv_uint(&w, "off_after_s", 20);
    m80_cbor_kv_text(&w, "on_lock", "stay");
    m80_cbor_kv_bool(&w, "pixel_shift", false);
    m80_cbor_kv_text(&w, "from_the_future", "ignored");     /* unknown keys are ignored */
    m80_cbor_map_end(&w);
    CHECK_EQ_INT(call(M80_KIND_REQ, POWER_M_POLICY_SET, buf, (size_t)m80_cbor_writer_finish(&w), &r, &n), 0);
    CHECK_EQ_INT(g_saves, 1);
    power_policy_t p;
    power_core_get_policy(&p);
    CHECK_EQ_INT(p.dim_after_s, 10);
    CHECK_EQ_INT(p.off_after_s, 20);
    CHECK_EQ_INT(p.on_lock, POWER_LOCK_STAY);
    CHECK(!p.pixel_shift);
    CHECK_EQ_INT(p.dim_level, 15);
    /* it applies at once: 10 s idle -> DIM */
    g_now += 10000;
    power_core_tick();
    CHECK_EQ_INT(power_core_state(), POWER_DIM);
    teardown();
}

/* out-of-range values -> ERR 2 naming the key; nothing changes */
static void test_power_chan_policy_set_errors(void)
{
    static const struct { const char *key; uint64_t v; const char *text; } BAD[] = {
        { "dim_after_s", 4, NULL }, { "dim_after_s", 86401, NULL }, { "off_after_s", 100, NULL },
        { "off_after_s", 86401, NULL }, { "dim_level", 0, NULL }, { "dim_level", 101, NULL },
        { "on_lock", 0, "sleep" }, { "touch_awake_s", 4, NULL }, { "touch_awake_s", 3601, NULL },
        { "static_limit_s", 59, NULL }, { "static_limit_s", 86401, NULL },
        { "wake_on_touch", 1, NULL }, { "always_on_clock", 0, NULL }, { "pixel_shift", 1, NULL },
    };
    setup();
    for (size_t i = 0; i < sizeof BAD / sizeof BAD[0]; i++) {
        uint8_t buf[64];
        m80_cbor_writer_t w;
        m80_cbor_writer_init(&w, buf, sizeof buf);
        m80_cbor_map_begin(&w);
        if (BAD[i].text) m80_cbor_kv_text(&w, BAD[i].key, BAD[i].text);
        else m80_cbor_kv_uint(&w, BAD[i].key, BAD[i].v);      /* (a uint where a bool belongs is a bad type) */
        m80_cbor_map_end(&w);
        m80_reply_t r;
        size_t n;
        CHECK_EQ_INT(call(M80_KIND_REQ, POWER_M_POLICY_SET, buf, (size_t)m80_cbor_writer_finish(&w), &r, &n),
                     M80_ERR_BAD_PAYLOAD);
        CHECK(r.err_msg != NULL);
        CHECK_STR(r.err_msg, BAD[i].key);
    }
    m80_reply_t r;
    size_t n;
    CHECK_EQ_INT(call(M80_KIND_REQ, POWER_M_POLICY_SET, NULL, 0, &r, &n), M80_ERR_BAD_PAYLOAD); /* not a map */
    CHECK_STR(r.err_msg, "policy");
    CHECK_EQ_INT(g_saves, 0);
    teardown();
}

/* The ERR frame on the wire, byte for byte (vector power_policy_set_err), through a real link endpoint. */
typedef struct { uint8_t out[8192]; size_t len; } wire_t;
static int wire_write(void *ctx, const uint8_t *d, size_t n)
{
    wire_t *w = (wire_t *)ctx;
    if (n > sizeof w->out - w->len) return -1;
    memcpy(w->out + w->len, d, n);
    w->len += n;
    return (int)n;
}

static void test_power_chan_policy_set_err_frame(void)
{
    static m80_link_t link;
    static wire_t wire;
    setup();
    wire.len = 0;
    const m80_link_port_t port = { .write = wire_write, .write_ctx = &wire };
    m80_link_init(&link, &port);
    CHECK_EQ_INT(m80_reg_attach(&link) > 0, 1);
    uint8_t body[32], frame[64];
    m80_cbor_writer_t w;
    m80_cbor_writer_init(&w, body, sizeof body);
    m80_cbor_map_begin(&w);
    m80_cbor_kv_uint(&w, "dim_after_s", 1);
    m80_cbor_map_end(&w);
    const m80_hdr_t h = { M80_PROTO_VER, POWER_CHAN, M80_KIND_REQ, 21, POWER_M_POLICY_SET };
    int fl = m80_frame_encode(&h, body, (size_t)m80_cbor_writer_finish(&w), M80_MAX_FRAME, frame, sizeof frame);
    CHECK(fl > 0);
    m80_link_feed(&link, frame, (size_t)fl);
    const golden_vec_t *v = golden_find("power_policy_set_err");
    CHECK(v != NULL);
    CHECK_MEM(wire.out, wire.len, v->wire, v->wire_len);
    teardown();
}

static void test_power_chan_user_state_vectors(void)
{
    setup();
    m80_reply_t r;
    size_t n;
    CHECK_EQ_INT(call_vec("power_user_state_display_off", &r, &n), 0);
    CHECK_EQ_INT(power_core_state(), POWER_OFF);
    CHECK_EQ_INT(g_transitions, 1);
    CHECK_EQ_INT(g_last.why, POWER_WHY_HOST_DISPLAY_OFF);
    CHECK_EQ_INT(n, 0);                                       /* an EVT gets no reply */
    g_now += 1000;
    CHECK_EQ_INT(call_vec("power_user_state_active", &r, &n), 0);
    CHECK_EQ_INT(power_core_state(), POWER_ON);
    CHECK_EQ_INT(g_last.why, POWER_WHY_HOST_ACTIVE);
    CHECK_EQ_INT(g_last.t_ms, g_now);
    g_now += 200000;                                          /* idle_s 180 > dim_after_s 120 */
    CHECK_EQ_INT(call_vec("power_user_state_idle", &r, &n), 0);
    CHECK_EQ_INT(power_core_state(), POWER_DIM);
    CHECK_EQ_INT(g_last.why, POWER_WHY_HOST_IDLE);
    /* malformed: ignored (an EVT), ERR 2 if sent as a REQ */
    static const uint8_t bad[] = { 0xA1, 0x65, 's', 't', 'a', 't', 'e', 0x63, 'z', 'z', 'z' };
    CHECK_EQ_INT(call(M80_KIND_REQ, POWER_M_USER_STATE, bad, sizeof bad, &r, &n), M80_ERR_BAD_PAYLOAD);
    CHECK_STR(r.err_msg, "state");
    CHECK_EQ_INT(power_core_state(), POWER_DIM);
    teardown();
}

static void test_power_chan_override(void)
{
    setup();
    m80_reply_t r;
    size_t n;
    CHECK_EQ_INT(call_vec("power_override_req", &r, &n), 0);  /* awake for 3600 s */
    CHECK_EQ_INT(n, 1);
    CHECK_EQ_INT(g_reply[0], 0xA0);
    /* (wave 1 kept it without any frame; an OVERRIDE now ends after 90 s without contact, D2 -- test_power_kb.c --
     * so the host keeps the link alive here: a frame just before every tick) */
    g_contact_age = 0;
    for (int i = 0; i < 300; i++) {
        g_now += 10 * 1000;
        power_core_tick();
    }
    CHECK_EQ_INT(power_core_state(), POWER_ON);
    static const uint8_t sleep[] = { 0xA1, 0x64, 'm', 'o', 'd', 'e', 0x65, 's', 'l', 'e', 'e', 'p' };
    CHECK_EQ_INT(call(M80_KIND_REQ, POWER_M_OVERRIDE, sleep, sizeof sleep, &r, &n), 0);
    CHECK_EQ_INT(power_core_state(), POWER_OFF);
    CHECK_EQ_INT(g_last.why, POWER_WHY_OVERRIDE);
    static const uint8_t bad_mode[] = { 0xA1, 0x64, 'm', 'o', 'd', 'e', 0x63, 'n', 'a', 'p' };
    CHECK_EQ_INT(call(M80_KIND_REQ, POWER_M_OVERRIDE, bad_mode, sizeof bad_mode, &r, &n), M80_ERR_BAD_PAYLOAD);
    CHECK_STR(r.err_msg, "mode");
    static const uint8_t bad_for[] = { 0xA2, 0x64, 'm', 'o', 'd', 'e', 0x64, 'n', 'o', 'n', 'e',
                                       0x65, 'f', 'o', 'r', '_', 's', 0x20 };      /* -1 */
    CHECK_EQ_INT(call(M80_KIND_REQ, POWER_M_OVERRIDE, bad_for, sizeof bad_for, &r, &n), M80_ERR_BAD_PAYLOAD);
    CHECK_STR(r.err_msg, "for_s");
    teardown();
}

static void test_power_chan_display_payloads_match_vectors(void)
{
    uint8_t buf[64];
    m80_cbor_writer_t w;
    m80_cbor_writer_init(&w, buf, sizeof buf);
    power_display_write(&w, POWER_DIM, POWER_WHY_TIMER, 123456);
    const golden_vec_t *v = golden_find("power_display_evt_dim");
    CHECK(v && v->method == POWER_M_DISPLAY && v->kind == M80_KIND_EVT);
    CHECK_MEM(buf, (size_t)m80_cbor_writer_finish(&w), v->payload, v->payload_len);
    m80_cbor_writer_init(&w, buf, sizeof buf);
    power_display_write(&w, POWER_OFF, POWER_WHY_HOST_DISPLAY_OFF, 130000);
    v = golden_find("power_display_evt_off");
    CHECK_MEM(buf, (size_t)m80_cbor_writer_finish(&w), v->payload, v->payload_len);
}

static void test_power_chan_history(void)
{
    /* the vector's two events: off/timer at 1000, then on/touch at 5000 -> newest first */
    static power_sm_t sm;
    memset(&sm, 0, sizeof sm);
    sm.hist[0] = (power_event_t){ POWER_OFF, POWER_WHY_TIMER, 1000 };
    sm.hist[1] = (power_event_t){ POWER_ON, POWER_WHY_TOUCH, 5000 };
    sm.hist_head = 2;
    sm.hist_n = 2;
    uint8_t buf[256];
    m80_cbor_writer_t w;
    m80_cbor_writer_init(&w, buf, sizeof buf);
    power_history_write(&w, &sm, POWER_HISTORY_LEN);
    const golden_vec_t *v = golden_find("power_history_rsp");
    CHECK(v != NULL);
    CHECK_MEM(buf, (size_t)m80_cbor_writer_finish(&w), v->payload, v->payload_len);

    /* through the handler: boot, then two transitions */
    setup();
    static const uint8_t off[] = { 0xA1, 0x65, 's', 't', 'a', 't', 'e', 0x6B, 'd', 'i', 's', 'p', 'l', 'a', 'y', '_', 'o', 'f', 'f' };
    m80_reply_t r;
    size_t n;
    g_now = 2000;
    call(M80_KIND_EVT, POWER_M_USER_STATE, off, sizeof off, &r, &n);
    g_now = 3000;
    CHECK(power_core_touch_down());                            /* OFF: swallowed, wakes */
    CHECK_EQ_INT(call(M80_KIND_REQ, POWER_M_HISTORY, NULL, 0, &r, &n), 0);
    m80_cbor_item_t root, events, e, x;
    CHECK(m80_cbor_parse(g_reply, n, &root));
    CHECK(m80_cbor_map_get(root, "events", &events));
    CHECK_EQ_INT(m80_cbor_count(events), 3);
    const char *want[3][2] = { { "on", "touch" }, { "off", "host_display_off" }, { "on", "boot" } };
    const uint64_t want_t[3] = { 3000, 2000, 1000 };
    for (int i = 0; i < 3; i++) {
        char s[24];
        uint64_t t;
        CHECK(m80_cbor_array_at(events, (size_t)i, &e));
        CHECK(m80_cbor_map_get(e, "state", &x) && m80_cbor_get_text_buf(x, s, sizeof s));
        CHECK_STR(s, want[i][0]);
        CHECK(m80_cbor_map_get(e, "why", &x) && m80_cbor_get_text_buf(x, s, sizeof s));
        CHECK_STR(s, want[i][1]);
        CHECK(m80_cbor_map_get(e, "t_ms", &x) && m80_cbor_get_uint(x, &t));
        CHECK_EQ_INT(t, want_t[i]);
    }
    teardown();
}

static void test_power_chan_unknown_methods(void)
{
    setup();
    m80_reply_t r;
    size_t n;
    CHECK_EQ_INT(call(M80_KIND_REQ, POWER_M_DISPLAY, NULL, 0, &r, &n), M80_ERR_UNKNOWN_METHOD); /* dev -> host only */
    CHECK_EQ_INT(call(M80_KIND_REQ, 0x7FFF, NULL, 0, &r, &n), M80_ERR_UNKNOWN_METHOD);
    CHECK(r.err_msg == NULL);
    CHECK_EQ_INT(call(M80_KIND_EVT, POWER_M_POLICY_SET, NULL, 0, &r, &n), 0);              /* EVTs: ignored */
    teardown();
}

/* the core: first touch while not ON is swallowed and wakes; a HELLO applies at once, but the platform hears of a
 * transition only at the next tick */
static void test_power_core_touch_and_hello(void)
{
    setup();
    CHECK(!power_core_touch_down());                           /* ON: delivered */
    power_core_user_state(POWER_USER_DISPLAY_OFF, 0);
    CHECK_EQ_INT(power_core_state(), POWER_ON);                /* (still within the touch's window) */
    g_now += 31000;
    power_core_tick();
    CHECK_EQ_INT(power_core_state(), POWER_OFF);
    CHECK(power_core_touch_down());                            /* OFF: swallowed ... */
    CHECK_EQ_INT(power_core_state(), POWER_ON);                /* ... and woke the display */
    CHECK_EQ_INT(g_last.why, POWER_WHY_TOUCH);
    CHECK(!power_core_touch_down());                           /* the next one is delivered */
    const int before = g_transitions;
    power_core_hello();
    CHECK_EQ_INT(g_transitions, before);                       /* nothing reaches the platform inside the hook ... */
    power_sm_t sm;
    power_core_snapshot(&sm);
    CHECK_EQ_INT(sm.host, POWER_HOST_NONE);                    /* ... but the HELLO applied at once (it was deferred to
                                                                  the next tick in wave 1, which wiped a USER_STATE or
                                                                  OVERRIDE sent right after the handshake) */
    power_core_tick();
    power_core_snapshot(&sm);
    CHECK_EQ_INT(sm.host, POWER_HOST_NONE);
    power_core_usb(true);
    CHECK_EQ_INT(power_core_state(), POWER_ON);                /* still in the touch window */
    g_now += 30000;
    power_core_tick();
    CHECK_EQ_INT(power_core_state(), POWER_OFF);
    CHECK_EQ_INT(g_last.why, POWER_WHY_USB_SUSPEND);
    power_core_usb(false);
    CHECK_EQ_INT(power_core_state(), POWER_ON);                /* no live host: resume wakes */
    CHECK_EQ_INT(g_last.why, POWER_WHY_USB_RESUME);
    teardown();
}

TT_SUITE(run_power_chan_tests, 1000)
{
    RUN(test_power_chan_registered);
    RUN(test_power_chan_policy_get_matches_vector);
    RUN(test_power_chan_policy_set_roundtrip);
    RUN(test_power_chan_policy_set_errors);
    RUN(test_power_chan_policy_set_err_frame);
    RUN(test_power_chan_user_state_vectors);
    RUN(test_power_chan_override);
    RUN(test_power_chan_display_payloads_match_vectors);
    RUN(test_power_chan_history);
    RUN(test_power_chan_unknown_methods);
    RUN(test_power_core_touch_and_hello);
}
