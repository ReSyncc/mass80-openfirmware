/*
 * docs/contracts/gaps1/ rows 6 and 9 in the power core, against that contract's golden frames (fixtures/vectors.json,
 * gaps1_power_*): POLICY_SET / POLICY_GET with the user's `brightness`, held back while a keyboard report of
 * `brightness` is pending; REFRESH (channel 6 method 7) answered at once, refused unless ON and while a pass runs, a
 * retry answered from the reply cache; and the lock rule (nothing the platform does slowly runs under the power lock).
 * The platform is a fake: the level (as the settings key), the pending report, the refresh pass, the lock.
 */
#include <stdlib.h>
#include "tiny_test.h"
#include "vectors.h"
#include "m80_reg.h"
#include "power_core.h"

/* ---- fake platform ---- */
static uint64_t g_now;
static bool g_locked;            /* the power lock is held */
static int g_lock_violations;    /* a platform call that must run without the lock ran under it */
static uint8_t g_level;          /* the settings key `brightness` */
static int g_level_sets;
static bool g_level_fails;
static bool g_pending;           /* a keyboard report of `brightness` waits for its answer */
static const char *g_pending_key;
static int g_refresh_starts;
static bool g_refresh_running;
static int g_saves, g_unlocked;
static power_policy_t g_saved;

static uint64_t fake_now(void) { return g_now; }
static void fake_lock(void) { g_locked = true; }
static void fake_unlock(void) { g_locked = false; }
static void no_lock_here(void) { if (g_locked) g_lock_violations++; }
static void fake_transition(const power_sm_t *sm) { (void)sm; }
static void fake_policy(const power_policy_t *p, bool persist)
{
    no_lock_here();
    if (persist) {
        g_saves++;
        g_saved = *p;
    }
}
static void fake_unlocked(void) { no_lock_here(); g_unlocked++; }
static bool fake_pending(const char *key)
{
    no_lock_here();
    g_pending_key = key;
    return g_pending;
}
static uint8_t fake_level(void) { no_lock_here(); return g_level; }
static bool fake_set_level(uint8_t v)
{
    no_lock_here();
    if (g_level_fails) return false;
    g_level = v;
    g_level_sets++;
    return true;
}
static void fake_refresh_start(void) { no_lock_here(); g_refresh_starts++; g_refresh_running = true; }
static bool fake_refresh_busy(void) { no_lock_here(); return g_refresh_running; }

static const power_platform_t FAKE = {
    .now_ms = fake_now, .lock = fake_lock, .unlock = fake_unlock, .on_transition = fake_transition,
    .on_policy = fake_policy, .unlocked = fake_unlocked, .sd_pending = fake_pending, .brightness = fake_level,
    .set_brightness = fake_set_level, .refresh_start = fake_refresh_start, .refresh_busy = fake_refresh_busy,
};

static void setup(void)
{
    power_policy_t p;
    power_policy_default(&p);
    g_now = 1000;
    g_locked = false;
    g_lock_violations = 0;
    g_level = 80;                  /* the firmware's default level (services/settings.c) */
    g_level_sets = 0;
    g_level_fails = false;
    g_pending = false;
    g_pending_key = NULL;
    g_refresh_starts = 0;
    g_refresh_running = false;
    g_saves = g_unlocked = 0;
    power_core_set_platform(&FAKE);
    power_core_init(&p);
    power_core_started();
}

static void teardown(void) { power_core_set_platform(NULL); }

/* ---- the registered handler, called directly ---- */
static uint8_t g_reply[1024];

static int call(uint16_t method, const uint8_t *payload, size_t n, m80_reply_t *r, size_t *out_len)
{
    const m80_reg_channel_t *c = m80_reg_channel(POWER_CHAN);
    m80_msg_t m = { 0 };
    m.chan = POWER_CHAN;
    m.kind = M80_KIND_REQ;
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
    return call(v->method, v->payload, v->payload_len, r, n);
}

/* a policy map of up to two (key, uint) pairs */
static size_t policy_map(uint8_t *buf, size_t cap, const char *k1, uint64_t v1, const char *k2, uint64_t v2)
{
    m80_cbor_writer_t w;
    m80_cbor_writer_init(&w, buf, cap);
    m80_cbor_map_begin(&w);
    if (k1) m80_cbor_kv_uint(&w, k1, v1);
    if (k2) m80_cbor_kv_uint(&w, k2, v2);
    m80_cbor_map_end(&w);
    return (size_t)m80_cbor_writer_finish(&w);
}

/* ---- a real link endpoint writing into a buffer ---- */
typedef struct { uint8_t out[2048]; size_t len; } wire_t;
static int wire_write(void *ctx, const uint8_t *d, size_t n)
{
    wire_t *w = (wire_t *)ctx;
    if (n > sizeof w->out - w->len) return -1;
    memcpy(w->out + w->len, d, n);
    w->len += n;
    return (int)n;
}
static uint32_t g_link_ms;
static uint32_t link_now(void) { return g_link_ms; }

/* ------------------------------------------------------------------------------------------------ row 6 */
static void test_gaps1_policy_set_brightness_vector(void)
{
    setup();
    m80_reply_t r;
    size_t n;
    CHECK_EQ_INT(call_vec("gaps1_power_policy_set_brightness_req", &r, &n), 0);
    CHECK(n == 1 && g_reply[0] == 0xA0);                         /* {} */
    CHECK_EQ_INT(g_level, 55);                                   /* the user's level, as control SET sets it */
    CHECK_EQ_INT(g_level_sets, 1);
    CHECK_STR(g_pending_key, "brightness");
    CHECK_EQ_INT(g_saves, 0);                                    /* the rest is the defaults: the blob untouched */
    power_policy_t p, d;
    power_core_get_policy(&p);
    power_policy_default(&d);
    CHECK(memcmp(&p, &d, sizeof p) == 0);                        /* the policy struct carries no level */
    /* without the key the level is unchanged */
    uint8_t buf[64];
    size_t len = policy_map(buf, sizeof buf, "dim_level", 20, NULL, 0);
    CHECK_EQ_INT(call(POWER_M_POLICY_SET, buf, len, &r, &n), 0);
    CHECK_EQ_INT(g_level, 55);
    CHECK_EQ_INT(g_level_sets, 1);
    CHECK_EQ_INT(g_saves, 1);
    CHECK_EQ_INT(g_saved.dim_level, 20);
    /* POLICY_GET reports the level in force */
    CHECK_EQ_INT(call(POWER_M_POLICY_GET, NULL, 0, &r, &n), 0);
    m80_cbor_item_t root, x;
    uint64_t v;
    CHECK(m80_cbor_parse(g_reply, n, &root));
    CHECK(m80_cbor_map_get(root, "brightness", &x) && m80_cbor_get_uint(x, &v));
    CHECK_EQ_INT(v, 55);
    CHECK(m80_cbor_map_get(root, "dim_level", &x) && m80_cbor_get_uint(x, &v));
    CHECK_EQ_INT(v, 20);
    CHECK_EQ_INT(g_lock_violations, 0);
    teardown();
}

static void test_gaps1_policy_get_brightness_vector(void)
{
    setup();
    m80_reply_t r;
    size_t n;
    const golden_vec_t *rsp = golden_find("gaps1_power_policy_get_brightness_rsp");
    CHECK(rsp != NULL && rsp->method == POWER_M_POLICY_GET);
    CHECK_EQ_INT(call(POWER_M_POLICY_GET, NULL, 0, &r, &n), 0);
    CHECK_MEM(g_reply, n, rsp->payload, rsp->payload_len);      /* the defaults and the level 80, byte for byte */
    /* a platform without a level (the host default) answers the policy alone, as before */
    power_core_set_platform(NULL);
    const golden_vec_t *old = golden_find("power_policy_get_rsp");
    CHECK_EQ_INT(call(POWER_M_POLICY_GET, NULL, 0, &r, &n), 0);
    CHECK_MEM(g_reply, n, old->payload, old->payload_len);
    teardown();
}

/* 101 -> ERR 2 "brightness", and nothing of that request applies (the other keys neither) */
static void test_gaps1_policy_set_brightness_err(void)
{
    setup();
    m80_reply_t r;
    size_t n;
    uint8_t buf[96];
    size_t len = policy_map(buf, sizeof buf, "dim_after_s", 10, "brightness", 101);
    CHECK_EQ_INT(call(POWER_M_POLICY_SET, buf, len, &r, &n), M80_ERR_BAD_PAYLOAD);
    CHECK_STR(r.err_msg, "brightness");
    CHECK_EQ_INT(g_level, 80);
    CHECK_EQ_INT(g_level_sets, 0);
    CHECK_EQ_INT(g_saves, 0);
    power_policy_t p;
    power_core_get_policy(&p);
    CHECK_EQ_INT(p.dim_after_s, 120);
    /* checked after every other key: a bad dim_level is named first */
    len = policy_map(buf, sizeof buf, "brightness", 101, "dim_level", 0);
    CHECK_EQ_INT(call(POWER_M_POLICY_SET, buf, len, &r, &n), M80_ERR_BAD_PAYLOAD);
    CHECK_STR(r.err_msg, "dim_level");
    /* the ERR frame on the wire is the vector's (seq 849) */
    static m80_link_t link;
    static wire_t wire;
    wire.len = 0;
    const golden_vec_t *err = golden_find("gaps1_power_policy_set_brightness_err");
    CHECK(err != NULL);
    len = policy_map(buf, sizeof buf, "brightness", 101, NULL, 0);
    uint8_t frame[128];
    const m80_hdr_t h = { M80_PROTO_VER, POWER_CHAN, M80_KIND_REQ, err->seq, POWER_M_POLICY_SET };
    int fl = m80_frame_encode(&h, buf, len, M80_MAX_FRAME, frame, sizeof frame);
    CHECK(fl > 0);
    const m80_link_port_t port = { .write = wire_write, .write_ctx = &wire };
    m80_link_init(&link, &port);
    CHECK(m80_reg_attach(&link) > 0);
    m80_link_feed(&link, frame, (size_t)fl);
    CHECK_MEM(wire.out, wire.len, err->wire, err->wire_len);
    CHECK_EQ_INT(g_level, 80);
    /* a level that cannot be stored: ERR 7, the policy untouched */
    g_level_fails = true;
    len = policy_map(buf, sizeof buf, "dim_after_s", 10, "brightness", 30);
    CHECK_EQ_INT(call(POWER_M_POLICY_SET, buf, len, &r, &n), M80_ERR_INTERNAL);
    CHECK_STR(r.err_msg, "brightness");
    power_core_get_policy(&p);
    CHECK_EQ_INT(p.dim_after_s, 120);
    CHECK_EQ_INT(g_lock_violations, 0);
    teardown();
}

/* A keyboard report of brightness pending: the policy's level is held back, the rest applies; after the answer the
 * next POLICY_SET applies its level. */
static void test_gaps1_brightness_held_while_a_report_is_pending(void)
{
    setup();
    m80_reply_t r;
    size_t n;
    g_level = 35;                                                /* the person's value, dragged and released */
    g_pending = true;                                            /* its CHANGED is not answered yet */
    const uint32_t held0 = power_core_brightness_held();
    uint8_t buf[96];
    size_t len = policy_map(buf, sizeof buf, "brightness", 70, "dim_level", 25);
    CHECK_EQ_INT(call(POWER_M_POLICY_SET, buf, len, &r, &n), 0);
    CHECK_EQ_INT(g_level, 35);                                   /* stays the person's */
    CHECK_EQ_INT(g_level_sets, 0);
    CHECK_EQ_INT(power_core_brightness_held(), held0 + 1);
    power_policy_t p;
    power_core_get_policy(&p);
    CHECK_EQ_INT(p.dim_level, 25);                               /* the rest of the policy applied */
    CHECK_EQ_INT(g_saves, 1);
    CHECK_EQ_INT(call_vec("gaps1_power_policy_set_brightness_req", &r, &n), 0);
    CHECK_EQ_INT(g_level, 35);                                   /* (the vector's 55 too) */
    CHECK_EQ_INT(power_core_brightness_held(), held0 + 2);
    /* the report is answered: the next POLICY_SET applies */
    g_pending = false;
    CHECK_EQ_INT(call(POWER_M_POLICY_SET, buf, len, &r, &n), 0);
    CHECK_EQ_INT(g_level, 70);
    CHECK_EQ_INT(power_core_brightness_held(), held0 + 2);
    /* a bad level while pending is still ERR 2 */
    g_pending = true;
    len = policy_map(buf, sizeof buf, "brightness", 255, NULL, 0);
    CHECK_EQ_INT(call(POWER_M_POLICY_SET, buf, len, &r, &n), M80_ERR_BAD_PAYLOAD);
    CHECK_STR(r.err_msg, "brightness");
    CHECK_EQ_INT(power_core_brightness_held(), held0 + 2);
    CHECK_EQ_INT(g_lock_violations, 0);
    teardown();
}

/* ------------------------------------------------------------------------------------------------ row 9 */

/* feed a REFRESH (empty payload) with this seq through a real endpoint; returns the bytes written for it */
static size_t refresh_frame(m80_link_t *l, wire_t *w, uint16_t seq)
{
    uint8_t frame[64];
    const m80_hdr_t h = { M80_PROTO_VER, POWER_CHAN, M80_KIND_REQ, seq, POWER_M_REFRESH };
    int fl = m80_frame_encode(&h, NULL, 0, M80_MAX_FRAME, frame, sizeof frame);
    w->len = 0;
    if (fl > 0) m80_link_feed(l, frame, (size_t)fl);
    return w->len;
}

static void test_gaps1_refresh_frames(void)
{
    static m80_link_t link;
    static wire_t wire;
    setup();
    g_link_ms = 5000;
    const m80_link_port_t port = { .write = wire_write, .write_ctx = &wire, .now_ms = link_now };
    m80_link_init(&link, &port);
    CHECK(m80_reg_attach(&link) > 0);
    const golden_vec_t *req = golden_find("gaps1_power_refresh_req"), *rsp = golden_find("gaps1_power_refresh_rsp");
    const golden_vec_t *not_on = golden_find("gaps1_power_refresh_not_on_err");
    const golden_vec_t *busy = golden_find("gaps1_power_refresh_busy_err");
    CHECK(req && rsp && not_on && busy && req->method == POWER_M_REFRESH);
    /* ON: the vector's request, answered at once with the vector's frame; one pass started */
    wire.len = 0;
    m80_link_feed(&link, req->wire, req->wire_len);
    CHECK_MEM(wire.out, wire.len, rsp->wire, rsp->wire_len);
    CHECK_EQ_INT(g_refresh_starts, 1);
    /* the same seq again (a retry): the cached answer, no second pass (the handler would say "busy" now) */
    refresh_frame(&link, &wire, req->seq);
    CHECK_MEM(wire.out, wire.len, rsp->wire, rsp->wire_len);
    CHECK_EQ_INT(g_refresh_starts, 1);
    /* during the pass: ERR 3 "busy" (seq 834) */
    refresh_frame(&link, &wire, busy->seq);
    CHECK_MEM(wire.out, wire.len, busy->wire, busy->wire_len);
    CHECK_EQ_INT(g_refresh_starts, 1);
    /* the pass ended; DIM, OFF, AMBIENT: ERR 3 "display not on" (seq 833) */
    g_refresh_running = false;
    g_now += 120 * 1000;                                         /* the default timers: DIM at 120 s */
    power_core_tick();
    CHECK_EQ_INT(power_core_state(), POWER_DIM);
    refresh_frame(&link, &wire, not_on->seq);
    CHECK_MEM(wire.out, wire.len, not_on->wire, not_on->wire_len);
    g_now += 180 * 1000;
    power_core_tick();
    CHECK_EQ_INT(power_core_state(), POWER_OFF);
    g_link_ms += 20000;                                          /* (past the reply cache's window) */
    refresh_frame(&link, &wire, not_on->seq);
    CHECK_MEM(wire.out, wire.len, not_on->wire, not_on->wire_len);
    m80_reply_t r;
    size_t n;
    uint8_t buf[32];
    m80_cbor_writer_t w;
    m80_cbor_writer_init(&w, buf, sizeof buf);
    m80_cbor_map_begin(&w);
    m80_cbor_kv_bool(&w, "always_on_clock", true);
    m80_cbor_map_end(&w);
    CHECK_EQ_INT(call(POWER_M_POLICY_SET, buf, (size_t)m80_cbor_writer_finish(&w), &r, &n), 0);
    CHECK_EQ_INT(power_core_state(), POWER_OFF);                 /* (never brighter without activity) */
    power_core_touch_down();                                     /* wake, then let it go dark into AMBIENT */
    g_now += 301 * 1000;
    power_core_tick();
    CHECK_EQ_INT(power_core_state(), POWER_AMBIENT);
    CHECK_EQ_INT(call(POWER_M_REFRESH, NULL, 0, &r, &n), M80_ERR_BUSY);
    CHECK_STR(r.err_msg, "display not on");
    CHECK_EQ_INT(g_refresh_starts, 1);
    /* ON again: a map payload is ignored, a pass starts */
    power_core_touch_down();
    CHECK_EQ_INT(power_core_state(), POWER_ON);
    static const uint8_t map[] = { 0xA1, 0x61, 'x', 0x01 };
    CHECK_EQ_INT(call(POWER_M_REFRESH, map, sizeof map, &r, &n), 0);
    CHECK(n == 1 && g_reply[0] == 0xA0);
    CHECK_EQ_INT(g_refresh_starts, 2);
    CHECK_EQ_INT(g_lock_violations, 0);
    teardown();
}

/* The lock rule: on_policy (NVS) and every other platform call that may be slow run after the lock is released, and
 * every input that took the lock lets the platform send what it queued (`unlocked`), except the HELLO hook. */
static void test_gaps1_nothing_slow_under_the_lock(void)
{
    setup();
    m80_reply_t r;
    size_t n;
    uint8_t buf[64];
    size_t len = policy_map(buf, sizeof buf, "dim_after_s", 30, "brightness", 40);
    const int u0 = g_unlocked;
    CHECK_EQ_INT(call(POWER_M_POLICY_SET, buf, len, &r, &n), 0);
    CHECK_EQ_INT(g_saves, 1);
    CHECK(g_unlocked > u0);
    int u = g_unlocked;
    power_core_tick();
    CHECK(g_unlocked > u);
    u = g_unlocked;
    power_core_touch_down();
    CHECK(g_unlocked > u);
    u = g_unlocked;
    power_core_hello();
    CHECK_EQ_INT(g_unlocked, u);                                 /* no frames from a HELLO hook */
    power_core_user_state(POWER_USER_ACTIVE, 0);
    power_core_override(POWER_OVR_AWAKE, 10);
    power_core_keyboard_override(POWER_OVR_NONE, 0);
    CHECK(g_unlocked >= u + 3);
    CHECK_EQ_INT(g_lock_violations, 0);
    CHECK(!g_locked);
    teardown();
}

TT_SUITE(run_power_gaps1_tests, 1000)
{
    RUN(test_gaps1_policy_set_brightness_vector);
    RUN(test_gaps1_policy_get_brightness_vector);
    RUN(test_gaps1_policy_set_brightness_err);
    RUN(test_gaps1_brightness_held_while_a_report_is_pending);
    RUN(test_gaps1_refresh_frames);
    RUN(test_gaps1_nothing_slow_under_the_lock);
}
