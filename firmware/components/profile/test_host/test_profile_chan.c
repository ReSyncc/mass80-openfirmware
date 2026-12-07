/*
 * Channel 7 through the registry and on the wire: the registrations (channel + cap "profile", the boot / tick / HELLO
 * hooks, dbg.profile), the firmware's core without a card, the seam functions, and the contract's golden frames
 * (docs/contracts/profiles/fixtures/vectors.json) reproduced byte for byte by a link whose channel 7 runs a private core
 * over the fixtures' story (Work Mac caching graphite, syncing paper; Studio Mac).
 */
#include <stdio.h>
#include <string.h>
#include "m80_reg.h"
#include "profile_fixtures.h"
#include "profile_testkit.h"
#include "tiny_test.h"
#include "vectors.h"

/* ------------------------------------------------------------------------------------------------ registry */

#define MAX_CALLS 8
typedef struct {
    const char *who;
    profile_activation_t a;
    profile_section_data_t d;
} call_t;
static call_t g_calls[MAX_CALLS];
static int g_n;

static void on_activate(void *ctx, const profile_activation_t *a, const profile_section_data_t *d)
{
    if (g_n < MAX_CALLS) g_calls[g_n] = (call_t){ .who = (const char *)ctx, .a = *a, .d = *d };
    g_n++;
}

/* Registered with the macro, in an order unrelated to their callback order: (100, b) < (100, c) < (200, late). */
PROFILE_SECTION(tst_profile_late, .name = "tst_late", .max_bytes = 16, .order = 200, .on_activate = on_activate,
                .ctx = (void *)"late");
PROFILE_SECTION(tst_profile_c, .name = "tst_c", .max_bytes = 8192, .order = 100, .on_activate = on_activate,
                .ctx = (void *)"c");
PROFILE_SECTION(tst_profile_b, .name = "tst_b", .max_bytes = 8192, .order = 100, .on_activate = on_activate,
                .ctx = (void *)"b");

static void test_profile_registrations(void)
{
    const m80_reg_channel_t *c = m80_reg_channel(PROFILE_CHAN);
    CHECK(c != NULL);
    CHECK_STR(c->name, "profile");
    CHECK(c->cap != NULL);
    CHECK_STR(c->cap, "profile");
    const m80_reg_hook_t *h = m80_reg_hook("profile_boot");
    CHECK(h != NULL);
    CHECK_EQ_INT(h->kind, M80_PHASE_SETTINGS);
    CHECK_EQ_INT(h->order, 900);
    CHECK(h->init != NULL);
    CHECK(m80_reg_hook("profile_tick") != NULL && m80_reg_hook("profile_tick")->kind == M80_REG_HOOK_TICK);
    CHECK(m80_reg_hook("profile_hello") != NULL && m80_reg_hook("profile_hello")->kind == M80_REG_HOOK_HELLO);
    const m80_reg_setting_t *s = m80_reg_setting("dbg.profile");
    CHECK(s != NULL && s->get != NULL && s->set != NULL);
}

/* The boot hook, as main.c runs it at M80_PHASE_SETTINGS: every registered section once, neutral, in (order, id). */
static void test_profile_boot_activation_is_neutral_once_per_section_in_order(void)
{
    const m80_reg_hook_t *h = m80_reg_hook("profile_boot");
    CHECK(h != NULL && h->init != NULL);
    g_n = 0;
    h->init(NULL);
    const char *order[3];
    int mine = 0;
    for (int i = 0; i < g_n && i < MAX_CALLS; i++) {
        const char *w = g_calls[i].who;
        if (!w || (strcmp(w, "b") && strcmp(w, "c") && strcmp(w, "late"))) continue; /* other components' sections */
        CHECK(mine < 3);
        order[mine++] = w;
        CHECK_EQ_INT(g_calls[i].a.source, PROFILE_SOURCE_NEUTRAL);
        CHECK(!g_calls[i].a.has_host);
        CHECK_STR(g_calls[i].a.name, "");
        CHECK_EQ_INT(g_calls[i].d.status, PROFILE_SECTION_NONE);
        CHECK(g_calls[i].d.data == NULL);
        CHECK_EQ_INT(g_calls[i].d.len, 0);
    }
    CHECK_EQ_INT(mine, 3);
    CHECK_STR(order[0], "b");
    CHECK_STR(order[1], "c");
    CHECK_STR(order[2], "late");
}

static int via_registry(uint8_t kind, uint16_t method, m80_reply_t *r, uint8_t *buf, size_t cap)
{
    const m80_reg_channel_t *c = m80_reg_channel(PROFILE_CHAN);
    m80_msg_t m = { 0 };
    m.chan = PROFILE_CHAN;
    m.kind = kind;
    m.method = method;
    m80_cbor_writer_init(&r->w, buf, cap);
    r->err_msg = NULL;
    return c->handler(c->ctx, &m, r);
}

/* In the host tests the firmware's core has no environment: no card. */
static void test_profile_firmware_core_without_card(void)
{
    static uint8_t buf[512];
    m80_reply_t r;
    for (uint16_t method = 1; method <= 6; method++) {
        int code = via_registry(M80_KIND_REQ, method, &r, buf, sizeof buf);
        if (method == PROFILE_ACTIVE) {
            CHECK_EQ_INT(code, M80_ERR_UNKNOWN_METHOD);
            continue;
        }
        CHECK_EQ_INT(code, M80_ERR_NOT_FOUND);
        CHECK(r.err_msg != NULL);
        CHECK_STR(r.err_msg, "no sd card");
    }
    CHECK_EQ_INT(via_registry(M80_KIND_REQ, 0x7fff, &r, buf, sizeof buf), M80_ERR_UNKNOWN_METHOD);
    CHECK(r.err_msg == NULL); /* the link sends its default text, "unknown method" */
    CHECK_EQ_INT(via_registry(M80_KIND_EVT, PROFILE_STATE, &r, buf, sizeof buf), 0);

    /* dbg.profile: neutral, nothing cached; the halt hook does not exist here */
    const m80_reg_setting_t *s = m80_reg_setting("dbg.profile");
    m80_msg_t m = { 0 };
    m80_cbor_writer_init(&r.w, buf, sizeof buf);
    CHECK_EQ_INT(s->get(s->ctx, &m, &r), 0);
    int n = m80_cbor_writer_finish(&r.w);
    m80_cbor_item_t it, v, a;
    CHECK(n > 0 && m80_cbor_parse(buf, (size_t)n, &it));
    CHECK(m80_cbor_map_get(it, "active", &a) && m80_cbor_map_get(a, "source", &v));
    char text[16];
    CHECK(m80_cbor_get_text_buf(v, text, sizeof text));
    CHECK_STR(text, "neutral");
    CHECK(m80_cbor_map_get(a, "host_id", &v) && v.n == 1 && v.p[0] == 0xf6);
    uint64_t u = 99;
    CHECK(m80_cbor_map_get(it, "cached", &v) && m80_cbor_get_uint(v, &u) && u == 0);
    bool b = true;
    CHECK(m80_cbor_map_get(it, "incoming", &v) && m80_cbor_get_bool(v, &b) && !b);
    CHECK(m80_cbor_map_get(it, "activations", &v) && m80_cbor_get_uint(v, &u));
    CHECK(m80_cbor_map_get(it, "sections", &v) && m80_cbor_type(v) == M80_CBOR_ARRAY);
    uint8_t p[32];
    m80_cbor_writer_t w;
    m80_cbor_writer_init(&w, p, sizeof p);
    m80_cbor_map_begin(&w);
    m80_cbor_kv_uint(&w, "halt_at", 3);
    m80_cbor_map_end(&w);
    n = m80_cbor_writer_finish(&w);
    CHECK(m80_cbor_parse(p, (size_t)n, &it));
    r.err_msg = NULL;
    CHECK_EQ_INT(s->set(s->ctx, &m, it, &r), M80_ERR_UNSUPPORTED);
    m80_cbor_writer_init(&w, p, sizeof p);
    m80_cbor_put_uint(&w, 3);
    n = m80_cbor_writer_finish(&w);
    CHECK(m80_cbor_parse(p, (size_t)n, &it));
    CHECK_EQ_INT(s->set(s->ctx, &m, it, &r), M80_ERR_BAD_PAYLOAD);
}

static void test_profile_seam_functions(void)
{
    profile_activation_t a;
    memset(&a, 0x5a, sizeof a);
    profile_active(&a);
    CHECK_EQ_INT(a.source, PROFILE_SOURCE_NEUTRAL);
    CHECK(!a.has_host);
    CHECK_STR(a.name, "");
    char name[49] = "stale";
    CHECK(!profile_active_name(name, sizeof name));
    CHECK_STR(name, "");
    CHECK_EQ_INT(profile_each_section("theme", NULL, NULL), 0);

    /* a host profile active (set directly, restored below): the name, cut at a character boundary */
    profile_core_t *g = profile_global();
    const profile_activation_t saved = g->active;
    g->active.has_host = true;
    g->active.source = PROFILE_SOURCE_CACHE;
    strcpy(g->active.name, "Caf\xc3\xa9 Mac");
    CHECK(profile_active_name(name, sizeof name));
    CHECK_STR(name, "Caf\xc3\xa9 Mac");
    CHECK(profile_active_name(name, 5)); /* room for 4 bytes: "Caf" + half of the é -> "Caf" */
    CHECK_STR(name, "Caf");
    CHECK(profile_active_name(name, 6));
    CHECK_STR(name, "Caf\xc3\xa9");
    CHECK(profile_active_name(name, 1));
    CHECK_STR(name, "");
    g->active = saved;
    CHECK(!profile_active_name(name, sizeof name));
}

/* ------------------------------------------------------------------------------------------------ golden frames */

static m80_link_t g_link;
static uint8_t g_tx[32768];
static size_t g_txn;

static int cap_write(void *ctx, const uint8_t *d, size_t n)
{
    (void)ctx;
    if (g_txn + n > sizeof g_tx) return -1;
    memcpy(g_tx + g_txn, d, n);
    g_txn += n;
    return (int)n;
}

static int kit_handler(void *ctx, const m80_msg_t *m, m80_reply_t *r)
{
    kit_t *k = ctx;
    if (m->kind != M80_KIND_REQ) return 0;
    size_t max = M80_MAX_PAYLOAD;
    if (m->link->peer_max_frame > M80_MIN_FRAME) max = (size_t)m->link->peer_max_frame - M80_MIN_FRAME;
    return profile_core_request(&k->core, m->method, m->body, max, &r->w, &r->err_msg);
}

typedef struct {
    uint8_t kind;
    uint16_t seq, method;
    const uint8_t *wire;
    size_t wire_len;
    uint8_t payload[1024];
    size_t plen;
} frame_t;

static frame_t g_frames[8];
static int g_nframes;

/* Split what the link wrote into frames (wire bytes incl. the 0x00) and decode them. */
static void split(void)
{
    static uint8_t dec[M80_MAX_FRAME];
    g_nframes = 0;
    size_t start = 0;
    for (size_t i = 0; i < g_txn && g_nframes < 8; i++) {
        if (g_tx[i] != 0) continue;
        frame_t *f = &g_frames[g_nframes++];
        m80_hdr_t h;
        const uint8_t *p;
        size_t pl;
        f->wire = g_tx + start;
        f->wire_len = i + 1 - start;
        f->kind = 0xff;
        if (m80_frame_decode(g_tx + start, i - start, dec, sizeof dec, &h, &p, &pl) == M80_OK && pl <= sizeof f->payload) {
            f->kind = h.kind;
            f->seq = h.seq;
            f->method = h.method;
            memcpy(f->payload, p, pl);
            f->plen = pl;
        }
        start = i + 1;
    }
}

/* Feed one REQ (seq, method, payload) to the link; returns how many frames it answered with. */
static int send_req(uint16_t seq, uint16_t method, const uint8_t *payload, size_t n)
{
    static uint8_t wire[M80_MAX_WIRE];
    m80_hdr_t h = { M80_PROTO_VER, PROFILE_CHAN, M80_KIND_REQ, seq, method };
    int wl = m80_frame_encode(&h, payload, n, M80_MAX_FRAME, wire, sizeof wire);
    if (wl < 0) return -1;
    g_txn = 0;
    m80_link_feed(&g_link, wire, (size_t)wl);
    split();
    return g_nframes;
}

/* The request vector `req` (or seq/method with the payload of vector `payload_of`) is answered with exactly `rsp`. */
static bool answers(const char *req, uint16_t seq, uint16_t method, const char *payload_of, const char *rsp)
{
    const golden_vec_t *q = req ? golden_find(req) : NULL;
    const golden_vec_t *p = payload_of ? golden_find(payload_of) : NULL;
    const golden_vec_t *a = golden_find(rsp);
    if ((req && !q) || (payload_of && !p) || !a) {
        fprintf(stderr, "  missing vector (%s, %s, %s)\n", req ? req : "-", payload_of ? payload_of : "-", rsp);
        return false;
    }
    if (q) {
        g_txn = 0;
        m80_link_feed(&g_link, q->wire, q->wire_len);
        split();
    } else {
        send_req(seq, method, p ? p->payload : NULL, p ? p->payload_len : 0);
    }
    if (g_nframes < 1) return false;
    const frame_t *f = &g_frames[g_nframes - 1]; /* the reply comes last (after an ACTIVE of a pending activation) */
    if (f->wire_len != a->wire_len || memcmp(f->wire, a->wire, a->wire_len) != 0) {
        fprintf(stderr, "  %s: reply differs from the golden frame (%zu vs %zu bytes, kind %d)\n", rsp, f->wire_len,
                a->wire_len, f->kind);
        return false;
    }
    return true;
}

/* The captured frames hold one ACTIVE EVT equal to vector `name` but for its seq. */
static bool active_is(const char *name)
{
    const golden_vec_t *v = golden_find(name);
    if (!v) return false;
    split();
    for (int i = 0; i < g_nframes; i++) {
        const frame_t *f = &g_frames[i];
        if (f->kind != M80_KIND_EVT) continue;
        return f->method == PROFILE_ACTIVE && f->plen == v->payload_len && memcmp(f->payload, v->payload, f->plen) == 0;
    }
    fprintf(stderr, "  no ACTIVE among %d frames (want %s)\n", g_nframes, name);
    return false;
}

static void tick(kit_t *k)
{
    g_txn = 0;
    profile_core_tick(&k->core);
}

static void hello(kit_t *k, const uint8_t *host_id)
{
    profile_core_hello(&k->core, host_id != NULL, host_id);
    tick(k);
}

static void test_profile_golden_frames(void)
{
    kit_t *k = kit_start(NULL);
    const m80_link_port_t port = { .write = cap_write };
    m80_link_init(&g_link, &port);
    m80_link_register(&g_link, PROFILE_CHAN, kit_handler, k);
    k->use_link = true;
    k->link = &g_link;
    const kit_file_t graphite[] = { { "theme.cbor", fx_section_graphite, FX_SECTION_GRAPHITE_LEN } };
    const kit_file_t paper[] = { { "theme.cbor", fx_section_paper, FX_SECTION_PAPER_LEN } };
    kit_seed(k, fx_work, fx_rev_old, "Work Mac", graphite, 1, 0);
    kit_seed(k, fx_studio, fx_rev_studio, "Studio Mac", paper, 1, FX_STUDIO_LAST_USED);
    g_txn = 0;
    kit_reboot(k); /* boot: recovery, the neutral activation (not sent) */
    CHECK_EQ_INT(g_txn, 0);

    /* the handshake of Work Mac: its cached (old) profile; STATE shows it */
    hello(k, fx_work);
    CHECK(active_is("profile_active_cache"));
    CHECK(answers("profile_state_req", 0, 0, NULL, "profile_state_rsp"));
    /* TIME_SET arrives: the activation made without a clock is stamped */
    k->clock_valid = true;
    k->now = FX_WORK_LAST_USED;
    tick(k);
    /* the sync: no BEGIN yet, BEGIN, nothing staged, the wrong bytes staged, then the right ones */
    CHECK(answers(NULL, 78, PROFILE_COMMIT, "profile_commit_req", "profile_commit_err_rev"));
    CHECK(answers("profile_begin_req", 0, 0, NULL, "profile_begin_rsp"));
    CHECK(answers(NULL, 76, PROFILE_COMMIT, "profile_commit_req", "profile_commit_err_missing"));
    kit_stage(k, fx_work, "theme.cbor", fx_section_graphite, FX_SECTION_GRAPHITE_LEN);
    CHECK(answers(NULL, 77, PROFILE_COMMIT, "profile_commit_req", "profile_commit_err_hash"));
    kit_stage(k, fx_work, "theme.cbor", fx_section_paper, FX_SECTION_PAPER_LEN);
    CHECK(answers("profile_commit_req", 0, 0, NULL, "profile_commit_rsp"));
    CHECK_EQ_INT(g_nframes, 1); /* the activation follows the response ... */
    tick(k);
    CHECK(active_is("profile_active_sync")); /* ... in the next tick */
    CHECK(answers("profile_list_req", 0, 0, NULL, "profile_list_rsp"));
    CHECK(answers("profile_forget_req", 0, 0, NULL, "profile_forget_rsp"));
    CHECK(answers(NULL, 84, PROFILE_FORGET, "profile_forget_req", "profile_forget_err"));

    /* a computer without host_id */
    hello(k, NULL);
    CHECK(active_is("profile_active_neutral"));
    CHECK(answers(NULL, 72, PROFILE_STATE, NULL, "profile_state_rsp_no_host"));
    CHECK(answers(NULL, 74, PROFILE_BEGIN, "profile_begin_req", "profile_begin_err_no_host"));

    /* Work Mac forgotten (from any session), then its handshake: nothing cached */
    uint8_t p[64];
    size_t n = kit_forget_payload(p, sizeof p, fx_work);
    CHECK_EQ_INT(send_req(90, PROFILE_FORGET, p, n), 1);
    CHECK_EQ_INT(g_frames[0].kind, M80_KIND_RSP);
    hello(k, fx_work);
    CHECK(active_is("profile_active_neutral"));
    CHECK(answers(NULL, 71, PROFILE_STATE, NULL, "profile_state_rsp_not_cached"));

    /* no card */
    k->tfs.no_media = true;
    CHECK(answers(NULL, 86, PROFILE_STATE, NULL, "profile_err_no_sd"));
    k->use_link = false;
    kit_stop(k);
}

TT_SUITE(run_profile_chan_tests, 1000)
{
    RUN(test_profile_registrations);
    RUN(test_profile_boot_activation_is_neutral_once_per_section_in_order);
    RUN(test_profile_firmware_core_without_card);
    RUN(test_profile_seam_functions);
    RUN(test_profile_golden_frames);
}
