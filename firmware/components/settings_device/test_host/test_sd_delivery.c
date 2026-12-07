/*
 * settings_device delivery (docs/contracts/settings-device/README.md "Reporting a change (device)", "Acceptance
 * tests", firmware): the SD_KEY / row registries, and one test per row of "Delivery" against a fake platform
 * (clock, link state, host_id, send, toast) -- the answers are the contract's golden vectors (fixtures/vectors.json);
 * the last test runs CHANGED over a real m80_link_t on an in-memory transport.
 *
 * The fake platform is installed only inside these tests and removed at the end of each (sd_core_set_ops(NULL)), so
 * every other suite in host_tests sees the seam as with no computer attached.
 */
#include <stdlib.h>
#include "tiny_test.h"
#include "vectors.h"
#include "m80_cbor.h"
#include "m80_link.h"
#include "m80_reg.h"
#include "hello_codec.h"
#include "settings_device.h"
#include "../sd_internal.h"

/* ------------------------------------------------------------------------------------------------ fake platform */
#define MAX_SENT 32
static struct {
    uint32_t now;
    bool linked;
    bool has_host;
    uint8_t host[16];
    int fail_send;
    int locks;
    int send_locked;      /* send called with the slot lock held (must stay 0) */
    int nsent;
    struct {
        uint32_t at, token;
        uint8_t p[300];
        size_t n;
    } sent[MAX_SENT];
    char toast[128];
    int toasts;
} F;

static uint32_t f_now(void *c) { (void)c; return F.now; }
static bool f_linked(void *c) { (void)c; return F.linked; }
static bool f_host(void *c, uint8_t out[16])
{
    (void)c;
    if (F.has_host) memcpy(out, F.host, 16);
    return F.has_host;
}
static int f_send(void *c, const uint8_t *p, size_t n, uint32_t token)
{
    (void)c;
    if (F.locks) F.send_locked++; /* never called with the slot lock held */
    if (F.fail_send) return -1;
    if (F.nsent < MAX_SENT) {
        F.sent[F.nsent].at = F.now;
        F.sent[F.nsent].token = token;
        memcpy(F.sent[F.nsent].p, p, n < sizeof F.sent[0].p ? n : sizeof F.sent[0].p);
        F.sent[F.nsent].n = n;
    }
    F.nsent++;
    return 0;
}
static void f_toast(void *c, const char *t)
{
    (void)c;
    snprintf(F.toast, sizeof F.toast, "%s", t);
    F.toasts++;
}
static void f_lock(void *c) { (void)c; F.locks++; }
static void f_unlock(void *c) { (void)c; F.locks--; }
static const sd_ops_t FAKE = {f_now, f_linked, f_host, f_send, f_toast, f_lock, f_unlock, NULL};

/* ------------------------------------------------------------------------------------------------ test keys */
typedef struct {
    char value[300];      /* "" = encode false */
    bool raw;             /* value is a uint, not text */
    int encodes;
    int outcomes;
    sd_outcome_t last;
    char reason[64];
    bool had_reason;
    int locks_seen;       /* F.locks while called (must be 0) */
} tkey_t;

static tkey_t K1, K2, KQ, KB;

static bool t_encode(void *ctx, m80_cbor_writer_t *w)
{
    tkey_t *k = ctx;
    k->encodes++;
    k->locks_seen += F.locks;
    if (!k->value[0]) return false;
    if (k->raw) m80_cbor_put_uint(w, (uint64_t)atoi(k->value));
    else m80_cbor_put_text(w, k->value);
    return true;
}

static void t_outcome(void *ctx, sd_outcome_t o, const char *reason)
{
    tkey_t *k = ctx;
    k->outcomes++;
    k->last = o;
    k->had_reason = reason != NULL;
    k->locks_seen += F.locks;
    snprintf(k->reason, sizeof k->reason, "%s", reason ? reason : "");
}

/* wire keys of this test (the stub's suite uses tst.key / tst.quiet; consumers use their own) */
SD_KEY(tst_sd_d1, .key = "tst.d1", .label = "Test", .encode = t_encode, .outcome = t_outcome, .ctx = &K1);
SD_KEY(tst_sd_d2, .key = "tst.d2", .label = "Other", .encode = t_encode, .outcome = t_outcome, .ctx = &K2);
SD_KEY(tst_sd_dq, .key = "tst.dq", .label = NULL, .encode = t_encode, .outcome = t_outcome, .ctx = &KQ);
SD_KEY(brightness_hosttest, .key = "brightness", .label = "Brightness", .encode = t_encode, .outcome = t_outcome,
       .ctx = &KB); /* (the device's own brightness key lives in sd_rows_own.c, not in host_tests) */
/* a second registration of a wire key, and an invalid wire key: reported and ignored */
SD_KEY(tst_sd_d1_again, .key = "tst.d1", .label = "Again", .encode = t_encode, .outcome = t_outcome, .ctx = &K2);
SD_KEY(tst_sd_bad, .key = "Tst.D1", .label = "Bad", .encode = t_encode, .outcome = t_outcome, .ctx = &K2);

static void setup(void)
{
    memset(&F, 0, sizeof F);
    memset(&K1, 0, sizeof K1);
    memset(&K2, 0, sizeof K2);
    memset(&KQ, 0, sizeof KQ);
    memset(&KB, 0, sizeof KB);
    strcpy(K1.value, "paper");
    strcpy(K2.value, "other");
    strcpy(KQ.value, "quiet");
    strcpy(KB.value, "55");
    KB.raw = true;
    F.linked = true;
    F.has_host = true;
    memset(F.host, 0xA1, 16);
    sd_core_set_ops(&FAKE);
    sd_core_reset();
}

static void teardown(void)
{
    sd_core_reset();
    sd_core_set_ops(NULL);
}

static void tick_until(uint32_t t)
{
    while (F.now < t) {
        sd_core_tick();
        F.now += 100;
    }
    sd_core_tick();
}

static const golden_vec_t *vec(const char *name)
{
    const golden_vec_t *v = golden_find(name);
    if (!v) fprintf(stderr, "  missing golden vector %s\n", name);
    return v;
}

/* the answer vector `name` to the last request sent */
static void answer(const char *name)
{
    const golden_vec_t *v = vec(name);
    if (!v) return;
    sd_core_answer(F.sent[F.nsent - 1].token, v->kind, v->payload, v->payload_len);
}

/* the "value" of the i-th request as text */
static const char *sent_value(int i, char *buf, size_t n)
{
    m80_cbor_item_t body, val;
    buf[0] = 0;
    if (m80_cbor_parse(F.sent[i].p, F.sent[i].n, &body) && m80_cbor_map_get(body, "value", &val))
        m80_cbor_get_text_buf(val, buf, n);
    return buf;
}

static const char *sent_key(int i, char *buf, size_t n)
{
    m80_cbor_item_t body, k;
    buf[0] = 0;
    if (m80_cbor_parse(F.sent[i].p, F.sent[i].n, &body) && m80_cbor_map_get(body, "key", &k))
        m80_cbor_get_text_buf(k, buf, n);
    return buf;
}

/* ------------------------------------------------------------------------------------------------ registries */
static void test_keys_found_by_name_and_second_registration_ignored(void)
{
    const sd_key_t *k = sd_key_find("tst.d1");
    CHECK(k != NULL);
    CHECK_STR(k->id, "tst_sd_d1"); /* the first registration; the second ("Again") was ignored */
    CHECK_STR(k->label, "Test");
    CHECK(sd_key_find("Tst.D1") == NULL);
    CHECK(sd_key_find("tst.none") == NULL);
    CHECK(sd_key_find(NULL) == NULL);
    /* the registry is sorted by wire key, linked through next */
    for (size_t i = 0; i + 1 < sd_key_count(); i++) {
        CHECK(strcmp(sd_key_at(i)->key, sd_key_at(i + 1)->key) < 0);
        CHECK(sd_key_at(i)->next == sd_key_at(i + 1));
    }
    CHECK(sd_key_at(sd_key_count()) == NULL);
}

static int g_nconf;
static char g_conf[8][160];
static void conf_cb(void *ctx, const char *msg)
{
    (void)ctx;
    if (g_nconf < 8) snprintf(g_conf[g_nconf], sizeof g_conf[0], "%s", msg);
    g_nconf++;
}

static bool conf_has(const char *needle)
{
    for (int i = 0; i < g_nconf && i < 8; i++)
        if (strstr(g_conf[i], needle)) return true;
    return false;
}

static void test_refused_key_registrations_are_reported(void)
{
    g_nconf = 0;
    CHECK(sd_conflicts(conf_cb, NULL) >= 2);
    CHECK(conf_has("key \"tst.d1\" registered by tst_sd_d1 and tst_sd_d1_again; tst_sd_d1_again ignored"));
    CHECK(conf_has("key \"Tst.D1\" of tst_sd_bad is not a valid wire key"));
}

static void test_wire_key_rule(void)
{
    CHECK(sd_key_valid("theme"));
    CHECK(sd_key_valid("power.override"));
    CHECK(sd_key_valid("a"));
    CHECK(sd_key_valid("a2345678901234567890123"));  /* 23 bytes */
    CHECK(!sd_key_valid("a23456789012345678901234")); /* 24 */
    CHECK(!sd_key_valid("Theme"));
    CHECK(!sd_key_valid("1theme"));
    CHECK(!sd_key_valid(".x"));
    CHECK(!sd_key_valid("the me"));
    CHECK(!sd_key_valid(""));
    CHECK(!sd_key_valid(NULL));
}

static void test_rows_ranked_by_page_order_id(void)
{
    sd_rank_t store[6];
    sd_ranks_t l = {.v = store, .n = 0, .cap = 6, .what = "row"};
    int items[8];
    CHECK(sd_ranks_insert(&l, &items[0], 0, 900, "about"));
    CHECK(sd_ranks_insert(&l, &items[1], 1, 100, "about_firmware"));
    CHECK(sd_ranks_insert(&l, &items[2], 0, 400, "theme_row"));
    CHECK(sd_ranks_insert(&l, &items[3], 0, 100, "brightness"));
    CHECK(sd_ranks_insert(&l, &items[4], 0, 400, "a_tie")); /* same order: by id */
    static const char *const want[] = {"brightness", "a_tie", "theme_row", "about", "about_firmware"};
    CHECK_EQ_INT(l.n, 5);
    for (size_t i = 0; i < 5; i++) CHECK_STR(l.v[i].id, want[i]);
    CHECK(l.v[0].item == &items[3]);
    g_nconf = 0;
    size_t before = sd_conflicts(NULL, NULL);
    CHECK(!sd_ranks_insert(&l, &items[5], 1, 1, "theme_row")); /* a second registration of the id: ignored */
    CHECK_EQ_INT(l.n, 5);
    CHECK(sd_ranks_insert(&l, &items[6], 1, 900, "restart"));
    CHECK(!sd_ranks_insert(&l, &items[7], 1, 950, "late")); /* full */
    CHECK_EQ_INT(sd_conflicts(NULL, NULL), before + 2);
    sd_conflicts(conf_cb, NULL);
    CHECK(conf_has("row \"theme_row\" registered by theme_row and theme_row; theme_row ignored"));
    CHECK(conf_has("row \"late\" of late ignored: registry full"));
    CHECK(sd_rank_cmp(0, 1, "b", 0, 1, "a") > 0);
    CHECK(sd_rank_cmp(0, 9, "a", 1, 0, "a") < 0);
    CHECK(sd_rank_cmp(0, 1, NULL, 0, 1, "") == 0);
}

/* ------------------------------------------------------------------------------------------------ delivery */
static void test_not_attached_nothing_sent(void)
{
    setup();
    F.linked = false;
    CHECK(!sd_attached());
    CHECK(!sd_changed("tst.d1")); /* the caller applies its no-computer rule */
    CHECK(!sd_pending("tst.d1"));
    tick_until(20000);
    CHECK_EQ_INT(F.nsent, 0);
    CHECK_EQ_INT(K1.encodes, 0);
    F.linked = true;
    tick_until(40000);
    CHECK_EQ_INT(F.nsent, 0); /* a change made with no computer attached is never reported later */
    CHECK(!sd_changed("tst.unregistered"));
    CHECK_EQ_INT(F.locks, 0);
    teardown();
}

static void test_payload_is_the_golden_request(void)
{
    setup();
    CHECK(sd_attached());
    CHECK(sd_changed("brightness"));
    CHECK(sd_pending("brightness"));
    sd_core_tick();
    CHECK_EQ_INT(F.nsent, 1);
    const golden_vec_t *v = vec("settings_device_changed_brightness_req");
    CHECK(v != NULL);
    CHECK_MEM(F.sent[0].p, F.sent[0].n, v->payload, v->payload_len);
    strcpy(KB.value, "");
    KB.raw = false;
    strcpy(K1.value, "paper");
    CHECK(sd_changed("tst.d1"));
    sd_core_tick();
    CHECK_EQ_INT(F.nsent, 2); /* keys are independent: one in flight each */
    CHECK_EQ_INT(sd_core_sent(), 2);
    teardown();
}

static void test_last_write_wins(void)
{
    setup();
    strcpy(K1.value, "one");
    CHECK(sd_changed("tst.d1"));
    sd_core_tick();
    CHECK_EQ_INT(F.nsent, 1);
    char b[32];
    CHECK_STR(sent_value(0, b, sizeof b), "one");
    uint32_t first = F.sent[0].token;
    /* three changes while that request is in flight */
    strcpy(K1.value, "two");
    CHECK(sd_changed("tst.d1"));
    strcpy(K1.value, "three");
    CHECK(sd_changed("tst.d1"));
    F.now += 300;
    sd_core_tick();
    CHECK_EQ_INT(F.nsent, 1); /* at most one in flight per key */
    strcpy(K1.value, "four");
    CHECK(sd_changed("tst.d1"));
    sd_core_tick();
    CHECK_EQ_INT(F.nsent, 1);
    /* the answer to the older value is ignored: no outcome, the newer value goes out at once */
    const golden_vec_t *ok = vec("settings_device_changed_ok_rsp");
    CHECK(ok != NULL);
    sd_core_answer(first, ok->kind, ok->payload, ok->payload_len);
    CHECK_EQ_INT(K1.outcomes, 0);
    CHECK(sd_pending("tst.d1"));
    sd_core_tick();
    CHECK_EQ_INT(F.nsent, 2); /* exactly one more request, with the last value */
    CHECK_STR(sent_value(1, b, sizeof b), "four");
    answer("settings_device_changed_ok_rsp");
    CHECK_EQ_INT(K1.outcomes, 1);
    CHECK(K1.last == SD_OUTCOME_OK);
    CHECK(!sd_pending("tst.d1"));
    tick_until(F.now + 120000);
    CHECK_EQ_INT(F.nsent, 2);
    CHECK_EQ_INT(F.toasts, 0);
    CHECK_EQ_INT(K1.locks_seen, 0); /* encode and outcome run without the lock */
    teardown();
}

static void test_ok_clears_the_slot(void)
{
    setup();
    CHECK(sd_changed("tst.d1"));
    sd_core_tick();
    answer("settings_device_changed_ok_rsp");
    CHECK(!sd_pending("tst.d1"));
    CHECK(K1.last == SD_OUTCOME_OK && !K1.had_reason);
    CHECK_EQ_INT(F.toasts, 0);
    sd_core_answer(F.sent[0].token, M80_KIND_RSP, NULL, 0); /* a duplicate answer: ignored */
    CHECK_EQ_INT(K1.outcomes, 1);
    teardown();
}

static void test_rejected_reverts_with_reason_and_toast(void)
{
    setup();
    CHECK(sd_changed("tst.d1"));
    sd_core_tick();
    answer("settings_device_changed_rejected_rsp");
    CHECK(!sd_pending("tst.d1"));
    CHECK_EQ_INT(K1.outcomes, 1);
    CHECK(K1.last == SD_OUTCOME_REJECTED && K1.had_reason);
    CHECK_STR(K1.reason, "unknown theme");
    CHECK_EQ_INT(F.toasts, 1);
    CHECK_STR(F.toast, "Test failed: unknown theme");
    /* a NULL label: the consumer shows its own toast */
    CHECK(sd_changed("tst.dq"));
    sd_core_tick();
    answer("settings_device_changed_rejected_rsp");
    CHECK(KQ.last == SD_OUTCOME_REJECTED);
    CHECK_STR(KQ.reason, "unknown theme");
    CHECK_EQ_INT(F.toasts, 1);
    teardown();
}

static void test_reason_cut_to_48_bytes_at_a_character(void)
{
    setup();
    CHECK(sd_changed("tst.d1"));
    sd_core_tick();
    /* {"ok": false, "reason": 47 x "a" + "é" + "b"} -- 50 bytes: cut before the two-byte character */
    char reason[64];
    memset(reason, 'a', 47);
    strcpy(reason + 47, "\xC3\xA9" "b");
    uint8_t buf[96];
    m80_cbor_writer_t w;
    m80_cbor_writer_init(&w, buf, sizeof buf);
    m80_cbor_map_begin(&w);
    m80_cbor_kv_bool(&w, "ok", false);
    m80_cbor_kv_text(&w, "reason", reason);
    m80_cbor_map_end(&w);
    sd_core_answer(F.sent[0].token, M80_KIND_RSP, buf, (size_t)m80_cbor_writer_finish(&w));
    CHECK_EQ_INT(strlen(K1.reason), 47);
    teardown();
}

static void test_err2_is_a_refusal_not_accepted(void)
{
    setup();
    CHECK(sd_changed("tst.d1"));
    sd_core_tick();
    answer("settings_device_changed_bad_payload_err");
    CHECK(!sd_pending("tst.d1"));
    CHECK(K1.last == SD_OUTCOME_REJECTED);
    CHECK_STR(K1.reason, "not accepted");
    CHECK_STR(F.toast, "Test failed: not accepted");
    teardown();
}

static void test_err4_drops_quietly(void)
{
    setup();
    CHECK(sd_changed("brightness"));
    sd_core_tick();
    answer("settings_device_changed_unknown_key_err");
    CHECK(!sd_pending("brightness"));
    CHECK_EQ_INT(KB.outcomes, 1);
    CHECK(KB.last == SD_OUTCOME_DROPPED && !KB.had_reason);
    CHECK_EQ_INT(F.toasts, 0);
    CHECK(sd_attached());
    tick_until(F.now + 120000);
    CHECK_EQ_INT(F.nsent, 1); /* not retried */
    teardown();
}

static void test_err1_drops_everything_until_hello(void)
{
    setup();
    CHECK(sd_changed("tst.d1"));
    CHECK(sd_changed("tst.d2"));
    sd_core_tick();
    CHECK_EQ_INT(F.nsent, 2);
    char b[32];
    int i1 = strcmp(sent_key(0, b, sizeof b), "tst.d1") == 0 ? 0 : 1;
    const golden_vec_t *v = vec("settings_device_changed_old_service_err");
    CHECK(v != NULL);
    sd_core_answer(F.sent[i1].token, v->kind, v->payload, v->payload_len);
    CHECK(K1.last == SD_OUTCOME_DROPPED && K2.last == SD_OUTCOME_DROPPED); /* every slot */
    CHECK_EQ_INT(K1.outcomes + K2.outcomes, 2);
    CHECK(!sd_pending("tst.d1") && !sd_pending("tst.d2"));
    CHECK(!sd_attached());
    CHECK(!sd_changed("tst.d1")); /* behaves as with no computer attached */
    sd_core_answer(F.sent[1 - i1].token, M80_KIND_RSP, vec("settings_device_changed_ok_rsp")->payload,
                   vec("settings_device_changed_ok_rsp")->payload_len); /* the other answer: ignored */
    CHECK_EQ_INT(K2.outcomes, 1);
    tick_until(F.now + 100000);
    CHECK_EQ_INT(F.nsent, 2);
    sd_core_hello(F.host); /* the next HELLO: attached again */
    CHECK(sd_attached());
    CHECK(sd_changed("tst.d1"));
    sd_core_tick();
    CHECK_EQ_INT(F.nsent, 3);
    teardown();
}

static void test_busy_retries_at_0_5_15_35_95_155(void)
{
    setup();
    CHECK(sd_changed("tst.d1"));
    const golden_vec_t *busy = vec("settings_device_changed_busy_err");
    CHECK(busy != NULL);
    int answered = 0;
    while (F.now <= 160000) {
        sd_core_tick();
        while (answered < F.nsent) { /* ERR 3 at once, every time */
            sd_core_answer(F.sent[answered].token, busy->kind, busy->payload, busy->payload_len);
            answered++;
        }
        F.now += 100;
    }
    static const uint32_t want[] = {0, 5000, 15000, 35000, 95000, 155000};
    CHECK_EQ_INT(F.nsent, 6);
    for (int i = 0; i < 6; i++) CHECK_EQ_INT(F.sent[i].at, want[i]);
    CHECK(sd_pending("tst.d1")); /* kept */
    CHECK_EQ_INT(K1.outcomes, 0);
    CHECK_EQ_INT(K1.encodes, 6); /* each a new REQ with the current value */
    teardown();
}

static void test_timeout_retries_at_0_15_35_65(void)
{
    setup();
    CHECK(sd_changed("tst.d1"));
    tick_until(70000);
    static const uint32_t want[] = {0, 15000, 35000, 65000};
    CHECK_EQ_INT(F.nsent, 4);
    for (int i = 0; i < 4; i++) CHECK_EQ_INT(F.sent[i].at, want[i]);
    /* a late answer to the first request is ignored */
    sd_core_answer(F.sent[0].token, M80_KIND_RSP, vec("settings_device_changed_ok_rsp")->payload,
                   vec("settings_device_changed_ok_rsp")->payload_len);
    CHECK_EQ_INT(K1.outcomes, 0);
    CHECK(sd_pending("tst.d1"));
    /* the link's own timeout callback (kind -1) counts the same, and a new change restarts the schedule */
    sd_core_answer(F.sent[3].token, -1, NULL, 0);
    uint32_t t = F.now;
    strcpy(K1.value, "newer");
    CHECK(sd_changed("tst.d1"));
    tick_until(t + 200);
    CHECK_EQ_INT(F.nsent, 5);
    CHECK_EQ_INT(F.sent[4].at, t);
    teardown();
}

static void test_other_errors_and_send_failures_retry(void)
{
    setup();
    CHECK(sd_changed("tst.d1"));
    sd_core_tick();
    uint8_t err7[32];
    m80_cbor_writer_t w;
    m80_cbor_writer_init(&w, err7, sizeof err7);
    m80_cbor_map_begin(&w);
    m80_cbor_kv_uint(&w, "code", 7);
    m80_cbor_kv_text(&w, "msg", "internal");
    m80_cbor_map_end(&w);
    sd_core_answer(F.sent[0].token, M80_KIND_ERR, err7, (size_t)m80_cbor_writer_finish(&w));
    CHECK(sd_pending("tst.d1"));
    sd_core_answer(F.sent[0].token, M80_KIND_RSP, (const uint8_t *)"\xa0", 1); /* stale: ignored */
    F.fail_send = 1; /* the link does not take the next attempt: retried on the schedule too */
    tick_until(5000);
    CHECK_EQ_INT(F.nsent, 1);
    F.fail_send = 0;
    tick_until(14900);
    CHECK_EQ_INT(F.nsent, 1);
    tick_until(15000);
    CHECK_EQ_INT(F.nsent, 2);
    /* an RSP that is not {"ok": bool}: retried like another code */
    sd_core_answer(F.sent[1].token, M80_KIND_RSP, (const uint8_t *)"\xa0", 1);
    CHECK(sd_pending("tst.d1"));
    CHECK_EQ_INT(K1.outcomes, 0);
    teardown();
}

static void test_encode_false_clears_quietly(void)
{
    setup();
    CHECK(sd_changed("tst.d1"));
    strcpy(K1.value, ""); /* e.g. the override already ended */
    sd_core_tick();
    CHECK_EQ_INT(F.nsent, 0);
    CHECK(!sd_pending("tst.d1"));
    CHECK_EQ_INT(K1.outcomes, 0);
    CHECK_EQ_INT(F.toasts, 0);
    teardown();
}

static void test_value_over_256_bytes_is_refused(void)
{
    setup();
    memset(K1.value, 'x', 250);
    K1.value[250] = 0; /* 252 bytes encoded: fine */
    CHECK(sd_changed("tst.d1"));
    sd_core_tick();
    CHECK_EQ_INT(F.nsent, 1);
    answer("settings_device_changed_ok_rsp");
    memset(K1.value, 'x', 260);
    K1.value[260] = 0; /* 263 bytes: the service would answer ERR 2 "value" -- refused here, nothing sent */
    CHECK(sd_changed("tst.d1"));
    sd_core_tick();
    CHECK_EQ_INT(F.nsent, 1);
    CHECK(!sd_pending("tst.d1"));
    CHECK(K1.last == SD_OUTCOME_REJECTED);
    CHECK_STR(K1.reason, "not accepted");
    CHECK_STR(F.toast, "Test failed: not accepted");
    CHECK_EQ_INT(F.send_locked, 0);
    teardown();
}

static void test_link_lost_then_hello_same_host_resends(void)
{
    setup();
    CHECK(sd_changed("tst.d1"));
    sd_core_tick();
    CHECK_EQ_INT(F.nsent, 1);
    uint32_t old = F.sent[0].token;
    F.linked = false; /* the link is lost: the slot is kept with its host_id */
    tick_until(F.now + 40000);
    CHECK(sd_pending("tst.d1"));
    CHECK_EQ_INT(F.nsent, 1);
    F.linked = true;
    sd_core_hello(F.host); /* the same computer */
    CHECK(sd_pending("tst.d1"));
    CHECK_EQ_INT(K1.outcomes, 0);
    sd_core_answer(old, M80_KIND_RSP, vec("settings_device_changed_ok_rsp")->payload,
                   vec("settings_device_changed_ok_rsp")->payload_len); /* abandoned: ignored */
    CHECK_EQ_INT(K1.outcomes, 0);
    sd_core_tick(); /* the first tick after the HELLO response */
    CHECK_EQ_INT(F.nsent, 2);
    answer("settings_device_changed_ok_rsp");
    CHECK(K1.last == SD_OUTCOME_OK);
    teardown();
}

static void test_hello_from_another_host_or_none_drops(void)
{
    setup();
    CHECK(sd_changed("tst.d1"));
    CHECK(sd_changed("tst.d2"));
    sd_core_tick();
    uint8_t other[16];
    memset(other, 0xB2, sizeof other);
    sd_core_hello(other); /* another computer: a change meant for one never goes to another */
    CHECK(!sd_pending("tst.d1") && !sd_pending("tst.d2"));
    CHECK(K1.last == SD_OUTCOME_DROPPED && K2.last == SD_OUTCOME_DROPPED);
    CHECK_EQ_INT(F.toasts, 0);
    tick_until(F.now + 20000);
    CHECK_EQ_INT(F.nsent, 2);
    /* a HELLO without host_id */
    CHECK(sd_changed("tst.d1"));
    sd_core_hello(NULL);
    CHECK(!sd_pending("tst.d1"));
    CHECK_EQ_INT(K1.outcomes, 2);
    /* a change made in a session without host_id is dropped even at a HELLO that has one */
    F.has_host = false;
    CHECK(sd_changed("tst.d1"));
    sd_core_hello(F.host);
    CHECK(!sd_pending("tst.d1"));
    CHECK_EQ_INT(F.locks, 0);
    teardown();
}

static void test_hooks_registered(void)
{
    const m80_reg_hook_t *h = m80_reg_hook("settings_device_hello");
    CHECK(h != NULL);
    CHECK_EQ_INT(h->kind, M80_REG_HOOK_HELLO);
    CHECK(h->order < 1000); /* before the profile's activation */
    h = m80_reg_hook("settings_device_tick");
    CHECK(h != NULL && h->kind == M80_REG_HOOK_TICK && h->tick);
    /* the HELLO hook hands the session's host_id to the core */
    setup();
    CHECK(sd_changed("tst.d1"));
    m80_hello_req_t q;
    memset(&q, 0, sizeof q);
    q.has_host_id = true;
    memcpy(q.host_id, F.host, 16);
    m80_reg_hook("settings_device_hello")->hello(NULL, &q);
    CHECK(sd_pending("tst.d1"));
    q.has_host_id = false;
    m80_reg_hook("settings_device_hello")->hello(NULL, &q);
    CHECK(!sd_pending("tst.d1"));
    teardown();
}

/* ------------------------------------------------------------------------------------------------ over a link */
static uint8_t g_out[2048];
static size_t g_out_len;
static int wire_write(void *ctx, const uint8_t *d, size_t n)
{
    (void)ctx;
    if (n > sizeof g_out - g_out_len) return -1;
    memcpy(g_out + g_out_len, d, n);
    g_out_len += n;
    return (int)n;
}
static uint32_t link_now(void) { return F.now; }
static struct {
    int n;
    m80_hdr_t h;
    uint8_t p[512];
    size_t pl;
} g_got;
static void collect(void *ctx, const m80_hdr_t *h, const uint8_t *p, size_t n)
{
    (void)ctx;
    g_got.n++;
    g_got.h = *h;
    memcpy(g_got.p, p, n < sizeof g_got.p ? n : sizeof g_got.p);
    g_got.pl = n;
}
static m80_link_t g_link;
static int link_send(void *c, const uint8_t *p, size_t n, uint32_t token)
{
    (void)c;
    return sd_link_send(&g_link, p, n, token);
}

static void test_changed_over_a_link(void)
{
    setup();
    sd_ops_t ops = FAKE;
    ops.send = link_send;
    sd_core_set_ops(&ops);
    m80_link_port_t port = {.write = wire_write, .now_ms = link_now};
    m80_link_init(&g_link, &port);
    g_out_len = 0;
    CHECK(sd_changed("brightness"));
    sd_core_tick();
    static m80_deframer_t df;
    memset(&g_got, 0, sizeof g_got);
    m80_deframer_init(&df, collect, NULL);
    m80_deframer_feed(&df, g_out, g_out_len);
    CHECK_EQ_INT(g_got.n, 1);
    CHECK_EQ_INT(g_got.h.chan, 0);
    CHECK_EQ_INT(g_got.h.kind, M80_KIND_REQ);
    CHECK_EQ_INT(g_got.h.method, 8);
    const golden_vec_t *req = vec("settings_device_changed_brightness_req");
    CHECK_MEM(g_got.p, g_got.pl, req->payload, req->payload_len);
    /* the service's ERR 4, with the device's seq */
    const golden_vec_t *err = vec("settings_device_changed_unknown_key_err");
    m80_hdr_t h = {.ver = 1, .chan = 0, .kind = M80_KIND_ERR, .seq = g_got.h.seq, .method = 8};
    uint8_t wire[256];
    int n = m80_frame_encode(&h, err->payload, err->payload_len, M80_MAX_FRAME, wire, sizeof wire);
    CHECK(n > 0);
    m80_link_feed(&g_link, wire, (size_t)n);
    CHECK(KB.last == SD_OUTCOME_DROPPED);
    CHECK(!sd_pending("brightness"));
    /* the link's 10 s timeout reaches the core as "no answer": retried 5 s later */
    CHECK(sd_changed("brightness"));
    sd_core_tick();
    F.now += SD_ANSWER_TIMEOUT_MS;
    g_out_len = 0;
    m80_link_poll(&g_link);
    CHECK(sd_pending("brightness"));
    tick_until(F.now + 4900);
    CHECK_EQ_INT(g_out_len, 0);
    tick_until(F.now + 200);
    CHECK(g_out_len > 0);
    teardown();
}

static void test_retry_schedule_values(void)
{
    CHECK_EQ_INT(sd_retry_delay_ms(1), 5000);
    CHECK_EQ_INT(sd_retry_delay_ms(2), 10000);
    CHECK_EQ_INT(sd_retry_delay_ms(3), 20000);
    CHECK_EQ_INT(sd_retry_delay_ms(4), 60000);
    CHECK_EQ_INT(sd_retry_delay_ms(40), 60000);
}

TT_SUITE(run_sd_delivery_tests, 1000)
{
    RUN(test_keys_found_by_name_and_second_registration_ignored);
    RUN(test_refused_key_registrations_are_reported);
    RUN(test_wire_key_rule);
    RUN(test_rows_ranked_by_page_order_id);
    RUN(test_not_attached_nothing_sent);
    RUN(test_payload_is_the_golden_request);
    RUN(test_last_write_wins);
    RUN(test_ok_clears_the_slot);
    RUN(test_rejected_reverts_with_reason_and_toast);
    RUN(test_reason_cut_to_48_bytes_at_a_character);
    RUN(test_err2_is_a_refusal_not_accepted);
    RUN(test_err4_drops_quietly);
    RUN(test_err1_drops_everything_until_hello);
    RUN(test_busy_retries_at_0_5_15_35_95_155);
    RUN(test_timeout_retries_at_0_15_35_65);
    RUN(test_other_errors_and_send_failures_retry);
    RUN(test_encode_false_clears_quietly);
    RUN(test_value_over_256_bytes_is_refused);
    RUN(test_link_lost_then_hello_same_host_resends);
    RUN(test_hello_from_another_host_or_none_drops);
    RUN(test_hooks_registered);
    RUN(test_changed_over_a_link);
    RUN(test_retry_schedule_values);
    teardown(); /* (a failed CHECK returns early: leave the seam as with no computer for the other suites) */
}
