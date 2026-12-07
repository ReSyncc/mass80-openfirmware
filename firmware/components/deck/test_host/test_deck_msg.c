/*
 * Channel 5 payloads against the golden frames (docs/contracts/deck/fixtures/vectors.json through vectors.h): the
 * device decodes every host message (STATE_SET, PAGE, ACK) to what the vector says and encodes INPUT and PAGE byte for
 * byte (seq aside: EVT sequence numbers are the sender's counter); a host REQ of the retired method 1 through the real
 * link dispatcher gives exactly deck_layout_set_retired_err; dropped messages; dbg.deck_act parsing.
 */
#include <string.h>
#include "deck_test_util.h"
#include "m80_frame.h"
#include "vectors.h"

static m80_cbor_item_t body_of(const golden_vec_t *v)
{
    m80_cbor_item_t it = {NULL, 0};
    if (v && v->payload_len && !m80_cbor_parse(v->payload, v->payload_len, &it)) it.p = NULL;
    return it;
}

static bool parse(const char *cbor_hex_bytes, size_t n, m80_cbor_item_t *it)
{
    return m80_cbor_parse((const uint8_t *)cbor_hex_bytes, n, it);
}

static void test_state_set_vectors(void)
{
    deck_state_msg_t s;
    const golden_vec_t *v = golden_find("deck_state_set_on");
    CHECK(v && v->chan == DECK_CHAN && v->kind == M80_KIND_EVT && v->method == DECK_M_STATE_SET);
    CHECK(deck_msg_state_set(body_of(v), &s));
    CHECK_STR(s.button, "lights");
    CHECK_EQ_INT(s.keys, DECK_LIVE_ON);
    CHECK_EQ_INT(s.nulls, 0);
    CHECK(s.on);
    CHECK(deck_msg_state_set(body_of(golden_find("deck_state_set_off")), &s));
    CHECK(s.keys == DECK_LIVE_ON && !s.on);
    CHECK(deck_msg_state_set(body_of(golden_find("deck_state_set_full")), &s));
    CHECK_STR(s.button, "mute");
    CHECK_EQ_INT(s.keys, DECK_LIVE_LABEL | DECK_LIVE_ICON | DECK_LIVE_HUE | DECK_LIVE_BADGE | DECK_LIVE_PROGRESS);
    CHECK_EQ_INT(s.nulls, 0);
    CHECK_STR(s.label, "Muted");
    CHECK_STR(s.badge, "3");
    CHECK_EQ_INT(s.hue, 1);
    CHECK_EQ_INT(s.progress, 40);
    uint8_t play[32];
    dt_unhex("7a927512428dffa689789123a3e98c3c4ea02e18af8a3610b2e517a8607a5647", play, 32);
    CHECK_MEM(s.icon, 32, play, 32);
    CHECK(deck_msg_state_set(body_of(golden_find("deck_state_set_reset")), &s));
    CHECK_EQ_INT(s.keys, DECK_LIVE_LABEL | DECK_LIVE_ICON | DECK_LIVE_HUE | DECK_LIVE_BADGE | DECK_LIVE_PROGRESS);
    CHECK_EQ_INT(s.nulls, s.keys);
}

static void test_state_set_rules(void)
{
    deck_state_msg_t s;
    m80_cbor_item_t it;
    /* {"button": "a", "hue": 9, "progress": 250, "badge": "123456789", "label": 7, "icon": h'00'} */
    static const char m[] = "\xa6\x66" "button\x61" "a\x63" "hue\x09\x68" "progress\x18\xfa\x65" "badge\x69" "123456789"
                            "\x65" "label\x07\x64" "icon\x41\x00";
    CHECK(parse(m, sizeof m - 1, &it));
    CHECK(deck_msg_state_set(it, &s));
    CHECK_EQ_INT(s.hue, 0);            /* above 8: drawn as 0 */
    CHECK_EQ_INT(s.progress, 100);     /* above 100: 100 */
    CHECK_STR(s.badge, "12345678");    /* 8 bytes kept */
    CHECK_EQ_INT(s.keys, DECK_LIVE_HUE | DECK_LIVE_PROGRESS | DECK_LIVE_BADGE); /* wrong types: as absent */
    static const char noid[] = "\xa1\x62" "on\xf5";
    CHECK(parse(noid, sizeof noid - 1, &it));
    CHECK(!deck_msg_state_set(it, &s)); /* button missing: dropped */
    static const char badid[] = "\xa2\x66" "button\x63" "a b\x62" "on\xf5";
    CHECK(parse(badid, sizeof badid - 1, &it));
    CHECK(!deck_msg_state_set(it, &s)); /* id outside the rule: dropped */
    static const char arr[] = "\x81\x01";
    CHECK(parse(arr, sizeof arr - 1, &it));
    CHECK(!deck_msg_state_set(it, &s));
    m80_cbor_item_t none = {NULL, 0};
    CHECK(!deck_msg_state_set(none, &s)); /* an empty payload */
}

static void test_input_vectors_encode(void)
{
    struct { const char *name; deck_ev_t ev; uint32_t t, press; } cases[] = {
        {"deck_input_down", DECK_EV_DOWN, 1000, 12}, {"deck_input_long", DECK_EV_LONG, 1500, 12},
        {"deck_input_up", DECK_EV_UP, 1620, 12}, {"deck_input_cancel", DECK_EV_CANCEL, 1300, 13},
    };
    for (size_t i = 0; i < sizeof cases / sizeof cases[0]; i++) {
        const golden_vec_t *v = golden_find(cases[i].name);
        CHECK(v && v->method == DECK_M_INPUT && v->kind == M80_KIND_EVT);
        uint8_t buf[128];
        int n = deck_msg_input(buf, sizeof buf, "main", "term", cases[i].ev, cases[i].t, cases[i].press);
        CHECK_MEM(buf, n, v->payload, v->payload_len);
    }
    const golden_vec_t *v = golden_find("deck_page_dev");
    uint8_t buf[64];
    int n = deck_msg_page_encode(buf, sizeof buf, "media");
    CHECK(v && v->method == DECK_M_PAGE);
    CHECK_MEM(buf, n, v->payload, v->payload_len);
    char page[33];
    CHECK(deck_msg_page(body_of(golden_find("deck_page_host")), page));
    CHECK_STR(page, "main");
    CHECK(deck_msg_page(body_of(v), page)); /* the device's own PAGE decodes too */
    CHECK_STR(page, "media");
}

static void test_ack_vectors(void)
{
    deck_ack_msg_t a;
    CHECK(deck_msg_ack(body_of(golden_find("deck_ack_ok")), &a));
    CHECK(strcmp(a.button, "term") == 0 && a.press == 12 && a.ok && !a.running && !a.has_reason);
    CHECK(deck_msg_ack(body_of(golden_find("deck_ack_running")), &a));
    CHECK(strcmp(a.button, "deploy") == 0 && a.press == 14 && a.ok && a.running);
    CHECK(deck_msg_ack(body_of(golden_find("deck_ack_failed")), &a));
    CHECK(a.press == 14 && !a.ok && a.has_reason);
    CHECK_STR(a.reason, "exit code 1");
    CHECK(deck_msg_ack(body_of(golden_find("deck_ack_refused")), &a));
    CHECK(a.press == 15 && !a.ok);
    CHECK_STR(a.reason, "computer locked");
    CHECK(deck_msg_ack(body_of(golden_find("deck_ack_reason_cut")), &a));
    CHECK_EQ_INT(strlen(a.reason), 48);
    for (int i = 0; i < 24; i++) CHECK(memcmp(a.reason + 2 * i, "\xc3\xa9", 2) == 0);
    /* a longer reason is cut back to a character boundary; required keys */
    m80_cbor_item_t it;
    static char m[128];
    static const char head[] = "\xa4\x66" "button\x61" "a\x65" "press\x01\x62" "ok\xf4\x66" "reason\x78\x3c";
    size_t k = sizeof head - 1;
    memcpy(m, head, k);
    for (int i = 0; i < 30; i++) memcpy(m + k, "\xc3\xa9", 2), k += 2;
    CHECK(parse(m, k, &it));
    CHECK(deck_msg_ack(it, &a));
    CHECK_EQ_INT(strlen(a.reason), 48);
    static const char nopress[] = "\xa2\x66" "button\x61" "a\x62" "ok\xf5";
    CHECK(parse(nopress, sizeof nopress - 1, &it));
    CHECK(!deck_msg_ack(it, &a));
    static const char nook[] = "\xa2\x66" "button\x61" "a\x65" "press\x01";
    CHECK(parse(nook, sizeof nook - 1, &it));
    CHECK(!deck_msg_ack(it, &a));
}

/* ---- the channel through the real dispatcher ---- */

static struct { uint8_t out[16384]; size_t len; } wire;
static int wire_write(void *ctx, const uint8_t *d, size_t n)
{
    (void)ctx;
    if (n > sizeof wire.out - wire.len) return -1;
    memcpy(wire.out + wire.len, d, n);
    wire.len += n;
    return (int)n;
}
static uint32_t clock_ms;
static uint32_t fake_now(void) { return clock_ms; }
static const deck_chan_ctx_t CHAN_CTX = {.now_ms = fake_now};

static void feed(m80_link_t *l, uint8_t kind, uint16_t seq, uint16_t method, const uint8_t *p, size_t n)
{
    static uint8_t w[M80_MAX_WIRE];
    m80_hdr_t h = {1, DECK_CHAN, kind, seq, method};
    int len = m80_frame_encode(&h, p, n, M80_MAX_FRAME, w, sizeof w);
    m80_link_feed(l, w, (size_t)len);
}

static void test_retired_layout_set_err(void)
{
    static m80_link_t link;
    m80_link_port_t port = {.write = wire_write, .now_ms = fake_now};
    m80_link_init(&link, &port);
    m80_link_register(&link, DECK_CHAN, deck_chan_handler, (void *)&CHAN_CTX);
    const golden_vec_t *v = golden_find("deck_layout_set_retired_err");
    CHECK(v && v->kind == M80_KIND_ERR);
    wire.len = 0;
    feed(&link, M80_KIND_REQ, v->seq, DECK_M_LAYOUT_SET_RETIRED, NULL, 0);
    CHECK_MEM(wire.out, wire.len, v->wire, v->wire_len);
    for (uint16_t method = 2; method <= 6; method++) { /* any host REQ: ERR 1 "unknown method" */
        wire.len = 0;
        feed(&link, M80_KIND_REQ, v->seq, method, NULL, 0);
        CHECK(wire.len > 0);
        static uint8_t dec[M80_MAX_FRAME];
        m80_hdr_t h;
        const uint8_t *p;
        size_t pl;
        CHECK_EQ_INT(m80_frame_decode(wire.out, wire.len - 1, dec, sizeof dec, &h, &p, &pl), M80_OK);
        CHECK(h.kind == M80_KIND_ERR && h.method == method);
        CHECK_MEM(p, pl, v->payload, v->payload_len);
    }
}

static void test_evt_vectors_reach_the_core(void)
{
    static m80_link_t link;
    m80_link_port_t port = {.write = wire_write, .now_ms = fake_now};
    m80_link_init(&link, &port);
    m80_link_register(&link, DECK_CHAN, deck_chan_handler, (void *)&CHAN_CTX);
    dt_fresh();
    wire.len = 0;
    /* no layout: everything is ignored, nothing is answered */
    const golden_vec_t *v = golden_find("deck_state_set_on");
    feed(&link, M80_KIND_EVT, v->seq, v->method, v->payload, v->payload_len);
    CHECK_EQ_INT(wire.len, 0);
    CHECK_EQ_INT(deck_core_rev(), 0);
    /* an INPUT from a host and an unknown method: dropped */
    v = golden_find("deck_input_down");
    feed(&link, M80_KIND_EVT, v->seq, v->method, v->payload, v->payload_len);
    feed(&link, M80_KIND_EVT, 1, 99, NULL, 0);
    CHECK_EQ_INT(wire.len, 0);
    CHECK_EQ_INT(dt_rec.n_inputs + dt_rec.n_pages + dt_rec.n_toasts, 0);
}

static void test_act_parse(void)
{
    m80_cbor_item_t it;
    bool gc, has;
    profile_source_t src;
    char path[256];
    const char *bad = NULL;
    static const char cache[] = "\xa2\x66" "source\x65" "cache\x64" "path\x6a" "/deck.cbor";
    CHECK(parse(cache, sizeof cache - 1, &it));
    CHECK_EQ_INT(deck_act_parse(it, &gc, &src, path, sizeof path, &has, &bad), 0);
    CHECK(!gc && src == PROFILE_SOURCE_CACHE && has);
    CHECK_STR(path, "/deck.cbor");
    static const char sync_null[] = "\xa2\x66" "source\x64" "sync\x64" "path\xf6";
    CHECK(parse(sync_null, sizeof sync_null - 1, &it));
    CHECK_EQ_INT(deck_act_parse(it, &gc, &src, path, sizeof path, &has, &bad), 0);
    CHECK(src == PROFILE_SOURCE_SYNC && !has && path[0] == 0);
    static const char neutral[] = "\xa1\x66" "source\x67" "neutral";
    CHECK(parse(neutral, sizeof neutral - 1, &it));
    CHECK_EQ_INT(deck_act_parse(it, &gc, &src, path, sizeof path, &has, &bad), 0);
    CHECK(src == PROFILE_SOURCE_NEUTRAL && !has);
    static const char gc_true[] = "\xa1\x62" "gc\xf5";
    CHECK(parse(gc_true, sizeof gc_true - 1, &it));
    CHECK_EQ_INT(deck_act_parse(it, &gc, &src, path, sizeof path, &has, &bad), 0);
    CHECK(gc);
    struct { const char *m; size_t n; const char *key; } errs[] = {
        {"\xa1\x62" "gc\xf4", 5, "gc"},
        {"\xa1\x62" "gc\x01", 5, "gc"},
        {"\xa1\x66" "source\x64" "warm", 13, "source"},
        {"\xa0", 1, "source"},
        {"\x01", 1, "source"},
        {"\xa2\x66" "source\x65" "cache\x64" "path\x01", 20, "path"},
        {"\xa2\x66" "source\x65" "cache\x64" "path\x63" "a/b", 23, "path"},
        {"\xa2\x66" "source\x65" "cache\x64" "path\x65" "/../x", 25, "path"},
    };
    for (size_t i = 0; i < sizeof errs / sizeof errs[0]; i++) {
        CHECK(parse(errs[i].m, errs[i].n, &it));
        bad = NULL;
        CHECK_EQ_INT(deck_act_parse(it, &gc, &src, path, sizeof path, &has, &bad), M80_ERR_BAD_PAYLOAD);
        CHECK(bad != NULL);
        CHECK_STR(bad, errs[i].key);
    }
}

TT_SUITE(run_deck_msg_tests, 1000)
{
    RUN(test_state_set_vectors);
    RUN(test_state_set_rules);
    RUN(test_input_vectors_encode);
    RUN(test_ack_vectors);
    RUN(test_retired_layout_set_err);
    RUN(test_evt_vectors_reach_the_core);
    RUN(test_act_parse);
}
