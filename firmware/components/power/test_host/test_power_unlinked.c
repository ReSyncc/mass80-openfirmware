/*
 * power.unlinked_off_s, the screen's timer while no computer is linked (docs/contracts/clock/ "Screen off without a
 * computer", "Keys"), against that contract's fixtures (unlinked_cases.json through power_unlinked_fixtures.h, and the
 * golden frames clock_*_unlinked_off_*): the accepted values (text, the choice row that is on, the two timers), the
 * refused ones through control SET, the timers in force linked or not, the state machine with the unlinked timers, and
 * the core (stored through the platform, the tick's link input, the keyboard's pick and its report).
 */
#include <stdlib.h>
#include "tiny_test.h"
#include "vectors.h"
#include "m80_reg.h"
#include "power_core.h"
#include "../power_kb.h"
#include "power_unlinked.h"
#include "power_unlinked_fixtures.h"

#define S(x) ((uint64_t)(x) * 1000)
#define N(a) (sizeof(a) / sizeof((a)[0]))

/* ------------------------------------------------------------------------------------------------ the rules */
static void test_unlinked_accepted_values(void)
{
    CHECK_EQ_INT(UNL_DEFAULT, POWER_UNLINKED_DEFAULT_S);
    for (size_t i = 0; i < N(UNL_ACCEPTED); i++) {
        const unl_accepted_t *a = &UNL_ACCEPTED[i];
        CHECK(power_unlinked_valid(a->value));
        char t[24];
        CHECK_EQ_INT(power_unlinked_text(t, sizeof t, a->value), strlen(a->text));
        CHECK_STR(t, a->text);
        const power_unlinked_choice_t *c = power_unlinked_choice(a->value);
        if (a->choice_on) CHECK(c && strcmp(c->row, a->choice_on) == 0);
        else CHECK(c == NULL);
        uint32_t dim, off;
        power_sm_unlinked_timers(a->value, &dim, &off);
        CHECK_EQ_INT(dim, a->has_timers ? a->dim_s : 0);
        CHECK_EQ_INT(off, a->has_off ? a->off_s : 0);
        /* the Screen off page's caption: one of the five, or the value a computer set (design "Screen off") */
        char cap[64], want[64];
        power_unlinked_caption(cap, sizeof cap, a->value);
        if (a->choice_on) snprintf(want, sizeof want, "APPLIES WHILE NO COMPUTER IS CONNECTED.");
        else snprintf(want, sizeof want, "NOW %s, SET FROM A COMPUTER.", a->text);
        CHECK_STR(cap, want);
    }
    char cap[64];
    power_unlinked_caption(cap, sizeof cap, 600);
    CHECK_STR(cap, "NOW 10 MIN, SET FROM A COMPUTER.");               /* the design's example (custom reference) */
    power_unlinked_caption(cap, sizeof cap, 86340);
    CHECK_STR(cap, "NOW 23 H 59 MIN, SET FROM A COMPUTER.");         /* the longest the contract allows */
    char small[6];
    CHECK_EQ_INT(power_unlinked_text(small, sizeof small, 5400), 5);  /* cut, NUL-terminated */
    CHECK_STR(small, "1 H 3");
    /* the five choices, in page order, as the fixture lists them */
    CHECK_EQ_INT(N(UNL_CHOICES), POWER_UNLINKED_CHOICES);
    for (size_t i = 0; i < N(UNL_CHOICES); i++) {
        CHECK_EQ_INT(POWER_UNLINKED_CHOICE[i].value, UNL_CHOICES[i].value);
        CHECK_STR(POWER_UNLINKED_CHOICE[i].row, UNL_CHOICES[i].row);
        CHECK_STR(POWER_UNLINKED_CHOICE[i].label, UNL_CHOICES[i].label);
    }
    /* edges the fixture does not list */
    CHECK(!power_unlinked_valid(86460) && !power_unlinked_valid(1) && !power_unlinked_valid(UINT64_MAX));
    CHECK(power_unlinked_valid(60) && power_unlinked_valid(86400));
}

/* ---- control GET / SET through the registry ---- */
static uint64_t g_now;
static uint32_t g_saved;
static int g_saves, g_changed;
static bool g_attached, g_linked;
static const char *g_changed_key;
static uint64_t fake_now(void) { return g_now; }
static void fake_save(uint32_t s) { g_saved = s; g_saves++; }
static bool fake_sd_changed(const char *key)
{
    g_changed++;
    g_changed_key = key;
    return g_attached;
}
static bool fake_linked(void) { return g_linked; }
static const power_platform_t FAKE = { .now_ms = fake_now, .save_unlinked_off = fake_save,
                                       .sd_changed = fake_sd_changed, .linked = fake_linked };

static void setup(void)
{
    power_policy_t p;
    power_policy_default(&p);
    g_now = 1000;
    g_saves = g_changed = 0;
    g_saved = 0;
    g_changed_key = NULL;
    g_attached = false;
    g_linked = false;
    power_core_set_platform(&FAKE);
    power_core_init(&p);
    power_core_started();
}

static void teardown(void) { power_core_set_platform(NULL); }

static uint8_t g_reply[256];

/* control SET / GET as svc_control dispatches them: body {"key", "value"?} */
static int control(bool set, const uint8_t *value, size_t vlen, m80_reply_t *r, size_t *n)
{
    uint8_t body[64];
    m80_cbor_writer_t w;
    m80_cbor_writer_init(&w, body, sizeof body);
    m80_cbor_map_begin(&w);
    m80_cbor_kv_text(&w, "key", POWER_UNLINKED_KEY);
    if (set) {
        m80_cbor_put_text(&w, "value");
        m80_cbor_put_raw(&w, value, vlen);
    }
    m80_cbor_map_end(&w);
    m80_msg_t m = { 0 };
    m.payload = body;
    m.plen = (size_t)m80_cbor_writer_finish(&w);
    m80_cbor_parse(m.payload, m.plen, &m.body);
    m80_cbor_writer_init(&r->w, g_reply, sizeof g_reply);
    r->err_msg = NULL;
    const int rc = set ? m80_reg_set(&m, r) : m80_reg_get(&m, r);
    *n = (size_t)m80_cbor_writer_finish(&r->w);
    return rc;
}

static int control_vec(const char *name, m80_reply_t *r, size_t *n)
{
    const golden_vec_t *v = golden_find(name);
    if (!v) return -100;
    m80_msg_t m = { 0 };
    m.payload = v->payload;
    m.plen = v->payload_len;
    m80_cbor_parse(m.payload, m.plen, &m.body);
    m80_cbor_writer_init(&r->w, g_reply, sizeof g_reply);
    r->err_msg = NULL;
    const int rc = v->method == 6 ? m80_reg_set(&m, r) : m80_reg_get(&m, r);
    *n = (size_t)m80_cbor_writer_finish(&r->w);
    return rc;
}

static void test_unlinked_control_key_vectors(void)
{
    setup();
    m80_reply_t r;
    size_t n;
    CHECK(m80_reg_setting(POWER_UNLINKED_KEY) != NULL);
    const golden_vec_t *get = golden_find("clock_get_unlinked_off_rsp"), *set = golden_find("clock_set_unlinked_off_rsp");
    CHECK(get && set);
    CHECK_EQ_INT(control_vec("clock_get_unlinked_off_req", &r, &n), 0);
    CHECK_MEM(g_reply, n, get->payload, get->payload_len);          /* {"value": 1800}, the default */
    CHECK_EQ_INT(control_vec("clock_set_unlinked_off_req", &r, &n), 0);
    CHECK_MEM(g_reply, n, set->payload, set->payload_len);          /* {} */
    CHECK_EQ_INT(power_core_unlinked_off(), 900);
    CHECK_EQ_INT(g_saves, 1);
    CHECK_EQ_INT(g_saved, 900);
    CHECK_EQ_INT(control_vec("clock_set_unlinked_off_req", &r, &n), 0);
    CHECK_EQ_INT(g_saves, 1);                                       /* written only when it changes */
    CHECK_EQ_INT(g_changed, 0);                                     /* a SET is never reported back */
    teardown();
}

static void test_unlinked_refused_values(void)
{
    setup();
    m80_reply_t r;
    size_t n;
    for (size_t i = 0; i < N(UNL_REFUSED); i++) {
        CHECK_EQ_INT(control(true, UNL_REFUSED[i].item, UNL_REFUSED[i].len, &r, &n), UNL_REFUSED[i].code);
        CHECK(r.err_msg && strcmp(r.err_msg, UNL_REFUSED[i].msg) == 0);
    }
    /* the vector's ERR payload is the error code and the key (clock_set_unlinked_off_err, for 30 and 90) */
    const golden_vec_t *err = golden_find("clock_set_unlinked_off_err");
    CHECK(err && err->kind == M80_KIND_ERR);
    CHECK_EQ_INT(power_core_unlinked_off(), UNL_DEFAULT);
    CHECK_EQ_INT(g_saves, 0);
    /* and every accepted value is taken */
    for (size_t i = 0; i < N(UNL_ACCEPTED); i++) {
        uint8_t item[5] = { 0x1A, (uint8_t)(UNL_ACCEPTED[i].value >> 24), (uint8_t)(UNL_ACCEPTED[i].value >> 16),
                            (uint8_t)(UNL_ACCEPTED[i].value >> 8), (uint8_t)UNL_ACCEPTED[i].value };
        CHECK_EQ_INT(control(true, item, sizeof item, &r, &n), 0);
        CHECK_EQ_INT(power_core_unlinked_off(), UNL_ACCEPTED[i].value);
        CHECK_EQ_INT(control(false, NULL, 0, &r, &n), 0);
        m80_cbor_item_t root, v;
        uint64_t got;
        CHECK(m80_cbor_parse(g_reply, n, &root) && m80_cbor_map_get(root, "value", &v) && m80_cbor_get_uint(v, &got));
        CHECK_EQ_INT(got, UNL_ACCEPTED[i].value);
    }
    CHECK(!power_core_set_unlinked_off(30));
    teardown();
}

/* ------------------------------------------------------------------------------------------------ the timers */
static power_sm_t g;

static void test_unlinked_effective_timers(void)
{
    for (size_t i = 0; i < N(UNL_EFFECTIVE); i++) {
        const unl_effective_t *e = &UNL_EFFECTIVE[i];
        power_policy_t p;
        power_policy_default(&p);
        p.dim_after_s = e->policy_dim_s;
        p.off_after_s = e->policy_off_s;
        power_sm_init(&g, &p, S(1));
        power_sm_set_unlinked_off(&g, e->unlinked_off_s, S(1));
        power_sm_link(&g, e->linked, S(1));
        uint32_t dim, off;
        power_sm_timers(&g, &dim, &off);
        CHECK_EQ_INT(dim, e->has_timers ? e->dim_s : 0);
        CHECK_EQ_INT(off, e->has_off ? e->off_s : 0);
    }
}

static power_policy_t long_policy(void)
{
    power_policy_t p;
    power_policy_default(&p);
    p.dim_after_s = p.off_after_s = 86400;
    p.static_limit_s = 86400;
    return p;
}

/* unlinked, T = 1800: DIM at T - 60, OFF at T, from the last activity; the policy's timers do not apply */
static void test_unlinked_dim_and_off(void)
{
    power_policy_t p = long_policy();
    power_sm_init(&g, &p, S(1));
    power_sm_started(&g, S(10));
    CHECK(!power_sm_link(&g, false, S(10)));
    CHECK(!power_sm_tick(&g, S(10 + 1739)));
    CHECK_EQ_INT(g.state, POWER_ON);
    CHECK(power_sm_tick(&g, S(10 + 1740)));
    CHECK_EQ_INT(g.state, POWER_DIM);
    CHECK_EQ_INT(g.why, POWER_WHY_TIMER);
    CHECK(power_sm_tick(&g, S(10 + 1800)));
    CHECK_EQ_INT(g.state, POWER_OFF);
    CHECK_EQ_INT(g.why, POWER_WHY_TIMER);
    /* a touch wakes; the timers run from it */
    power_sm_touch(&g, S(2000));
    CHECK_EQ_INT(g.state, POWER_ON);
    CHECK(!power_sm_tick(&g, S(2000 + 1739)));
    CHECK(power_sm_tick(&g, S(2000 + 1740)) && g.state == POWER_DIM);
    /* T = 300: DIM at 240 (60 s before); T = 60: DIM at 30 (half of it below 120) */
    power_sm_init(&g, &p, S(1));
    power_sm_link(&g, false, S(1));
    power_sm_set_unlinked_off(&g, 300, S(1));
    CHECK(!power_sm_tick(&g, S(1 + 239)));
    CHECK(power_sm_tick(&g, S(1 + 240)) && g.state == POWER_DIM);
    power_sm_init(&g, &p, S(1));
    power_sm_link(&g, false, S(1));
    power_sm_set_unlinked_off(&g, 60, S(1));
    CHECK(!power_sm_tick(&g, S(1 + 29)));
    CHECK(power_sm_tick(&g, S(1 + 30)) && g.state == POWER_DIM);
    CHECK(power_sm_tick(&g, S(1 + 60)) && g.state == POWER_OFF);
}

/* T = 0: no timer transition; the static watchdog still latches AMBIENT; always_on_clock is unaffected */
static void test_unlinked_never(void)
{
    power_policy_t p = long_policy();
    p.dim_after_s = 5;
    p.off_after_s = 10;                                          /* (the policy's would act at once) */
    power_sm_init(&g, &p, S(1));
    power_sm_link(&g, false, S(1));
    power_sm_set_unlinked_off(&g, 0, S(1));
    for (uint32_t t = 2; t < 45 * 60; t += 60) CHECK(!power_sm_tick(&g, S(t)));
    CHECK_EQ_INT(g.state, POWER_ON);
    CHECK(power_sm_static(&g, S(3000)));
    CHECK_EQ_INT(g.state, POWER_AMBIENT);
    CHECK_EQ_INT(g.why, POWER_WHY_STATIC_WATCHDOG);
    for (uint32_t t = 3001; t < 6000; t += 60) CHECK(!power_sm_tick(&g, S(t)));
    CHECK_EQ_INT(g.state, POWER_AMBIENT);
}

/* linked: the policy; the link lost at 100 s with T = 1800: DIM at 1740 s after the last activity (contract); a link
 * that comes up applies the policy's from the last activity at once */
static void test_unlinked_link_changes(void)
{
    power_policy_t p;
    power_policy_default(&p);                                    /* 120 / 300 */
    p.static_limit_s = 86400;
    power_sm_init(&g, &p, S(0));
    power_sm_started(&g, S(0));
    power_sm_link(&g, true, S(0));
    CHECK(!power_sm_tick(&g, S(99)));
    CHECK(!power_sm_link(&g, false, S(100)));                    /* lost before the policy's DIM at 120 */
    CHECK(!power_sm_tick(&g, S(121)) && !power_sm_tick(&g, S(301)) && !power_sm_tick(&g, S(1739)));
    CHECK_EQ_INT(g.state, POWER_ON);
    CHECK(power_sm_tick(&g, S(1740)));
    CHECK_EQ_INT(g.state, POWER_DIM);
    /* linked again, idle 1750 s > the policy's 300: OFF at once */
    CHECK(power_sm_link(&g, true, S(1750)));
    CHECK_EQ_INT(g.state, POWER_OFF);
    CHECK_EQ_INT(g.why, POWER_WHY_TIMER);
    /* DIM by the policy, then the link lost: the unlinked timers are longer, but nothing brightens without activity */
    power_sm_init(&g, &p, S(0));
    power_sm_started(&g, S(0));
    power_sm_link(&g, true, S(0));
    CHECK(power_sm_tick(&g, S(120)) && g.state == POWER_DIM);
    CHECK(!power_sm_link(&g, false, S(130)));
    CHECK_EQ_INT(g.state, POWER_DIM);
    CHECK(!power_sm_tick(&g, S(1739)));
    CHECK(power_sm_tick(&g, S(1800)) && g.state == POWER_OFF);
    /* a change of T applies at once, from the last activity too */
    power_sm_init(&g, &p, S(0));
    power_sm_started(&g, S(0));
    power_sm_link(&g, false, S(0));
    CHECK(!power_sm_tick(&g, S(600)));
    CHECK(power_sm_set_unlinked_off(&g, 300, S(600)));            /* idle 600 >= 300: OFF */
    CHECK_EQ_INT(g.state, POWER_OFF);
    /* with always_on_clock the unlinked OFF is AMBIENT, as the policy's is */
    p.always_on_clock = true;
    power_sm_init(&g, &p, S(0));
    power_sm_link(&g, false, S(0));
    CHECK(power_sm_tick(&g, S(1800)) && g.state == POWER_AMBIENT && g.why == POWER_WHY_TIMER);
}

/* ------------------------------------------------------------------------------------------------ the core */
static void test_unlinked_core_tick_reads_the_link(void)
{
    setup();
    power_sm_t sm;
    power_core_tick();
    power_core_snapshot(&sm);
    CHECK(sm.unlinked);                                          /* no computer: the unlinked timers */
    g_now += S(1739);
    power_core_tick();
    CHECK_EQ_INT(power_core_state(), POWER_ON);
    g_now += S(1);
    power_core_tick();
    CHECK_EQ_INT(power_core_state(), POWER_DIM);
    /* a computer links: its policy (120 / 300) from the last activity: OFF at once */
    g_linked = true;
    power_core_tick();
    CHECK_EQ_INT(power_core_state(), POWER_OFF);
    power_core_snapshot(&sm);
    CHECK(!sm.unlinked);
    /* boot restores the stored value (an invalid one gives the default), without saving it again */
    power_core_restore_unlinked_off(600);
    CHECK_EQ_INT(power_core_unlinked_off(), 600);
    power_core_restore_unlinked_off(61);
    CHECK_EQ_INT(power_core_unlinked_off(), 1800);
    CHECK_EQ_INT(g_saves, 0);
    teardown();
    /* without a link source (the platform's NULL): the policy's timers, as before */
    power_policy_t p;
    power_policy_default(&p);
    power_core_init(&p);
    power_core_tick();
    power_core_snapshot(&sm);
    CHECK(!sm.unlinked);
}

/* The keyboard's pick: stored, reported when a computer is attached (the CHANGED payload is the vector's for "Never"),
 * stored only without one; whatever the answer, the value stays. */
static void test_unlinked_keyboard_pick_and_report(void)
{
    setup();
    g_attached = true;
    power_core_keyboard_unlinked_off(0);
    CHECK_EQ_INT(power_core_unlinked_off(), 0);
    CHECK_EQ_INT(g_saves, 1);
    CHECK_EQ_INT(g_changed, 1);
    CHECK_STR(g_changed_key, POWER_UNLINKED_KEY);
    const sd_key_t *k = power_unlinked_sd_key();
    CHECK(k && strcmp(k->key, POWER_UNLINKED_KEY) == 0 && k->label == NULL);
    uint8_t buf[64];
    m80_cbor_writer_t w;
    m80_cbor_writer_init(&w, buf, sizeof buf);
    m80_cbor_map_begin(&w);
    m80_cbor_kv_text(&w, "key", k->key);
    m80_cbor_put_text(&w, "value");
    CHECK(k->encode(k->ctx, &w));
    m80_cbor_map_end(&w);
    const golden_vec_t *v = golden_find("clock_changed_unlinked_off_req");
    CHECK(v != NULL);
    CHECK_MEM(buf, (size_t)m80_cbor_writer_finish(&w), v->payload, v->payload_len);
    k->outcome(k->ctx, SD_OUTCOME_REJECTED, "not accepted");
    k->outcome(k->ctx, SD_OUTCOME_DROPPED, NULL);
    k->outcome(k->ctx, SD_OUTCOME_OK, NULL);
    CHECK_EQ_INT(power_core_unlinked_off(), 0);                  /* the keyboard owns it */
    /* no computer: stored, sd_changed says so, nothing else */
    g_attached = false;
    power_core_keyboard_unlinked_off(900);
    CHECK_EQ_INT(power_core_unlinked_off(), 900);
    CHECK_EQ_INT(g_saves, 2);
    CHECK_EQ_INT(g_changed, 2);
    /* an invalid pick (none of the rows gives one) changes nothing and reports nothing */
    power_core_keyboard_unlinked_off(90);
    CHECK_EQ_INT(power_core_unlinked_off(), 900);
    CHECK_EQ_INT(g_changed, 2);
    teardown();
}

TT_SUITE(run_power_unlinked_tests, 1000)
{
    RUN(test_unlinked_accepted_values);
    RUN(test_unlinked_control_key_vectors);
    RUN(test_unlinked_refused_values);
    RUN(test_unlinked_effective_timers);
    RUN(test_unlinked_dim_and_off);
    RUN(test_unlinked_never);
    RUN(test_unlinked_link_changes);
    RUN(test_unlinked_core_tick_reads_the_link);
    RUN(test_unlinked_keyboard_pick_and_report);
}
