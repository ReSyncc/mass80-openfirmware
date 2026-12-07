/*
 * The display power state machine (power_sm.h): every row of the contract's state table, the reasons, the
 * robustness rules of docs/DESIGN-sleep.md, "Overrides and lost contact" (D1-D6 and the parity scenarios P1-P5 in
 * unit form, docs/contracts/power/README.md), and the property tests (random interleavings of host states, touches,
 * link drops, USB, link and keyboard overrides, keepalive-only frames, link silence and HELLOs, and -- with
 * docs/contracts/clock/ "Screen off without a computer" -- the computer's link coming and going and power.unlinked_off_s
 * changing: never OFF with a touch in the last touch_awake_s, never ON longer than the timers in force allow without
 * activity, a link override never outlives 90 s without contact, nothing brightens without activity).
 */
#include "tiny_test.h"
#include "power_sm.h"

#define S(x) ((uint64_t)(x) * 1000)

static power_policy_t policy(void)
{
    power_policy_t p;
    power_policy_default(&p); /* dim 120, off 300, level 15, lock off, touch 30 */
    return p;
}

static power_sm_t g; /* big (history); one at a time */

static void boot(const power_policy_t *p) { power_sm_init(&g, p, S(1)); }

#define CHECK_STATE(st, w) do { CHECK_STR(power_state_name(g.state), power_state_name(st)); \
                                CHECK_STR(power_why_name(g.why), power_why_name(w)); } while (0)

/* The host's 30 s heartbeat from from_s to before to_s: USER_STATE u, last input at input_s. Returns whether any of
 * them changed the display state. */
static bool heartbeats(power_user_t u, uint32_t input_s, uint32_t from_s, uint32_t to_s)
{
    bool changed = false;
    for (uint32_t t = from_s; t < to_s; t += 30) changed |= power_sm_user_state(&g, u, t - input_s, S(t));
    return changed;
}

/* The service's keepalive (a frame that is not USER_STATE, e.g. PING) every 10 s from from_s to before to_s, with a
 * timer tick at each. Returns whether any tick changed the display state. */
static bool pings(uint32_t from_s, uint32_t to_s)
{
    bool changed = false;
    for (uint32_t t = from_s; t < to_s; t += 10) {
        power_sm_contact(&g, S(t));
        changed |= power_sm_tick(&g, S(t));
    }
    return changed;
}

static void test_sm_boot_is_on(void)
{
    power_policy_t p = policy();
    boot(&p);
    CHECK_STATE(POWER_ON, POWER_WHY_BOOT);
    CHECK_EQ_INT(g.hist_n, 1);
    CHECK_EQ_INT(power_sm_history(&g, 0)->state, POWER_ON);
    CHECK_EQ_INT(power_sm_history(&g, 0)->t_ms, S(1));
    CHECK_EQ_INT(g.host, POWER_HOST_NONE);
}

static void test_sm_names(void)
{
    static const char *const why[] = { "boot", "host_active", "host_idle", "host_display_off", "host_locked",
                                       "host_suspending", "touch", "timer", "usb_suspend", "usb_resume",
                                       "host_lost", "override", "static_watchdog" };
    for (int i = 0; i < POWER_WHY_COUNT; i++) CHECK_STR(power_why_name((power_why_t)i), why[i]);
    CHECK_STR(power_state_name(POWER_AMBIENT), "ambient");
    power_user_t u;
    CHECK(power_user_parse("display_off", 11, &u) && u == POWER_USER_DISPLAY_OFF);
    CHECK(power_user_parse("suspending", 10, &u) && u == POWER_USER_SUSPENDING);
    CHECK(!power_user_parse("asleep", 6, &u));
    CHECK(!power_user_parse("activ", 5, &u));
}

/* ON -> DIM after dim_after_s, DIM -> OFF after off_after_s from the last activity (local timers) */
static void test_sm_local_timers(void)
{
    power_policy_t p = policy();
    boot(&p);
    CHECK(!power_sm_tick(&g, S(1 + 119)));
    CHECK(power_sm_tick(&g, S(1 + 120)));
    CHECK_STATE(POWER_DIM, POWER_WHY_TIMER);
    CHECK(!power_sm_tick(&g, S(1 + 299)));
    CHECK(power_sm_tick(&g, S(1 + 300)));
    CHECK_STATE(POWER_OFF, POWER_WHY_TIMER);
    CHECK(!power_sm_tick(&g, S(5000)));
    CHECK_EQ_INT(g.hist_n, 3);
}

/* any + USER_STATE active -> ON; active keeps it ON however long (heartbeats), idle starts the timers from the
 * host's last input (idle_s back-dates it) */
static void test_sm_host_active_and_idle(void)
{
    power_policy_t p = policy();
    boot(&p);
    CHECK(!power_sm_user_state(&g, POWER_USER_ACTIVE, 0, S(10)));
    for (int t = 40; t < 600; t += 30) CHECK(!power_sm_user_state(&g, POWER_USER_ACTIVE, 0, S(t))); /* heartbeats */
    CHECK_STATE(POWER_ON, POWER_WHY_BOOT);
    /* idle for 100 s already: DIM 20 s later, OFF 200 s after that */
    CHECK(!power_sm_user_state(&g, POWER_USER_IDLE, 100, S(600)));
    CHECK(!power_sm_tick(&g, S(619)));
    CHECK(power_sm_tick(&g, S(620)));
    CHECK_STATE(POWER_DIM, POWER_WHY_TIMER);
    CHECK(!heartbeats(POWER_USER_IDLE, 500, 630, 800));
    CHECK(!power_sm_tick(&g, S(799)));
    CHECK(power_sm_tick(&g, S(800)));
    CHECK_STATE(POWER_OFF, POWER_WHY_TIMER);
    CHECK(power_sm_user_state(&g, POWER_USER_ACTIVE, 0, S(900)));
    CHECK_STATE(POWER_ON, POWER_WHY_HOST_ACTIVE);
    /* an idle report already past the threshold dims at once, with the host's reason */
    CHECK(power_sm_user_state(&g, POWER_USER_IDLE, 180, S(1100)));
    CHECK_STATE(POWER_DIM, POWER_WHY_HOST_IDLE);
    CHECK(power_sm_user_state(&g, POWER_USER_IDLE, 400, S(1310)));
    CHECK_STATE(POWER_OFF, POWER_WHY_HOST_IDLE);
}

/* any + display_off / suspending -> OFF now; locked per on_lock */
static void test_sm_host_off_states(void)
{
    power_policy_t p = policy();
    boot(&p);
    CHECK(power_sm_user_state(&g, POWER_USER_DISPLAY_OFF, 600, S(10)));
    CHECK_STATE(POWER_OFF, POWER_WHY_HOST_DISPLAY_OFF);
    CHECK(power_sm_user_state(&g, POWER_USER_ACTIVE, 0, S(20)));
    CHECK(power_sm_user_state(&g, POWER_USER_SUSPENDING, 0, S(30)));
    CHECK_STATE(POWER_OFF, POWER_WHY_HOST_SUSPENDING);
    CHECK(power_sm_user_state(&g, POWER_USER_ACTIVE, 0, S(40)));
    CHECK(power_sm_user_state(&g, POWER_USER_LOCKED, 5, S(50)));
    CHECK_STATE(POWER_OFF, POWER_WHY_HOST_LOCKED);                 /* default on_lock "off" */

    p.on_lock = POWER_LOCK_DIM;
    boot(&p);
    CHECK(power_sm_user_state(&g, POWER_USER_LOCKED, 5, S(10)));
    CHECK_STATE(POWER_DIM, POWER_WHY_HOST_LOCKED);
    CHECK(!heartbeats(POWER_USER_LOCKED, 5, 40, 300));
    CHECK(!power_sm_tick(&g, S(5 + 299)));
    CHECK(power_sm_tick(&g, S(5 + 300)));                          /* the timers still run from the last input */
    CHECK_STATE(POWER_OFF, POWER_WHY_TIMER);

    p.on_lock = POWER_LOCK_STAY;
    boot(&p);
    CHECK(!power_sm_user_state(&g, POWER_USER_LOCKED, 5, S(10)));
    CHECK_STATE(POWER_ON, POWER_WHY_BOOT);
    CHECK(!heartbeats(POWER_USER_LOCKED, 5, 40, 120));
    CHECK(power_sm_tick(&g, S(5 + 120)));
    CHECK_STATE(POWER_DIM, POWER_WHY_TIMER);
}

/* touch wakes for touch_awake_s even if the host says display_off; then the host's word holds again */
static void test_sm_touch_wakes_for_touch_awake(void)
{
    power_policy_t p = policy();
    boot(&p);
    power_sm_user_state(&g, POWER_USER_DISPLAY_OFF, 0, S(10));
    CHECK(power_sm_touch_wakes(&g));
    CHECK(power_sm_touch(&g, S(20)));
    CHECK_STATE(POWER_ON, POWER_WHY_TOUCH);
    CHECK(!power_sm_touch_wakes(&g));
    CHECK(!power_sm_tick(&g, S(49)));
    CHECK(power_sm_tick(&g, S(50)));
    CHECK_STATE(POWER_OFF, POWER_WHY_HOST_DISPLAY_OFF);
    /* host idle: a touch is activity, so the ordinary timers run from it */
    power_sm_user_state(&g, POWER_USER_ACTIVE, 0, S(60));
    power_sm_user_state(&g, POWER_USER_IDLE, 0, S(61));
    CHECK(!heartbeats(POWER_USER_IDLE, 61, 91, 181));
    CHECK(power_sm_tick(&g, S(61 + 120)));
    CHECK_STATE(POWER_DIM, POWER_WHY_TIMER);
    CHECK(power_sm_touch(&g, S(200)));                              /* DIM: the touch wakes */
    CHECK_STATE(POWER_ON, POWER_WHY_TOUCH);
    CHECK(!heartbeats(POWER_USER_IDLE, 61, 211, 319));
    CHECK(!power_sm_tick(&g, S(200 + 119)));
    CHECK(power_sm_tick(&g, S(200 + 120)));
    CHECK_STATE(POWER_DIM, POWER_WHY_TIMER);
}

static void test_sm_wake_on_touch_off(void)
{
    power_policy_t p = policy();
    p.wake_on_touch = false;
    boot(&p);
    CHECK(!power_sm_touch_wakes(&g));                              /* ON: delivered */
    power_sm_tick(&g, S(1 + 120));
    CHECK_STATE(POWER_DIM, POWER_WHY_TIMER);
    CHECK(!power_sm_touch_wakes(&g));                              /* DIM: delivered, and it is activity */
    CHECK(power_sm_touch(&g, S(130)));
    CHECK_STATE(POWER_ON, POWER_WHY_TOUCH);
    power_sm_tick(&g, S(130 + 300));
    CHECK_STATE(POWER_OFF, POWER_WHY_TIMER);
    CHECK(power_sm_touch_wakes(&g));                               /* OFF: swallowed ... */
    CHECK(!power_sm_touch(&g, S(500)));                            /* ... and ignored */
    CHECK_STATE(POWER_OFF, POWER_WHY_TIMER);
}

/* no USER_STATE for 90 s -> local timers only, from the host's last input; later transitions say host_lost */
static void test_sm_heartbeat_loss(void)
{
    power_policy_t p = policy();
    p.dim_after_s = 60;
    p.off_after_s = 200;
    boot(&p);
    power_sm_user_state(&g, POWER_USER_ACTIVE, 0, S(10));
    CHECK(!power_sm_tick(&g, S(10 + 89)));                         /* host active: no dimming meanwhile */
    CHECK_EQ_INT(g.host, POWER_HOST_LIVE);
    CHECK(power_sm_tick(&g, S(10 + 90)));
    CHECK_EQ_INT(g.host, POWER_HOST_LOST);
    CHECK_STATE(POWER_DIM, POWER_WHY_HOST_LOST);                   /* 90 s since the last input > dim_after_s */
    CHECK(power_sm_tick(&g, S(10 + 200)));
    CHECK_STATE(POWER_OFF, POWER_WHY_HOST_LOST);

    /* host_display_off, then silence: the device stays OFF (never wakes on its own) */
    boot(&p);
    power_sm_user_state(&g, POWER_USER_DISPLAY_OFF, 0, S(10));
    for (int t = 20; t < 400; t += 10) CHECK(!power_sm_tick(&g, S(t)));
    CHECK_STATE(POWER_OFF, POWER_WHY_HOST_DISPLAY_OFF);
    CHECK_EQ_INT(g.host, POWER_HOST_LOST);
    CHECK(power_sm_touch(&g, S(400)));                             /* touch still wakes */
    CHECK_STATE(POWER_ON, POWER_WHY_TOUCH);
}

/* USB suspend -> OFF; resume -> wait for USER_STATE (live host) or wake (no host to wait for) */
static void test_sm_usb(void)
{
    power_policy_t p = policy();
    boot(&p);
    power_sm_user_state(&g, POWER_USER_ACTIVE, 0, S(10));
    CHECK(power_sm_usb(&g, true, S(20)));
    CHECK_STATE(POWER_OFF, POWER_WHY_USB_SUSPEND);
    CHECK(!power_sm_usb(&g, true, S(21)));
    CHECK(!power_sm_usb(&g, false, S(30)));                        /* the host's stale "active" does not wake */
    CHECK_STATE(POWER_OFF, POWER_WHY_USB_SUSPEND);
    CHECK(!power_sm_tick(&g, S(31)));
    CHECK(power_sm_user_state(&g, POWER_USER_ACTIVE, 0, S(32)));
    CHECK_STATE(POWER_ON, POWER_WHY_HOST_ACTIVE);

    boot(&p);                                                      /* no host software at all */
    CHECK(power_sm_usb(&g, true, S(20)));
    CHECK(power_sm_usb(&g, false, S(40)));
    CHECK_STATE(POWER_ON, POWER_WHY_USB_RESUME);
    /* a touch during suspend wakes for touch_awake_s, then the bus state holds again */
    CHECK(power_sm_usb(&g, true, S(50)));
    CHECK(power_sm_touch(&g, S(60)));
    CHECK_STATE(POWER_ON, POWER_WHY_TOUCH);
    CHECK(power_sm_tick(&g, S(90)));
    CHECK_STATE(POWER_OFF, POWER_WHY_USB_SUSPEND);
}

static void test_sm_override(void)
{
    power_policy_t p = policy();
    boot(&p);
    power_sm_user_state(&g, POWER_USER_IDLE, 0, S(10));
    CHECK(!power_sm_override(&g, POWER_OVR_AWAKE, S(3600), S(20)));
    /* (wave 1 sent no frame during the hour; an OVERRIDE from the link now ends after 90 s without contact, D2 --
     * test_sm_d2_* -- so the service keeps the link alive here, as m80d's keepalive does) */
    CHECK(!pings(30, 3000));
    CHECK(!power_sm_tick(&g, S(3000)));                            /* kept awake past every timer */
    CHECK_STATE(POWER_ON, POWER_WHY_BOOT);
    CHECK(!pings(3000, 3620));
    CHECK(!power_sm_tick(&g, S(3620)));                            /* expired: the timers start at the expiry */
    CHECK(!power_sm_tick(&g, S(3620 + 119)));
    CHECK(power_sm_tick(&g, S(3620 + 120)));
    CHECK_STATE(POWER_DIM, POWER_WHY_HOST_LOST);                   /* (the host went quiet long ago) */
    CHECK(power_sm_override(&g, POWER_OVR_AWAKE, 0, S(3800)));     /* awake wakes */
    CHECK_STATE(POWER_ON, POWER_WHY_OVERRIDE);
    CHECK(power_sm_override(&g, POWER_OVR_SLEEP, 0, S(3810)));
    CHECK_STATE(POWER_OFF, POWER_WHY_OVERRIDE);
    CHECK(!power_sm_user_state(&g, POWER_USER_ACTIVE, 0, S(3820))); /* "sleep now" beats a busy host */
    CHECK(power_sm_override(&g, POWER_OVR_NONE, 0, S(3830)));
    CHECK_STATE(POWER_ON, POWER_WHY_OVERRIDE);                     /* back to what the active host says */
    CHECK(power_sm_override(&g, POWER_OVR_SLEEP, S(60), S(3840)));
    CHECK(power_sm_tick(&g, S(3900)));
    CHECK_STATE(POWER_ON, POWER_WHY_OVERRIDE);                     /* timed sleep expired, host still active */
    CHECK(power_sm_override(&g, POWER_OVR_SLEEP, 0, S(3910)));
    CHECK(power_sm_touch(&g, S(3920)));                            /* touching ends "sleep now" */
    CHECK_STATE(POWER_ON, POWER_WHY_TOUCH);
    CHECK_EQ_INT(g.ovr, POWER_OVR_NONE);
}

static void test_sm_always_on_clock(void)
{
    power_policy_t p = policy();
    p.always_on_clock = true;
    boot(&p);
    power_sm_tick(&g, S(1 + 300));
    CHECK_STATE(POWER_AMBIENT, POWER_WHY_TIMER);
    CHECK(!power_sm_user_state(&g, POWER_USER_DISPLAY_OFF, 0, S(400)));
    CHECK_STATE(POWER_AMBIENT, POWER_WHY_TIMER);                   /* display_off is not a hard off */
    CHECK(power_sm_user_state(&g, POWER_USER_SUSPENDING, 0, S(410)));
    CHECK_STATE(POWER_OFF, POWER_WHY_HOST_SUSPENDING);             /* hard off: the computer is going to sleep */
}

/* static watchdog: ON -> AMBIENT; heartbeats of the same active spell do not undo it; touch does */
static void test_sm_static_watchdog(void)
{
    power_policy_t p = policy();
    boot(&p);
    power_sm_user_state(&g, POWER_USER_ACTIVE, 0, S(10));
    CHECK(power_sm_static(&g, S(70)));
    CHECK_STATE(POWER_AMBIENT, POWER_WHY_STATIC_WATCHDOG);
    CHECK(!power_sm_user_state(&g, POWER_USER_ACTIVE, 0, S(80)));
    CHECK(!heartbeats(POWER_USER_ACTIVE, 0, 110, 5000));
    CHECK(!power_sm_tick(&g, S(5000)));
    CHECK_STATE(POWER_AMBIENT, POWER_WHY_STATIC_WATCHDOG);
    CHECK(power_sm_touch(&g, S(5001)));
    CHECK_STATE(POWER_ON, POWER_WHY_TOUCH);
    CHECK(!power_sm_static(&g, S(5002)) || g.state == POWER_ON);   /* within the touch window: stays ON ... */
    CHECK_STATE(POWER_ON, POWER_WHY_TOUCH);
    CHECK(power_sm_tick(&g, S(5001 + 30)));                        /* ... then the latch applies */
    CHECK_STATE(POWER_AMBIENT, POWER_WHY_STATIC_WATCHDOG);
    /* a fresh spell of host activity clears it */
    power_sm_user_state(&g, POWER_USER_IDLE, 0, S(5100));
    CHECK(power_sm_user_state(&g, POWER_USER_ACTIVE, 0, S(5110)));
    CHECK_STATE(POWER_ON, POWER_WHY_HOST_ACTIVE);
    CHECK(!power_sm_static(&g, S(5120)) || g.state == POWER_AMBIENT);
    power_sm_tick(&g, S(5200));
    power_sm_user_state(&g, POWER_USER_DISPLAY_OFF, 0, S(5300));
    CHECK(!power_sm_static(&g, S(5400)));                          /* only acts while ON */
}

/* no wake without activity: after HELLO the old host's "display_off" no longer counts, the screen stays dark */
static void test_sm_hello_never_wakes(void)
{
    power_policy_t p = policy();
    boot(&p);
    power_sm_touch(&g, S(10));
    power_sm_user_state(&g, POWER_USER_DISPLAY_OFF, 0, S(11));
    power_sm_tick(&g, S(41));
    CHECK_STATE(POWER_OFF, POWER_WHY_HOST_DISPLAY_OFF);
    CHECK(!power_sm_hello(&g, S(42)));                             /* the timers alone would say ON */
    CHECK_EQ_INT(g.host, POWER_HOST_NONE);
    CHECK(!power_sm_tick(&g, S(43)));
    CHECK_STATE(POWER_OFF, POWER_WHY_HOST_DISPLAY_OFF);
    /* policy changes do not wake either */
    p.always_on_clock = true;
    CHECK(!power_sm_set_policy(&g, &p, S(44)));
    CHECK_STATE(POWER_OFF, POWER_WHY_HOST_DISPLAY_OFF);
}

static void test_sm_policy_change_applies(void)
{
    power_policy_t p = policy();
    boot(&p);
    power_sm_tick(&g, S(50));
    p.dim_after_s = 30;
    CHECK(power_sm_set_policy(&g, &p, S(51)));
    CHECK_STATE(POWER_DIM, POWER_WHY_TIMER);
}

static void test_sm_history_ring(void)
{
    power_policy_t p = policy();
    boot(&p);
    uint64_t t = S(10);
    for (int i = 0; i < 40; i++) {
        power_sm_override(&g, POWER_OVR_SLEEP, 0, t += 1000);
        power_sm_override(&g, POWER_OVR_AWAKE, 0, t += 1000);
    }
    CHECK_EQ_INT(g.hist_n, POWER_HISTORY_LEN);
    CHECK_EQ_INT(power_sm_history(&g, 0)->state, POWER_ON);        /* newest first */
    CHECK_EQ_INT(power_sm_history(&g, 0)->t_ms, t);
    CHECK_EQ_INT(power_sm_history(&g, 1)->state, POWER_OFF);
    CHECK_EQ_INT(power_sm_history(&g, 1)->t_ms, t - 1000);
    CHECK_EQ_INT(power_sm_history(&g, 31)->t_ms, t - 31000);
    CHECK(power_sm_history(&g, 32) == NULL);
    for (unsigned i = 1; i < g.hist_n; i++) CHECK(power_sm_history(&g, i)->t_ms <= power_sm_history(&g, i - 1)->t_ms);
}

/* ------------------------------------------------------------------------------- overrides and lost contact */
/* D1: every override has an origin; every request (any origin, "none" too) is a new one */
static void test_sm_d1_override_origin(void)
{
    power_policy_t p = policy();
    boot(&p);
    CHECK_EQ_INT(g.ovr_seq, 0);
    CHECK(!power_sm_override(&g, POWER_OVR_AWAKE, 0, S(10)));
    CHECK_EQ_INT(g.ovr, POWER_OVR_AWAKE);
    CHECK_EQ_INT(g.ovr_origin, POWER_ORIGIN_LINK);
    CHECK_EQ_INT(g.ovr_seq, 1);
    CHECK(g.has_contact && g.contact_ms == S(10));                 /* an OVERRIDE is a frame from the host */
    CHECK(power_sm_override_from(&g, POWER_OVR_SLEEP, 0, POWER_ORIGIN_KEYBOARD, S(20)));
    CHECK_STATE(POWER_OFF, POWER_WHY_OVERRIDE);
    CHECK_EQ_INT(g.ovr_origin, POWER_ORIGIN_KEYBOARD);
    CHECK_EQ_INT(g.ovr_seq, 2);
    CHECK(g.contact_ms == S(10));                                  /* the keyboard is not the host */
    CHECK(!power_sm_override_from(&g, POWER_OVR_NONE, 0, POWER_ORIGIN_KEYBOARD, S(30)));
    CHECK_EQ_INT(g.ovr, POWER_OVR_NONE);
    CHECK_EQ_INT(g.ovr_seq, 3);
    CHECK_EQ_INT(g.ovr_req, POWER_OVR_NONE);
    CHECK(!power_sm_override_from(&g, POWER_OVR_AWAKE, 0, (power_origin_t)7, S(40)));   /* no such origin */
    CHECK_EQ_INT(g.ovr_seq, 3);
}

/* Base time of the scenarios that start dark: the host reports idle for longer than every timer at T(0). */
#define T(x) S(1000 + (x))

static void start_dark(const power_policy_t *p)
{
    boot(p);
    power_sm_hello(&g, T(0));                                      /* (the local timers went OFF long ago) */
    power_sm_user_state(&g, POWER_USER_IDLE, 1000, T(0));
    CHECK_EQ_INT(g.state, POWER_OFF);
    CHECK_EQ_INT(g.host, POWER_HOST_LIVE);
}

/* D2 / D6, P1 in unit form: awake until cancelled, then only keepalives (no USER_STATE) for 5 min: the override
 * holds and the display stays ON, although the host's user state lapsed after 90 s */
static void test_sm_d2_contact_keeps_a_link_override(void)
{
    power_policy_t p = policy();
    start_dark(&p);
    CHECK(power_sm_override(&g, POWER_OVR_AWAKE, 0, T(0)));
    CHECK_STATE(POWER_ON, POWER_WHY_OVERRIDE);
    for (uint32_t t = 10; t <= 300; t += 10) {
        power_sm_contact(&g, T(t));
        CHECK(!power_sm_tick(&g, T(t)));
        CHECK_EQ_INT(g.ovr, POWER_OVR_AWAKE);
        CHECK_EQ_INT(g.ovr_origin, POWER_ORIGIN_LINK);
        CHECK_EQ_INT(g.host, t < 90 ? POWER_HOST_LIVE : POWER_HOST_LOST);   /* D6: USER_STATE only */
        CHECK_STATE(POWER_ON, POWER_WHY_OVERRIDE);
    }
    /* a frame that is not USER_STATE never brings the user state back; a USER_STATE does */
    CHECK(!power_sm_user_state(&g, POWER_USER_LOCKED, 0, T(301)));
    CHECK_EQ_INT(g.host, POWER_HOST_LIVE);
    CHECK_STATE(POWER_ON, POWER_WHY_OVERRIDE);                     /* awake beats locked */
}

/* D2 / D4, P2 and P3 in unit form: a link override ends 90 s after the last frame, never brightening; every timer
 * transition after it says host_lost until a USER_STATE or HELLO */
static void test_sm_d2_link_override_ends_without_contact(void)
{
    power_policy_t p = policy();
    /* P2: dark first, awake until cancelled, then no frame at all */
    start_dark(&p);
    CHECK(power_sm_override(&g, POWER_OVR_AWAKE, 0, T(10)));
    CHECK_STATE(POWER_ON, POWER_WHY_OVERRIDE);
    CHECK(!power_sm_tick(&g, T(10 + 89)));
    CHECK_EQ_INT(g.ovr, POWER_OVR_AWAKE);
    CHECK_STATE(POWER_ON, POWER_WHY_OVERRIDE);                     /* ON "override" at 89 s */
    CHECK(!power_sm_tick(&g, T(10 + 90)));
    CHECK_EQ_INT(g.ovr, POWER_OVR_NONE);                           /* ended at 90 s ... */
    CHECK_EQ_INT(g.ovr_end, POWER_END_OTHER);
    CHECK_STATE(POWER_ON, POWER_WHY_OVERRIDE);                     /* ... neither brighter nor darker at once */
    CHECK(!power_sm_tick(&g, T(10 + 90 + 119)));
    CHECK(power_sm_tick(&g, T(10 + 90 + 120)));
    CHECK_STATE(POWER_DIM, POWER_WHY_HOST_LOST);                   /* the awake was activity until its end */
    CHECK(!power_sm_tick(&g, T(10 + 90 + 299)));
    CHECK(power_sm_tick(&g, T(10 + 90 + 300)));
    CHECK_STATE(POWER_OFF, POWER_WHY_HOST_LOST);

    /* host_lost comes from the lost contact alone (no user state ever reported in this session) */
    boot(&p);
    power_sm_tick(&g, S(1 + 300));
    CHECK_STATE(POWER_OFF, POWER_WHY_TIMER);
    power_sm_hello(&g, S(400));
    CHECK(power_sm_override(&g, POWER_OVR_AWAKE, 0, S(410)));
    CHECK(!power_sm_tick(&g, S(500)));
    CHECK_EQ_INT(g.ovr, POWER_OVR_NONE);
    CHECK_EQ_INT(g.host, POWER_HOST_NONE);
    CHECK(power_sm_tick(&g, S(500 + 120)));
    CHECK_STATE(POWER_DIM, POWER_WHY_HOST_LOST);
    /* every timer transition, not only the first, until a USER_STATE: then the usual reasons */
    CHECK(power_sm_user_state(&g, POWER_USER_IDLE, 400, S(800)));
    CHECK_STATE(POWER_OFF, POWER_WHY_HOST_IDLE);

    /* P3: sleep, then no frame at all: ends at 90 s and the display stays OFF (the timers alone would say ON: the
     * host's last input was only 90 s ago); a touch wakes it as usual */
    boot(&p);
    power_sm_hello(&g, T(0));
    power_sm_user_state(&g, POWER_USER_ACTIVE, 0, T(0));
    CHECK(power_sm_override(&g, POWER_OVR_SLEEP, 0, T(0)));
    CHECK_STATE(POWER_OFF, POWER_WHY_OVERRIDE);
    CHECK(!power_sm_tick(&g, T(89)));
    CHECK_EQ_INT(g.ovr, POWER_OVR_SLEEP);
    CHECK(!power_sm_tick(&g, T(90)));
    CHECK_EQ_INT(g.ovr, POWER_OVR_NONE);
    CHECK_STATE(POWER_OFF, POWER_WHY_OVERRIDE);
    CHECK(!power_sm_tick(&g, T(100)));
    CHECK(!power_sm_tick(&g, T(400)));
    CHECK_STATE(POWER_OFF, POWER_WHY_OVERRIDE);
    CHECK(power_sm_touch(&g, T(401)));
    CHECK_STATE(POWER_ON, POWER_WHY_TOUCH);

    /* the next frame arrives later than 90 s with no tick in between: the override ended before it, at the last
     * contact + 90 s, and the late frame does not revive it */
    start_dark(&p);
    power_sm_override(&g, POWER_OVR_AWAKE, 0, T(10));
    power_sm_contact(&g, T(10 + 95));
    CHECK_EQ_INT(g.ovr, POWER_OVR_NONE);
    CHECK(g.activity_ms == T(10 + 90));
    CHECK(g.lost_why);
    CHECK(g.contact_ms == T(10 + 95));
    power_sm_contact(&g, T(50));                                   /* an older time is ignored */
    CHECK(g.contact_ms == T(10 + 95));
    /* a timed end before the contact deadline is an ordinary expiry (not host_lost) */
    start_dark(&p);
    power_sm_override(&g, POWER_OVR_AWAKE, S(30), T(10));
    power_sm_contact(&g, T(10 + 95));
    CHECK_EQ_INT(g.ovr, POWER_OVR_NONE);
    CHECK(g.activity_ms == T(10 + 30));
    CHECK(!g.lost_why);
}

/* D3 / D6, P4 in unit form: a HELLO ends every override (an awake counts as activity until then) and drops the
 * previous host's user state; nothing brightens by itself; then the usual reasons */
static void test_sm_d3_hello_ends_every_override(void)
{
    power_policy_t p = policy();
    start_dark(&p);
    CHECK(power_sm_override(&g, POWER_OVR_AWAKE, S(3600), T(0)));
    CHECK_STATE(POWER_ON, POWER_WHY_OVERRIDE);
    CHECK(!pings(1010, 1100));
    CHECK(!power_sm_hello(&g, T(100)));                            /* nothing re-sent */
    CHECK_EQ_INT(g.ovr, POWER_OVR_NONE);
    CHECK_EQ_INT(g.ovr_end, POWER_END_HELLO);
    CHECK_EQ_INT(g.host, POWER_HOST_NONE);
    CHECK(!g.lost_why);
    CHECK_STATE(POWER_ON, POWER_WHY_OVERRIDE);
    CHECK(!power_sm_tick(&g, T(100 + 119)));
    CHECK(power_sm_tick(&g, T(100 + 120)));
    CHECK_STATE(POWER_DIM, POWER_WHY_TIMER);                       /* DIM 120 s after the HELLO, the usual reason */

    /* a sleep and a keyboard awake end too; dropping display_off does not brighten */
    boot(&p);
    power_sm_hello(&g, S(10));
    power_sm_user_state(&g, POWER_USER_DISPLAY_OFF, 0, S(10));
    CHECK_STATE(POWER_OFF, POWER_WHY_HOST_DISPLAY_OFF);
    CHECK(!power_sm_hello(&g, S(15)));
    CHECK_EQ_INT(g.host, POWER_HOST_NONE);
    CHECK_STATE(POWER_OFF, POWER_WHY_HOST_DISPLAY_OFF);            /* monotonic */
    CHECK(!power_sm_override(&g, POWER_OVR_SLEEP, 0, S(16)));     /* (already OFF) */
    CHECK(!power_sm_hello(&g, S(17)));
    CHECK_EQ_INT(g.ovr, POWER_OVR_NONE);
    CHECK_STATE(POWER_OFF, POWER_WHY_HOST_DISPLAY_OFF);
    CHECK(power_sm_override_from(&g, POWER_OVR_AWAKE, S(3600), POWER_ORIGIN_KEYBOARD, S(18)));
    CHECK_STATE(POWER_ON, POWER_WHY_OVERRIDE);
    CHECK(!power_sm_hello(&g, S(19)));
    CHECK_EQ_INT(g.ovr, POWER_OVR_NONE);
    CHECK_EQ_INT(g.ovr_end, POWER_END_HELLO);
    CHECK_STATE(POWER_ON, POWER_WHY_OVERRIDE);

    /* a HELLO after a lost contact: the link override already ended by D2 (not by the HELLO) */
    boot(&p);
    power_sm_hello(&g, S(10));
    power_sm_override(&g, POWER_OVR_AWAKE, 0, S(10));
    CHECK(!power_sm_hello(&g, S(200)));
    CHECK_EQ_INT(g.ovr_end, POWER_END_OTHER);
    CHECK(g.activity_ms == S(100));
    CHECK(!g.lost_why);                                            /* the new session's reasons are the usual ones */
}

/* D1 / D5, P5 in unit form: a keyboard override does not end by lost contact; it ends at its time, at a HELLO, by a
 * touch (sleep), by the row ("none") or when an OVERRIDE from the link replaces it (D2 then applies) */
static void test_sm_d5_keyboard_override_survives_lost_contact_only(void)
{
    power_policy_t p = policy();
    boot(&p);
    power_sm_tick(&g, S(1 + 300));
    CHECK_STATE(POWER_OFF, POWER_WHY_TIMER);                       /* no host at all */
    CHECK(power_sm_override_from(&g, POWER_OVR_AWAKE, S(3600), POWER_ORIGIN_KEYBOARD, S(301)));
    CHECK_STATE(POWER_ON, POWER_WHY_OVERRIDE);
    CHECK(!g.has_contact);
    CHECK(!power_sm_tick(&g, S(301 + 300)));                       /* 5 min without any frame */
    CHECK_EQ_INT(g.ovr, POWER_OVR_AWAKE);
    CHECK_EQ_INT(g.ovr_origin, POWER_ORIGIN_KEYBOARD);
    CHECK(!power_sm_hello(&g, S(602)));                            /* ends at the next HELLO */
    CHECK_EQ_INT(g.ovr, POWER_OVR_NONE);
    /* linked, then contact lost: still the keyboard's; ends at its 3600 s, activity until then */
    CHECK(!power_sm_override_from(&g, POWER_OVR_AWAKE, S(3600), POWER_ORIGIN_KEYBOARD, S(603)));
    CHECK(!power_sm_tick(&g, S(603 + 200)));
    CHECK_EQ_INT(g.ovr_origin, POWER_ORIGIN_KEYBOARD);
    CHECK(!power_sm_tick(&g, S(603 + 3599)));
    CHECK_EQ_INT(g.ovr, POWER_OVR_AWAKE);
    CHECK(!power_sm_tick(&g, S(603 + 3600)));
    CHECK_EQ_INT(g.ovr, POWER_OVR_NONE);
    CHECK_STATE(POWER_ON, POWER_WHY_OVERRIDE);
    CHECK(!power_sm_tick(&g, S(603 + 3600 + 119)));
    CHECK(power_sm_tick(&g, S(603 + 3600 + 120)));
    CHECK_STATE(POWER_DIM, POWER_WHY_TIMER);                       /* (no lost contact ended it) */

    /* the service applies the keyboard's report: its OVERRIDE replaces the keyboard override by a link one with the
     * same end, and D2 applies from then on */
    boot(&p);
    power_sm_hello(&g, S(10));
    power_sm_override_from(&g, POWER_OVR_AWAKE, S(3600), POWER_ORIGIN_KEYBOARD, S(10));
    power_sm_override(&g, POWER_OVR_AWAKE, S(3600), S(10));
    CHECK_EQ_INT(g.ovr_origin, POWER_ORIGIN_LINK);
    power_sm_tick(&g, S(10 + 90));
    CHECK_EQ_INT(g.ovr, POWER_OVR_NONE);
    /* a keyboard sleep ends at a touch; the keyboard's "none" ends a link awake */
    CHECK(power_sm_override_from(&g, POWER_OVR_SLEEP, 0, POWER_ORIGIN_KEYBOARD, S(101)));
    CHECK_STATE(POWER_OFF, POWER_WHY_OVERRIDE);
    CHECK(power_sm_touch(&g, S(102)));
    CHECK_EQ_INT(g.ovr, POWER_OVR_NONE);
    CHECK_EQ_INT(g.ovr_end, POWER_END_OTHER);
    power_sm_override(&g, POWER_OVR_AWAKE, 0, S(103));
    power_sm_override_from(&g, POWER_OVR_NONE, 0, POWER_ORIGIN_KEYBOARD, S(104));
    CHECK_EQ_INT(g.ovr, POWER_OVR_NONE);
    /* a keyboard sleep a HELLO ended counts as ended by a touch that follows (it is not re-applied then) */
    power_sm_override_from(&g, POWER_OVR_SLEEP, 0, POWER_ORIGIN_KEYBOARD, S(105));
    power_sm_hello(&g, S(106));
    CHECK_EQ_INT(g.ovr_end, POWER_END_HELLO);
    power_sm_touch(&g, S(107));
    CHECK_EQ_INT(g.ovr_end, POWER_END_OTHER);
}

/* A sleep from either origin ends the touch window: pressing the keyboard's own Sleep now (itself a touch) turns
 * the display off at once instead of after touch_awake_s; the touch still counts as activity for the timers. */
static void test_sm_sleep_ends_the_touch_window(void)
{
    power_policy_t p = policy();
    for (int origin = POWER_ORIGIN_LINK; origin <= POWER_ORIGIN_KEYBOARD; origin++) {
        boot(&p);
        CHECK(!power_sm_touch(&g, S(10)));                         /* ON: the press on the row */
        CHECK(power_sm_override_from(&g, POWER_OVR_SLEEP, 0, (power_origin_t)origin, S(10) + 100));
        CHECK_STATE(POWER_OFF, POWER_WHY_OVERRIDE);                /* at once, not 30 s later */
        CHECK(!power_sm_tick(&g, S(25)));
        CHECK(!power_sm_tick(&g, S(45)));
        CHECK_STATE(POWER_OFF, POWER_WHY_OVERRIDE);
        CHECK(power_sm_touch(&g, S(50)));                          /* a touch wakes and ends it */
        CHECK_STATE(POWER_ON, POWER_WHY_TOUCH);
        CHECK_EQ_INT(g.ovr, POWER_OVR_NONE);
        CHECK(!power_sm_tick(&g, S(50 + 119)));                    /* the timers run from the last touch */
        CHECK(power_sm_tick(&g, S(50 + 120)));
        CHECK_STATE(POWER_DIM, POWER_WHY_TIMER);
    }
}

/* USER_STATE suspending and a sleep override both in force: OFF with why host_suspending -- suspending ranks above a
 * sleep override (README "What the firmware decided", priority 3 before 4; the simulator follows the same order).
 * The transition that shows it: a touch wakes the display while the host suspends, then a sleep (which ends the
 * touch window) turns it off again; ending the override leaves it off for the same reason. */
static void test_sm_suspending_ranks_above_a_sleep_override(void)
{
    power_policy_t p = policy();
    for (int origin = POWER_ORIGIN_LINK; origin <= POWER_ORIGIN_KEYBOARD; origin++) {
        boot(&p);
        power_sm_hello(&g, S(2));
        CHECK(power_sm_user_state(&g, POWER_USER_SUSPENDING, 0, S(3)));
        CHECK_STATE(POWER_OFF, POWER_WHY_HOST_SUSPENDING);
        CHECK(power_sm_touch(&g, S(4)));
        CHECK_STATE(POWER_ON, POWER_WHY_TOUCH);
        CHECK(power_sm_override_from(&g, POWER_OVR_SLEEP, 0, (power_origin_t)origin, S(5)));
        CHECK_STATE(POWER_OFF, POWER_WHY_HOST_SUSPENDING);
        CHECK_EQ_INT(g.ovr, POWER_OVR_SLEEP);
    }
}

/* The end of start-up is activity: the timers run from it, not from the boot hook (the start-up screen counted as
 * activity while it showed). A start-up longer than off_after_s still leaves the display ON at the cut, DIM
 * dim_after_s after it; a later end of start-up never darkens anything. */
static void test_sm_timers_run_from_the_end_of_start_up(void)
{
    power_policy_t p = policy();
    boot(&p);                                                      /* power's boot hook at 1 s */
    CHECK(!power_sm_started(&g, S(400)));                          /* a 399 s start-up: nothing ticked meanwhile */
    CHECK_STATE(POWER_ON, POWER_WHY_BOOT);
    CHECK_EQ_INT(power_sm_idle_ms(&g, S(400)), 0);
    CHECK(!power_sm_tick(&g, S(400 + 119)));
    CHECK(power_sm_tick(&g, S(400 + 120)));
    CHECK_STATE(POWER_DIM, POWER_WHY_TIMER);
    CHECK(power_sm_tick(&g, S(400 + 300)));
    CHECK_STATE(POWER_OFF, POWER_WHY_TIMER);
}

/* ------------------------------------------------------------------------------------------------ property */
/* DESIGN-sleep.md: for any interleaving of host states, touches and link drops (plus USB and overrides), the
 * device never stays OFF with a touch in the last touch_awake_s, and never stays ON longer than off_after_s
 * without activity. The oracle below tracks "activity" generously and independently of the implementation.
 * Extended with "Overrides and lost contact" (README D1-D6): link and keyboard overrides, keepalive-only frames,
 * long link silences and HELLOs. The oracle ends an awake as the contract does (its for_s, another override, 90 s
 * after the last frame for a link one, a HELLO), and a sleep ends the touch window. Further invariants:
 *   - a link override is never in force 90 s or more after the last frame (D2); a keyboard one may be (D5);
 *   - right after a HELLO there is no override and no host user state (D3, D6);
 *   - the host's user state only counts with a USER_STATE in the last 90 s since the last HELLO (D6);
 *   - a USER_STATE never ends a sleep (D5);
 *   - the display only gets brighter with activity since the last transition (a touch, a USER_STATE active, an
 *     awake, a USB resume) or continuous activity (the live host's active, an awake in force) -- D4, monotonic. */
typedef struct {
    uint64_t activity;          /* newest discrete activity */
    bool touched;               /* a touch whose window counts (a sleep ends it) */
    uint64_t touch;
    bool user_active;           /* the last USER_STATE was active ... */
    uint64_t user_rx;           /* ... received then ... */
    bool user_valid;            /* ... and still counts (no USB suspend / HELLO since) */
    bool user_seen;             /* a USER_STATE since the last HELLO */
    bool awake;                 /* override awake in force */
    bool awake_link;            /* ... set over the link: ends 90 s after the last frame */
    bool awake_timed;
    uint64_t awake_until;
    bool frame_seen;
    uint64_t last_frame;        /* contact */
    bool linked;                /* a computer linked (K3): the policy's timers, else T's */
    uint32_t unlinked_off_s;    /* T (0: no timer while unlinked) */
} oracle_t;

/* the OFF timer in force, ms (UINT64_MAX: none), from the contract's rule, not the implementation's */
static uint64_t oracle_off_ms(const power_policy_t *p, const oracle_t *o)
{
    if (o->linked) return (uint64_t)p->off_after_s * 1000;
    return o->unlinked_off_s ? (uint64_t)o->unlinked_off_s * 1000 : UINT64_MAX;
}

static uint64_t oracle_activity(oracle_t *o, uint64_t now)
{
    if (o->awake) {
        uint64_t end = o->awake_timed ? o->awake_until : UINT64_MAX;
        if (o->awake_link && o->frame_seen && o->last_frame + POWER_CONTACT_MS < end)
            end = o->last_frame + POWER_CONTACT_MS;
        if (now >= end) {
            o->awake = false;
            if (end > o->activity) o->activity = end;
        }
    }
    if (o->awake) return now;
    if (o->user_valid && o->user_active && now - o->user_rx < POWER_HEARTBEAT_MS) return now;
    return o->activity;
}

/* A frame from the host at t: what was due before it ends first, then it is contact. */
static void oracle_frame(oracle_t *o, uint64_t t)
{
    oracle_activity(o, t);
    o->frame_seen = true;
    o->last_frame = t;
}

/* An override (either origin) at t: an awake in force ends now (activity until now). */
static void oracle_override(oracle_t *o, power_ovr_t m, uint64_t for_ms, bool link, uint64_t t)
{
    oracle_activity(o, t);
    if (o->awake && t > o->activity) o->activity = t;
    o->awake = m == POWER_OVR_AWAKE;
    o->awake_link = link;
    o->awake_timed = for_ms > 0;
    o->awake_until = t + for_ms;
    if (o->awake) o->activity = t;
    if (m == POWER_OVR_SLEEP) o->touched = false;
}

static bool oracle_continuous(oracle_t *o, uint64_t now) { return oracle_activity(o, now) == now; }

static int check_invariants(const power_policy_t *p, oracle_t *o, uint64_t now, unsigned seed, int step)
{
    const uint64_t act = oracle_activity(o, now);
    if (p->wake_on_touch && o->touched && now - o->touch < (uint64_t)p->touch_awake_s * 1000 && g.state != POWER_ON) {
        fprintf(stderr, "  seed %u step %d t=%llu: %s although touched at %llu\n", seed, step,
                (unsigned long long)now, power_state_name(g.state), (unsigned long long)o->touch);
        return 0;
    }
    /* (a touch guarantees touch_awake_s, which may exceed off_after_s) */
    const bool touch_window = p->wake_on_touch && o->touched && now - o->touch < (uint64_t)p->touch_awake_s * 1000;
    if ((g.state == POWER_ON || g.state == POWER_DIM) && !touch_window && now - act >= oracle_off_ms(p, o)) {
        fprintf(stderr, "  seed %u step %d t=%llu: %s with no activity since %llu (off %llu ms, linked %d)\n", seed,
                step, (unsigned long long)now, power_state_name(g.state), (unsigned long long)act,
                (unsigned long long)oracle_off_ms(p, o), o->linked);
        return 0;
    }
    if (g.ovr != POWER_OVR_NONE && g.ovr_origin == POWER_ORIGIN_LINK &&
        (!o->frame_seen || now - o->last_frame >= POWER_CONTACT_MS)) {
        fprintf(stderr, "  seed %u step %d t=%llu: link override without contact since %llu\n", seed, step,
                (unsigned long long)now, (unsigned long long)o->last_frame);
        return 0;
    }
    if (g.host == POWER_HOST_LIVE && (!o->user_seen || now - o->user_rx >= POWER_HEARTBEAT_MS)) {
        fprintf(stderr, "  seed %u step %d t=%llu: stale user state\n", seed, step, (unsigned long long)now);
        return 0;
    }
    if ((unsigned)g.state > POWER_AMBIENT || (unsigned)g.why >= POWER_WHY_COUNT) return 0;
    for (unsigned i = 1; i < g.hist_n; i++)
        if (power_sm_history(&g, i)->t_ms > power_sm_history(&g, i - 1)->t_ms) return 0;
    if (g.hist_n && (power_sm_history(&g, 0)->state != g.state || power_sm_history(&g, 0)->t_ms != g.since_ms)) return 0;
    return 1;
}

static void test_sm_property_random_interleavings(void)
{
    unsigned seed = 0x5EED1234u;
    int keyboard_held = 0, link_ended = 0, hello_ended = 0, unlinked_offs = 0;
    static const uint32_t TS[] = { 0, 60, 120, 300, 600, 900, 1800, 3600 };
    for (int run = 0; run < 400; run++) {
        const unsigned run_seed = seed;
        power_policy_t p = policy();
        p.dim_after_s = 5 + tt_rand(&seed) % 300;
        p.off_after_s = p.dim_after_s + tt_rand(&seed) % 600;
        p.touch_awake_s = 5 + tt_rand(&seed) % 120;
        p.wake_on_touch = tt_rand(&seed) % 4 != 0;
        p.on_lock = (uint8_t)(tt_rand(&seed) % 3);
        p.always_on_clock = tt_rand(&seed) % 3 == 0;
        CHECK(power_policy_check(&p) == NULL);
        uint64_t t = S(1);
        power_sm_init(&g, &p, t);
        oracle_t o = { .activity = t, .linked = true, .unlinked_off_s = POWER_UNLINKED_DEFAULT_S };
        bool pending = false; /* activity since the last transition (the boot's was consumed by the boot) */
        for (int step = 0; step < 300; step++) {
            const power_state_t before = g.state;
            const uint8_t head0 = g.hist_head;
            /* time passes: mostly short gaps, sometimes long silences (lost heartbeat, lost contact) */
            const unsigned r = tt_rand(&seed) % 100;
            t += r < 70 ? tt_rand(&seed) % 3000 : r < 95 ? tt_rand(&seed) % 60000 : 60000 + tt_rand(&seed) % 400000;
            const bool continuous_before = oracle_continuous(&o, t);   /* (as the tick at t sees it) */
            const power_ovr_t ovr_before = g.ovr;
            const uint32_t seq_before = g.ovr_seq;
            power_sm_tick(&g, t);
            if (ovr_before != POWER_OVR_NONE && g.ovr == POWER_OVR_NONE && g.ovr_seq == seq_before && g.lost_why)
                link_ended++;
            if (!check_invariants(&p, &o, t, run_seed, step)) { CHECK(0); return; }
            const bool sleeping = g.ovr == POWER_OVR_SLEEP;
            bool act = false, user_state = false, hello = false;
            switch (tt_rand(&seed) % 18) {
            case 0: case 1: case 2: {                                 /* host state */
                const power_user_t u = (power_user_t)(tt_rand(&seed) % 5);
                const uint64_t idle_ms = S(tt_rand(&seed) % 900);
                oracle_frame(&o, t);
                power_sm_user_state(&g, u, (uint32_t)(idle_ms / 1000), t);
                /* the user's last input at the computer, as the host reports it, is activity */
                const uint64_t input = u == POWER_USER_ACTIVE ? t : t > idle_ms ? t - idle_ms : 0;
                if (input > o.activity) o.activity = input;
                o.user_active = u == POWER_USER_ACTIVE;
                o.user_rx = t;
                o.user_valid = true;
                o.user_seen = true;
                act = u == POWER_USER_ACTIVE;
                user_state = true;
                break;
            }
            case 3: case 4:                                           /* touch */
                power_sm_touch(&g, t);
                o.touched = true;
                o.touch = t;
                o.activity = t;
                act = true;
                break;
            case 5:                                                   /* USB bus */
                if (tt_rand(&seed) & 1) {
                    power_sm_usb(&g, true, t);
                    o.user_valid = false;
                } else {
                    power_sm_usb(&g, false, t);
                    o.activity = t;
                    act = true;
                }
                break;
            case 6: {                                                 /* OVERRIDE over the link */
                const power_ovr_t m = (power_ovr_t)(tt_rand(&seed) % 3);
                const uint64_t for_ms = (tt_rand(&seed) & 1) ? S(tt_rand(&seed) % 300) : 0;
                oracle_frame(&o, t);
                oracle_override(&o, m, for_ms, true, t);
                power_sm_override(&g, m, for_ms, t);
                act = m == POWER_OVR_AWAKE;
                break;
            }
            case 7:                                                   /* static watchdog */
                power_sm_static(&g, t);
                break;
            case 8: {                                                 /* new host session (link drop + HELLO) */
                const bool had = g.ovr != POWER_OVR_NONE;
                oracle_frame(&o, t);
                if (had && g.ovr_origin == POWER_ORIGIN_LINK && t - o.last_frame >= POWER_CONTACT_MS) { /* n/a */ }
                oracle_activity(&o, t);
                if (o.awake && t > o.activity) o.activity = t;
                o.awake = false;
                power_sm_hello(&g, t);
                power_sm_tick(&g, t);
                if (had && g.ovr_end == POWER_END_HELLO) hello_ended++;
                o.user_valid = false;
                o.user_seen = false;
                hello = true;
                break;
            }
            case 9: case 10: {                                        /* the keyboard's rows */
                const power_ovr_t m = (power_ovr_t)(tt_rand(&seed) % 3);
                const uint64_t for_ms = m == POWER_OVR_AWAKE && (tt_rand(&seed) & 1) ? S(3600) : 0;
                oracle_override(&o, m, for_ms, false, t);
                power_sm_override_from(&g, m, for_ms, POWER_ORIGIN_KEYBOARD, t);
                act = m == POWER_OVR_AWAKE;
                break;
            }
            case 11:                                                  /* a keepalive (PING): contact only */
                oracle_frame(&o, t);
                power_sm_contact(&g, t);
                power_sm_tick(&g, t);
                break;
            case 12: case 13:                                         /* the computer's link comes or goes (K3) */
                o.linked = tt_rand(&seed) & 1;
                power_sm_link(&g, o.linked, t);
                break;
            case 14:                                                  /* power.unlinked_off_s changes */
                o.unlinked_off_s = TS[tt_rand(&seed) % (sizeof TS / sizeof TS[0])];
                power_sm_set_unlinked_off(&g, o.unlinked_off_s, t);
                break;
            default:                                                  /* nothing: the timers alone */
                break;
            }
            if (!check_invariants(&p, &o, t, run_seed, step)) { CHECK(0); return; }
            if (!o.linked && g.state == POWER_OFF && g.why == POWER_WHY_TIMER) unlinked_offs++;
            if (g.ovr != POWER_OVR_NONE && g.ovr_origin == POWER_ORIGIN_KEYBOARD && o.frame_seen &&
                t - o.last_frame >= POWER_CONTACT_MS)
                keyboard_held++;
            if (hello && (g.ovr != POWER_OVR_NONE || g.host == POWER_HOST_LIVE)) {
                fprintf(stderr, "  seed %u step %d: override or user state after a HELLO\n", run_seed, step);
                CHECK(0);
                return;
            }
            if (sleeping && user_state && g.ovr != POWER_OVR_SLEEP) {
                fprintf(stderr, "  seed %u step %d: a USER_STATE ended a sleep\n", run_seed, step);
                CHECK(0);
                return;
            }
            if (power_state_rank(g.state) > power_state_rank(before) &&
                !(pending || act || continuous_before || oracle_continuous(&o, t))) {
                fprintf(stderr, "  seed %u step %d t=%llu: %s -> %s (%s) without activity\n", run_seed, step,
                        (unsigned long long)t, power_state_name(before), power_state_name(g.state),
                        power_why_name(g.why));
                CHECK(0);
                return;
            }
            pending = g.hist_head != head0 ? act : pending || act;
        }
    }
    /* the runs did exercise the new rules */
    CHECK(keyboard_held > 0);
    CHECK(link_ended > 0);
    CHECK(hello_ended > 0);
    CHECK(unlinked_offs > 0);                                         /* the unlinked timers did act */
}

TT_SUITE(run_power_sm_tests, 1000)
{
    RUN(test_sm_boot_is_on);
    RUN(test_sm_names);
    RUN(test_sm_local_timers);
    RUN(test_sm_host_active_and_idle);
    RUN(test_sm_host_off_states);
    RUN(test_sm_touch_wakes_for_touch_awake);
    RUN(test_sm_wake_on_touch_off);
    RUN(test_sm_heartbeat_loss);
    RUN(test_sm_usb);
    RUN(test_sm_override);
    RUN(test_sm_always_on_clock);
    RUN(test_sm_static_watchdog);
    RUN(test_sm_hello_never_wakes);
    RUN(test_sm_policy_change_applies);
    RUN(test_sm_history_ring);
    RUN(test_sm_d1_override_origin);
    RUN(test_sm_d2_contact_keeps_a_link_override);
    RUN(test_sm_d2_link_override_ends_without_contact);
    RUN(test_sm_d3_hello_ends_every_override);
    RUN(test_sm_d5_keyboard_override_survives_lost_contact_only);
    RUN(test_sm_sleep_ends_the_touch_window);
    RUN(test_sm_suspending_ranks_above_a_sleep_override);
    RUN(test_sm_timers_run_from_the_end_of_start_up);
    RUN(test_sm_property_random_interleavings);
}
