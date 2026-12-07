/*
 * The core's half of "Overrides and lost contact" (docs/contracts/power/README.md): the contact source read on every
 * tick (D2 through the platform's contact_age_ms, as appstate_rx_age_ms on the device), HELLO at the next tick (D3),
 * and the keyboard overrides with their settings-device key power.override ("Follow-up lanes" item 3, P6 in unit
 * form): what is reported (the payloads of docs/contracts/settings-device/fixtures/vectors.json), until when, and what
 * a refusal does. The settings-device seam is reached only through the platform (sd_changed, the toast): fakes here,
 * never sd_* definitions (docs/EXTENDING.md, "Host tests share one binary").
 */
#include <stdlib.h>
#include "tiny_test.h"
#include "vectors.h"
#include "power_core.h"
#include "../power_kb.h"

#define S(x) ((uint64_t)(x) * 1000)

/* ---- fake platform ---- */
static uint64_t g_now;
static uint64_t g_frame_at;                     /* last frame from the host (UINT64_MAX: none) */
static bool g_attached;                         /* what sd_changed answers */
static int g_changed;                           /* sd_changed calls */
static char g_changed_key[32];
static int g_toasts;
static char g_toast[128];
static int g_transitions;
static power_event_t g_last;

static uint64_t fake_now(void) { return g_now; }
static uint32_t fake_contact_age(void)
{
    if (g_frame_at == UINT64_MAX) return UINT32_MAX;
    return (uint32_t)(g_now - g_frame_at);
}
static bool fake_sd_changed(const char *key)
{
    g_changed++;
    snprintf(g_changed_key, sizeof g_changed_key, "%s", key);
    return g_attached;
}
static void fake_toast(const char *text)
{
    g_toasts++;
    snprintf(g_toast, sizeof g_toast, "%s", text);
}
static void fake_transition(const power_sm_t *sm)
{
    g_transitions++;
    g_last = (power_event_t){ .state = (uint8_t)sm->state, .why = (uint8_t)sm->why, .t_ms = sm->since_ms };
}
static const power_platform_t FAKE = {
    .now_ms = fake_now, .on_transition = fake_transition, .contact_age_ms = fake_contact_age,
    .sd_changed = fake_sd_changed, .toast_failed = fake_toast,
};

static void setup(bool attached)
{
    power_policy_t p;
    power_policy_default(&p);
    g_now = S(1);
    g_frame_at = UINT64_MAX;
    g_attached = attached;
    g_changed = g_toasts = g_transitions = 0;
    g_changed_key[0] = g_toast[0] = 0;
    power_core_set_platform(&FAKE);
    power_core_init(&p);
}

static void teardown(void) { power_core_set_platform(NULL); }

/* a frame from the host now (any channel: the core only learns of it through the contact source) */
static void frame(void) { g_frame_at = g_now; }
/* run the link task's tick every 100 ms until `to` */
static void run_to(uint64_t to)
{
    while (g_now < to) {
        g_now = g_now + 100 > to ? to : g_now + 100;
        power_core_tick();
    }
}
static power_sm_t g_sm;
static const power_sm_t *snap(void)
{
    power_core_snapshot(&g_sm);
    return &g_sm;
}

/* ---- encode helpers ---- */
static uint8_t g_buf[128];
static size_t g_len;
static bool encode(void)
{
    m80_cbor_writer_t w;
    m80_cbor_writer_init(&w, g_buf, sizeof g_buf);
    const sd_key_t *k = power_kb_key();
    const bool r = k->encode(k->ctx, &w);
    g_len = r ? (size_t)m80_cbor_writer_finish(&w) : 0;
    return r;
}
static uint64_t encoded_for_s(void)
{
    m80_cbor_item_t root, v;
    uint64_t n = 0;
    if (!m80_cbor_parse(g_buf, g_len, &root) || !m80_cbor_map_get(root, "for_s", &v) || !m80_cbor_get_uint(v, &n))
        return 0;
    return n;
}
/* the CHANGED vector's "value" item, byte for byte */
static bool vector_value(const char *name, const uint8_t **p, size_t *n)
{
    const golden_vec_t *vec = golden_find(name);
    m80_cbor_item_t root, key, value;
    char k[32];
    if (!vec || !m80_cbor_parse(vec->payload, vec->payload_len, &root)) return false;
    if (!m80_cbor_map_get(root, "key", &key) || !m80_cbor_get_text_buf(key, k, sizeof k) || strcmp(k, POWER_KB_KEY))
        return false;
    if (!m80_cbor_map_get(root, "value", &value)) return false;
    *p = value.p;
    *n = value.n;
    return true;
}
#define CHECK_ENCODES_VECTOR(name) do { const uint8_t *vp_; size_t vn_; CHECK(vector_value(name, &vp_, &vn_)); \
                                        CHECK(encode()); CHECK_MEM(g_buf, g_len, vp_, vn_); } while (0)
static void outcome(sd_outcome_t o, const char *reason)
{
    const sd_key_t *k = power_kb_key();
    k->outcome(k->ctx, o, reason);
}

/* ------------------------------------------------------------------------------------------------ contact */
/* D2 through the core: the tick reads the contact source; a link override survives keepalives, ends 90 s after the
 * last frame, and the timers then say host_lost */
static void test_kb_core_contact_source(void)
{
    setup(false);
    power_core_user_state(POWER_USER_DISPLAY_OFF, 0);         /* dark first */
    frame();
    CHECK_EQ_INT(power_core_state(), POWER_OFF);
    power_core_override(POWER_OVR_AWAKE, 0);                  /* OVERRIDE, until cancelled */
    CHECK_EQ_INT(power_core_state(), POWER_ON);
    CHECK_EQ_INT(g_last.why, POWER_WHY_OVERRIDE);
    power_origin_t o;
    CHECK_EQ_INT(power_core_ovr(&o), POWER_OVR_AWAKE);
    CHECK_EQ_INT(o, POWER_ORIGIN_LINK);
    for (int i = 0; i < 30; i++) {                            /* P1: keepalives every 10 s for 5 min */
        run_to(g_now + S(10));
        frame();
    }
    CHECK_EQ_INT(power_core_ovr(NULL), POWER_OVR_AWAKE);
    CHECK_EQ_INT(snap()->host, POWER_HOST_LOST);              /* the user state lapsed (D6) */
    CHECK_EQ_INT(power_core_state(), POWER_ON);
    const uint64_t last = g_now;                              /* P2: then nothing at all */
    run_to(last + S(89));
    CHECK_EQ_INT(power_core_ovr(NULL), POWER_OVR_AWAKE);
    run_to(last + S(90));
    CHECK_EQ_INT(power_core_ovr(NULL), POWER_OVR_NONE);
    CHECK_EQ_INT(power_core_state(), POWER_ON);
    CHECK(snap()->contact_ms == last);
    run_to(last + S(90 + 119));
    CHECK_EQ_INT(power_core_state(), POWER_ON);
    run_to(last + S(90 + 120));
    CHECK_EQ_INT(power_core_state(), POWER_DIM);
    CHECK_EQ_INT(g_last.why, POWER_WHY_HOST_LOST);
    frame();                                                  /* a frame now does not bring it back */
    run_to(g_now + S(1));
    CHECK_EQ_INT(power_core_ovr(NULL), POWER_OVR_NONE);
    teardown();

    /* before any frame the source says "never": nothing is recorded */
    setup(false);
    run_to(S(50));
    CHECK(!snap()->has_contact);
    frame();
    run_to(S(51));
    CHECK(snap()->has_contact && snap()->contact_ms == S(50));
    teardown();
}

/* D3 through the core: a HELLO ends every override, the keyboard's too, at once -- so the awake the service re-sends
 * right after the handshake (S1), before the link task's next tick, is kept; a transition the HELLO causes reaches the
 * platform at the next tick (no frame from the HELLO hook), once */
static void test_kb_core_hello_ends_overrides(void)
{
    setup(false);
    power_core_override(POWER_OVR_AWAKE, 3600);
    frame();
    power_core_hello();
    CHECK_EQ_INT(power_core_ovr(NULL), POWER_OVR_NONE);
    power_core_override(POWER_OVR_AWAKE, 3500);               /* S1: re-sent within the same handshake */
    frame();
    run_to(g_now + 100);
    power_origin_t o;
    CHECK_EQ_INT(power_core_ovr(&o), POWER_OVR_AWAKE);        /* (wave 1 deferred the HELLO and wiped it here) */
    CHECK_EQ_INT(o, POWER_ORIGIN_LINK);
    power_core_keyboard_override(POWER_OVR_AWAKE, 3600);
    power_core_hello();
    CHECK_EQ_INT(power_core_ovr(NULL), POWER_OVR_NONE);
    run_to(g_now + 100);
    CHECK_EQ_INT(power_core_state(), POWER_ON);
    /* a USER_STATE right after the handshake is kept too */
    power_core_hello();
    power_core_user_state(POWER_USER_IDLE, 0);
    run_to(g_now + 100);
    CHECK_EQ_INT(snap()->host, POWER_HOST_LIVE);
    teardown();

    /* a HELLO that changes the display state: the platform hears of it at the next tick, once */
    setup(false);
    power_policy_t p;
    power_policy_default(&p);
    p.dim_after_s = 30;
    p.off_after_s = 60;
    power_core_init(&p);
    power_core_user_state(POWER_USER_ACTIVE, 0);              /* the old host's live "active" (last input at 1 s) */
    run_to(S(80));
    CHECK_EQ_INT(power_core_state(), POWER_ON);
    const int before = g_transitions;
    power_core_hello();                                       /* its word dropped: the timers say OFF */
    CHECK_EQ_INT(power_core_state(), POWER_OFF);
    CHECK_EQ_INT(g_transitions, before);
    const uint64_t t_hello = g_now;
    run_to(g_now + 100);
    CHECK_EQ_INT(g_transitions, before + 1);
    CHECK_EQ_INT(g_last.state, POWER_OFF);
    CHECK(g_last.t_ms == t_hello);
    run_to(g_now + 1000);
    CHECK_EQ_INT(g_transitions, before + 1);
    /* an input in between reports its own transition; nothing is left over for the tick */
    power_core_touch_down();
    power_core_user_state(POWER_USER_ACTIVE, 0);
    run_to(g_now + S(40));
    CHECK_EQ_INT(power_core_state(), POWER_ON);
    const int b2 = g_transitions;
    power_core_hello();                                       /* DIM (40 s since the last input), pending */
    CHECK_EQ_INT(power_core_state(), POWER_DIM);
    power_core_touch_down();                                  /* ON "touch", reported now */
    CHECK_EQ_INT(g_transitions, b2 + 1);
    CHECK_EQ_INT(g_last.why, POWER_WHY_TOUCH);
    run_to(g_now + 100);
    CHECK_EQ_INT(g_transitions, b2 + 1);
    teardown();
}

/* ------------------------------------------------------------------------------------------------ keyboard */
static void test_kb_key_registration(void)
{
    const sd_key_t *k = power_kb_key();
    CHECK(k != NULL);
    CHECK_STR(k->key, "power.override");
    CHECK_STR(k->id, "power_key");
    CHECK(k->label == NULL);                                  /* the toast is ours (Keep awake / Sleep now) */
    CHECK(k->encode != NULL && k->outcome != NULL);
}

/* No computer attached: the keyboard's own override, never reported later (README "Keyboard overrides") */
static void test_kb_no_computer(void)
{
    setup(false);
    power_core_user_state(POWER_USER_DISPLAY_OFF, 0);
    power_core_keyboard_override(POWER_OVR_AWAKE, 3600);      /* Keep awake on */
    CHECK_EQ_INT(g_changed, 1);
    CHECK_STR(g_changed_key, "power.override");
    power_origin_t o;
    CHECK_EQ_INT(power_core_ovr(&o), POWER_OVR_AWAKE);
    CHECK_EQ_INT(o, POWER_ORIGIN_KEYBOARD);
    CHECK_EQ_INT(power_core_state(), POWER_ON);
    CHECK_EQ_INT(g_last.why, POWER_WHY_OVERRIDE);
    CHECK(!encode());                                         /* never reported, not even after a link */
    run_to(S(300));                                           /* P5: 5 min without any frame */
    CHECK_EQ_INT(power_core_ovr(&o), POWER_OVR_AWAKE);
    CHECK_EQ_INT(o, POWER_ORIGIN_KEYBOARD);
    run_to(S(1 + 3600) - 100);
    CHECK_EQ_INT(power_core_ovr(NULL), POWER_OVR_AWAKE);
    run_to(S(1 + 3600));                                      /* ends at its 3600 s */
    CHECK_EQ_INT(power_core_ovr(NULL), POWER_OVR_NONE);
    CHECK_EQ_INT(power_core_state(), POWER_ON);
    CHECK_EQ_INT(g_toasts, 0);
    teardown();
}

/* Attached: Keep awake reports {"mode": "awake", "for_s": <seconds left>} (vector settings_device_changed_awake_req
 * at once), rounded up, until its end; the service's OVERRIDE replaces it (origin link, P6) and D2 applies */
static void test_kb_awake_report_and_replacement(void)
{
    setup(true);
    power_core_keyboard_override(POWER_OVR_AWAKE, 3600);
    CHECK_EQ_INT(g_changed, 1);
    CHECK_ENCODES_VECTOR("settings_device_changed_awake_req");
    g_now += 500;
    CHECK(encode());
    CHECK_EQ_INT(encoded_for_s(), 3600);                      /* rounded up */
    g_now += 500;
    CHECK(encode());
    CHECK_EQ_INT(encoded_for_s(), 3599);
    run_to(S(1 + 3599) + 500);
    CHECK(encode());
    CHECK_EQ_INT(encoded_for_s(), 1);                         /* never 0, which would mean "until cancelled" */
    run_to(S(1 + 3600));
    CHECK(!encode());                                         /* its end passed */
    teardown();

    /* P6: the test acting as the host answers ok and sends OVERRIDE awake with the time left */
    setup(true);
    power_core_hello();
    frame();
    run_to(S(2));
    power_core_keyboard_override(POWER_OVR_AWAKE, 3600);
    CHECK(encode());
    const uint64_t left = encoded_for_s();
    CHECK(left >= 1 && left <= 3600);
    outcome(SD_OUTCOME_OK, NULL);
    power_core_override(POWER_OVR_AWAKE, (uint32_t)left);     /* what m80d sends inside apply */
    frame();
    power_origin_t o;
    CHECK_EQ_INT(power_core_ovr(&o), POWER_OVR_AWAKE);
    CHECK_EQ_INT(o, POWER_ORIGIN_LINK);
    CHECK(!encode());                                         /* replaced by the link: nothing to report */
    CHECK_EQ_INT(g_toasts, 0);
    const uint64_t last = g_now;                              /* then P2 holds */
    run_to(last + S(89));
    CHECK_EQ_INT(power_core_ovr(NULL), POWER_OVR_AWAKE);
    run_to(last + S(90));
    CHECK_EQ_INT(power_core_ovr(NULL), POWER_OVR_NONE);
    run_to(last + S(90 + 120));
    CHECK_EQ_INT(power_core_state(), POWER_DIM);
    CHECK_EQ_INT(g_last.why, POWER_WHY_HOST_LOST);
    teardown();
}

/* Sleep now reports {"mode": "sleep"} until a touch ends it; Keep awake off reports {"mode": "none"} */
static void test_kb_sleep_and_none_reports(void)
{
    setup(true);
    power_core_keyboard_override(POWER_OVR_SLEEP, 0);
    CHECK_EQ_INT(power_core_state(), POWER_OFF);
    CHECK_EQ_INT(g_last.why, POWER_WHY_OVERRIDE);
    CHECK_ENCODES_VECTOR("settings_device_changed_sleep_req");
    CHECK(power_core_touch_down());                           /* swallowed, wakes, ends the sleep */
    CHECK_EQ_INT(power_core_state(), POWER_ON);
    CHECK(!encode());                                         /* ended by a touch */

    power_core_override(POWER_OVR_AWAKE, 0);                  /* a link awake (from the desktop) */
    power_core_keyboard_override(POWER_OVR_NONE, 0);          /* the switch turned off: ends it, whatever origin */
    CHECK_EQ_INT(power_core_ovr(NULL), POWER_OVR_NONE);
    CHECK_ENCODES_VECTOR("settings_device_changed_none_req");
    run_to(S(400));
    CHECK(encode());                                          /* "none" has no end of its own ... */
    power_core_override(POWER_OVR_SLEEP, 0);
    CHECK(!encode());                                         /* ... until an OVERRIDE from the link replaces it */
    CHECK_EQ_INT(g_changed, 2);
    teardown();
}

/* An override ended only by a HELLO is still reported (the same computer re-applies it after the handshake); any
 * other end is not */
static void test_kb_hello_keeps_the_report(void)
{
    setup(true);
    power_core_keyboard_override(POWER_OVR_AWAKE, 3600);
    run_to(S(100));
    power_core_hello();
    run_to(S(101));
    CHECK_EQ_INT(power_core_ovr(NULL), POWER_OVR_NONE);       /* D3 */
    CHECK(encode());
    CHECK_EQ_INT(encoded_for_s(), 3600 - 100);                /* the same end as chosen on the keyboard */
    run_to(S(1 + 3600));
    CHECK(!encode());

    power_core_keyboard_override(POWER_OVR_SLEEP, 0);
    power_core_hello();
    run_to(g_now + 100);
    CHECK(encode());                                          /* a sleep a HELLO ended: still reported ... */
    CHECK_ENCODES_VECTOR("settings_device_changed_sleep_req");
    power_core_touch_down();
    CHECK(!encode());                                         /* ... until the person touches the screen */
    teardown();
}

/* REJECTED ends the keyboard override if it is still the keyboard's (never brightening) and shows the toast;
 * DROPPED and OK change nothing */
static void test_kb_outcomes(void)
{
    setup(true);
    power_core_keyboard_override(POWER_OVR_AWAKE, 3600);
    run_to(S(200));
    CHECK_EQ_INT(power_core_state(), POWER_ON);
    outcome(SD_OUTCOME_DROPPED, NULL);
    outcome(SD_OUTCOME_OK, NULL);
    CHECK_EQ_INT(power_core_ovr(NULL), POWER_OVR_AWAKE);
    CHECK_EQ_INT(g_toasts, 0);
    outcome(SD_OUTCOME_REJECTED, "refused");
    CHECK_EQ_INT(power_core_ovr(NULL), POWER_OVR_NONE);
    CHECK_EQ_INT(g_toasts, 1);
    CHECK_STR(g_toast, "Keep awake failed: refused");
    run_to(S(200 + 119));
    CHECK_EQ_INT(power_core_state(), POWER_ON);               /* the awake was activity until it was refused */
    run_to(S(200 + 120));
    CHECK_EQ_INT(power_core_state(), POWER_DIM);
    teardown();

    setup(true);
    power_core_keyboard_override(POWER_OVR_SLEEP, 0);
    CHECK_EQ_INT(power_core_state(), POWER_OFF);
    const int before = g_transitions;
    outcome(SD_OUTCOME_REJECTED, "no reply");
    CHECK_EQ_INT(power_core_ovr(NULL), POWER_OVR_NONE);
    CHECK_EQ_INT(power_core_state(), POWER_OFF);              /* ending a sleep never brightens */
    CHECK_EQ_INT(g_transitions, before);
    CHECK_STR(g_toast, "Sleep now failed: no reply");
    teardown();

    /* no longer the keyboard's (a link OVERRIDE replaced it): not ended, the toast still says what failed */
    setup(true);
    power_core_keyboard_override(POWER_OVR_AWAKE, 3600);
    power_core_override(POWER_OVR_AWAKE, 600);
    outcome(SD_OUTCOME_REJECTED, "refused");
    power_origin_t o;
    CHECK_EQ_INT(power_core_ovr(&o), POWER_OVR_AWAKE);
    CHECK_EQ_INT(o, POWER_ORIGIN_LINK);
    CHECK_STR(g_toast, "Keep awake failed: refused");
    teardown();

    /* the Keep awake switch turned off and refused: "Keep awake failed" */
    setup(true);
    power_core_keyboard_override(POWER_OVR_NONE, 0);
    outcome(SD_OUTCOME_REJECTED, "refused");
    CHECK_STR(g_toast, "Keep awake failed: refused");
    teardown();
}

/* Out-of-range calls are clamped or ignored */
static void test_kb_arguments(void)
{
    setup(true);
    power_core_keyboard_override((power_ovr_t)9, 3600);       /* no such mode */
    CHECK_EQ_INT(g_changed, 0);
    CHECK_EQ_INT(power_core_ovr(NULL), POWER_OVR_NONE);
    power_core_keyboard_override(POWER_OVR_AWAKE, 4000000000u);
    CHECK(encode());
    CHECK_EQ_INT(encoded_for_s(), POWER_KB_MAX_FOR_S);        /* channel.md: 1-2592000 */
    power_core_keyboard_override(POWER_OVR_SLEEP, 50);        /* for_s only with awake */
    CHECK_ENCODES_VECTOR("settings_device_changed_sleep_req");
    power_core_keyboard_override(POWER_OVR_AWAKE, 0);         /* until cancelled: no for_s */
    CHECK(encode());
    CHECK_EQ_INT(encoded_for_s(), 0);
    teardown();
}

TT_SUITE(run_power_kb_tests, 1000)
{
    RUN(test_kb_core_contact_source);
    RUN(test_kb_core_hello_ends_overrides);
    RUN(test_kb_key_registration);
    RUN(test_kb_no_computer);
    RUN(test_kb_awake_report_and_replacement);
    RUN(test_kb_sleep_and_none_reports);
    RUN(test_kb_hello_keeps_the_report);
    RUN(test_kb_outcomes);
    RUN(test_kb_arguments);
}
