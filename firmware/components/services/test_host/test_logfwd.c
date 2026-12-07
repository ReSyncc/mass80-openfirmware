/* Device log forwarding core (logfwd_core.h): parsing, the ring (wrap, overflow accounting), payloads against the
 * golden vectors, truncation, the budget, the level filter, retries, and producers on several threads. */
#define _POSIX_C_SOURCE 200809L
#include "tiny_test.h"
#include "vectors.h"
#include "logfwd_core.h"
#include "m80_cbor.h"
#include <pthread.h>
#include <stdarg.h>
#include <stdlib.h>

/* ------------------------------------------------------------------------------------------------- helpers */

static void capf(logfwd_t *f, const char *fmt, ...)
{
    va_list ap;
    va_start(ap, fmt);
    logfwd_capture(f, fmt, ap);
    va_end(ap);
}

static bool parse_str(const char *in, logfwd_line_t *l, char *buf, size_t cap)
{
    size_t n = strlen(in);
    if (n >= cap) n = cap - 1;
    memcpy(buf, in, n);
    buf[n] = 0;
    return logfwd_parse(buf, n, false, 0, l);
}

static bool slice_is(const char *s, size_t n, const char *want) { return n == strlen(want) && memcmp(s, want, n) == 0; }

typedef struct {
    int lvl;
    char tag[64], msg[256];
    long long ms;          /* -1: absent */
    bool trunc;
    long long dropped;     /* -1: absent */
} rx_t;

static bool decode(const uint8_t *p, size_t n, rx_t *o)
{
    memset(o, 0, sizeof *o);
    o->ms = o->dropped = -1;
    m80_cbor_item_t m, v;
    uint64_t u;
    if (!m80_cbor_parse(p, n, &m) || m80_cbor_type(m) != M80_CBOR_MAP) return false;
    if (!m80_cbor_map_get(m, "lvl", &v) || !m80_cbor_get_uint(v, &u)) return false;
    o->lvl = (int)u;
    if (!m80_cbor_map_get(m, "tag", &v) || !m80_cbor_get_text_buf(v, o->tag, sizeof o->tag)) return false;
    if (!m80_cbor_map_get(m, "msg", &v) || !m80_cbor_get_text_buf(v, o->msg, sizeof o->msg)) return false;
    if (m80_cbor_map_get(m, "ms", &v) && m80_cbor_get_uint(v, &u)) o->ms = (long long)u;
    if (m80_cbor_map_get(m, "dropped", &v) && m80_cbor_get_uint(v, &u)) o->dropped = (long long)u;
    if (m80_cbor_map_get(m, "trunc", &v)) m80_cbor_get_bool(v, &o->trunc);
    return true;
}

/* A fake transport: records payloads; can refuse (retry) or reject the next sends. */
#define REC_MAX 4096
typedef struct {
    rx_t rx[REC_MAX];
    size_t n, bytes;
    int retry_next, reject_next;
    bool bad;              /* a payload that did not decode or was too large */
} rec_t;

static int rec_send(void *ctx, const uint8_t *p, size_t n)
{
    rec_t *r = (rec_t *)ctx;
    if (r->retry_next > 0) {
        r->retry_next--;
        return LOGFWD_SEND_RETRY;
    }
    if (r->reject_next > 0) {
        r->reject_next--;
        return -1;
    }
    if (n > LOGFWD_PAYLOAD_MAX) r->bad = true;
    if (r->n < REC_MAX && !decode(p, n, &r->rx[r->n])) r->bad = true;
    r->n++;
    r->bytes += n;
    return 0;
}

static uint8_t g_ring[8192];
static logfwd_t g_f;
static rec_t g_rec;

/* Pump until idle, advancing a fake clock 100 ms per call. */
static uint32_t drain(logfwd_t *f, rec_t *r, uint32_t now)
{
    for (int i = 0; i < 100000; i++) {
        if (logfwd_pump(f, now, rec_send, r) == LOGFWD_PUMP_IDLE) return now;
        now += 100;
    }
    return now;
}

/* ------------------------------------------------------------------------------------------------- parsing */

static void test_format_level(void)
{
    CHECK_EQ_INT(logfwd_format_level("E (%lu) %s: x\n"), 1);
    CHECK_EQ_INT(logfwd_format_level("W (%lu) %s: x\n"), 2);
    CHECK_EQ_INT(logfwd_format_level("I (%lu) %s: x\n"), 3);
    CHECK_EQ_INT(logfwd_format_level("D (%lu) %s: x\n"), 4);
    CHECK_EQ_INT(logfwd_format_level("V (%lu) %s: x\n"), 5);
    CHECK_EQ_INT(logfwd_format_level("\033[0;31mE (%lu) %s: x\033[0m\n"), 1);
    CHECK_EQ_INT(logfwd_format_level("hello %d"), 0);
    CHECK_EQ_INT(logfwd_format_level(""), 0);
    CHECK_EQ_INT(logfwd_format_level("I"), 0);
    CHECK_EQ_INT(logfwd_format_level("X (%lu)"), 0);
    CHECK_EQ_INT(logfwd_format_level(NULL), 0);
}

static void test_parse_esp_log_lines(void)
{
    char b[300];
    logfwd_line_t l;
    CHECK(parse_str("I (1234) safemode: boot confirmed (30 s healthy)\n", &l, b, sizeof b));
    CHECK_EQ_INT(l.lvl, 3);
    CHECK(l.has_ms);
    CHECK_EQ_INT(l.ms, 1234);
    CHECK(slice_is(l.tag, l.tag_len, "safemode"));
    CHECK(slice_is(l.msg, l.msg_len, "boot confirmed (30 s healthy)"));
    CHECK(!l.trunc);
    /* colours, a tag with dots, ": " inside the message */
    CHECK(parse_str("\033[0;33mW (5) m80.usb: host: opened port\033[0m\n", &l, b, sizeof b));
    CHECK_EQ_INT(l.lvl, 2);
    CHECK_EQ_INT(l.ms, 5);
    CHECK(slice_is(l.tag, l.tag_len, "m80.usb"));
    CHECK(slice_is(l.msg, l.msg_len, "host: opened port"));
    /* \r\n and the reset before the newline in either order */
    CHECK(parse_str("E (7) t: x\r\n", &l, b, sizeof b));
    CHECK(slice_is(l.msg, l.msg_len, "x") && l.lvl == 1);
    /* empty message after a prefix: still a line */
    CHECK(parse_str("I (1) t: \n", &l, b, sizeof b));
    CHECK_EQ_INT(l.msg_len, 0);
    /* no prefix: the whole text, no tag, no timestamp, the format's level (else info) */
    CHECK(parse_str("raw text without prefix\n", &l, b, sizeof b));
    CHECK_EQ_INT(l.lvl, 3);
    CHECK(!l.has_ms && l.tag_len == 0);
    CHECK(slice_is(l.msg, l.msg_len, "raw text without prefix"));
    strcpy(b, "partial");
    CHECK(logfwd_parse(b, strlen(b), false, 2, &l));
    CHECK_EQ_INT(l.lvl, 2);
    /* nothing to forward */
    CHECK(!parse_str("\n", &l, b, sizeof b));
    CHECK(!parse_str("\033[0m\n", &l, b, sizeof b));
    CHECK(!parse_str("", &l, b, sizeof b));
    /* a timestamp that does not fit 32 bits saturates */
    CHECK(parse_str("I (99999999999) t: m\n", &l, b, sizeof b));
    CHECK_EQ_INT(l.ms, 0xFFFFFFFFu);
    /* malformed prefixes are text */
    CHECK(parse_str("I (12 t: m\n", &l, b, sizeof b));
    CHECK(!l.has_ms && slice_is(l.msg, l.msg_len, "I (12 t: m"));
    CHECK(parse_str("I () t: m\n", &l, b, sizeof b));
    CHECK(!l.has_ms);
}

static void test_parse_sanitizes_to_utf8(void)
{
    char b[300];
    logfwd_line_t l;
    /* invalid bytes, a lone continuation byte, a surrogate, an overlong form, controls, an embedded newline */
    CHECK(parse_str("I (1) t\x01g: a\xff" "b\xc3(c\xed\xa0\x80" "d\xc0\xaf" "e\x1b\x7f\tf\ng\n", &l, b, sizeof b));
    CHECK(slice_is(l.tag, l.tag_len, "t?g"));
    CHECK(slice_is(l.msg, l.msg_len, "a?b?(c???d??e??\tf g"));
    /* valid multi-byte text is kept */
    CHECK(parse_str("I (1) t: \xc3\xa9t\xc3\xa9 \xe2\x82\xac \xf0\x9f\x99\x82\n", &l, b, sizeof b));
    CHECK(slice_is(l.msg, l.msg_len, "\xc3\xa9t\xc3\xa9 \xe2\x82\xac \xf0\x9f\x99\x82"));
    /* a truncated sequence at the very end */
    CHECK(parse_str("I (1) t: ab\xe2\x82", &l, b, sizeof b));
    CHECK(slice_is(l.msg, l.msg_len, "ab??"));
}

static void test_parse_truncation(void)
{
    char in[400], b[400];
    logfwd_line_t l;
    /* a long tag is cut at LOGFWD_TAG_MAX, silently */
    snprintf(in, sizeof in, "I (1) %s: m\n", "abcdefghijklmnopqrstuvwxyz0123456789");
    CHECK(parse_str(in, &l, b, sizeof b));
    CHECK(slice_is(l.tag, l.tag_len, "abcdefghijklmnopqrstuvwx"));
    CHECK(!l.trunc);
    /* exactly LOGFWD_MSG_MAX: kept whole */
    char m[300];
    memset(m, 'x', LOGFWD_MSG_MAX);
    m[LOGFWD_MSG_MAX] = 0;
    snprintf(in, sizeof in, "W (1234) flood: %s\n", m);
    CHECK(parse_str(in, &l, b, sizeof b));
    CHECK_EQ_INT(l.msg_len, LOGFWD_MSG_MAX);
    CHECK(!l.trunc);
    /* one more: cut to 177 bytes + "..." -- the golden vector log_line_trunc */
    m[LOGFWD_MSG_MAX] = 'x';
    m[LOGFWD_MSG_MAX + 1] = 0;
    snprintf(in, sizeof in, "W (1234) flood: %s\n", m);
    CHECK(parse_str(in, &l, b, sizeof b));
    CHECK(l.trunc);
    CHECK_EQ_INT(l.msg_len, LOGFWD_MSG_MAX);
    CHECK(memcmp(l.msg + LOGFWD_MSG_MAX - 3, "...", 3) == 0);
    uint8_t p[LOGFWD_PAYLOAD_MAX];
    const golden_vec_t *v = golden_find("log_line_trunc");
    CHECK(v != NULL);
    int n = logfwd_encode_line(&l, p, sizeof p);
    CHECK_MEM(p, n, v->payload, v->payload_len);
    /* the cut never splits a multi-byte character: 176 x then a 3-byte euro sign spanning the cut point */
    memset(m, 'x', 176);
    strcpy(m + 176, "\xe2\x82\xac\xe2\x82\xac\xe2\x82\xac");
    snprintf(in, sizeof in, "I (1) t: %s\n", m);
    CHECK(parse_str(in, &l, b, sizeof b));
    CHECK(l.trunc);
    CHECK_EQ_INT(l.msg_len, 176 + 3);
    CHECK(memcmp(l.msg + 176, "...", 3) == 0);
    /* the formatter already cut the line (no newline left): marked, the end replaced by "..." */
    strcpy(b, "I (1) t: short but cut");
    CHECK(logfwd_parse(b, strlen(b), true, 0, &l));
    CHECK(l.trunc);
    CHECK(slice_is(l.msg, l.msg_len, "short but ..."));
}

/* ------------------------------------------------------------------------------------------------- payloads */

static void test_payloads_match_golden_vectors(void)
{
    uint8_t p[LOGFWD_PAYLOAD_MAX];
    /* the original vector: no optional keys */
    logfwd_line_t l = { .lvl = 3, .tag = "main", .tag_len = 4, .msg = "hello", .msg_len = 5 };
    const golden_vec_t *v = golden_find("log_evt");
    CHECK(v != NULL);
    int n = logfwd_encode_line(&l, p, sizeof p);
    CHECK_MEM(p, n, v->payload, v->payload_len);
    /* with the timestamp */
    char b[200];
    CHECK(parse_str("I (30012) safemode: boot confirmed (30 s healthy: UI and link tasks alive)\n", &l, b, sizeof b));
    v = golden_find("log_line_ms");
    CHECK(v != NULL);
    n = logfwd_encode_line(&l, p, sizeof p);
    CHECK_MEM(p, n, v->payload, v->payload_len);
    /* the drop marker */
    v = golden_find("log_dropped");
    CHECK(v != NULL);
    n = logfwd_encode_dropped(37, p, sizeof p);
    CHECK_MEM(p, n, v->payload, v->payload_len);
    rx_t r;
    n = logfwd_encode_dropped(1, p, sizeof p);
    CHECK(n > 0 && decode(p, (size_t)n, &r));
    CHECK_STR(r.msg, "1 log line dropped here");
    CHECK_EQ_INT(r.dropped, 1);
    /* the largest possible line fits a minimum-size frame */
    char tag[LOGFWD_TAG_MAX], msg[LOGFWD_MSG_MAX];
    memset(tag, 't', sizeof tag);
    memset(msg, 'm', sizeof msg);
    logfwd_line_t big = { .lvl = 5, .has_ms = true, .ms = 0xFFFFFFFFu, .trunc = true, .tag = tag,
                          .tag_len = LOGFWD_TAG_MAX, .msg = msg, .msg_len = LOGFWD_MSG_MAX };
    n = logfwd_encode_line(&big, p, sizeof p);
    CHECK(n > 0 && n <= LOGFWD_PAYLOAD_MAX);
    n = logfwd_encode_dropped(0xFFFFFFFFu, p, sizeof p);
    CHECK(n > 0 && n <= LOGFWD_PAYLOAD_MAX);
}

/* ------------------------------------------------------------------------------------------------------- ring */

static void test_ring_wraps_and_keeps_content(void)
{
    uint8_t buf[97];                       /* not a multiple of anything: entries straddle the end all the time */
    logfwd_ring_t r;
    logfwd_ring_init(&r, buf, sizeof buf);
    logfwd_entry_t e;
    CHECK(!logfwd_ring_pop(&r, &e));
    unsigned seed = 7;
    for (int i = 0; i < 2000; i++) {
        char msg[40];
        const int len = (int)(tt_rand(&seed) % 30);
        for (int k = 0; k < len; k++) msg[k] = (char)('a' + (i + k) % 26);
        logfwd_line_t l = { .lvl = (uint8_t)(1 + i % 5), .has_ms = (i & 1) != 0, .ms = (uint32_t)i * 7u,
                            .trunc = (i % 3) == 0, .tag = "tg", .tag_len = (uint8_t)(i % 3), .msg = msg,
                            .msg_len = (uint16_t)len };
        CHECK(logfwd_ring_push(&r, &l));
        CHECK_EQ_INT(r.lines, 1);
        CHECK(logfwd_ring_pop(&r, &e));
        CHECK_EQ_INT(e.line.lvl, l.lvl);
        CHECK_EQ_INT(e.line.has_ms, l.has_ms);
        CHECK_EQ_INT(e.line.ms, l.ms);
        CHECK_EQ_INT(e.line.trunc, l.trunc);
        CHECK(slice_is(e.line.tag, e.line.tag_len, i % 3 == 0 ? "" : i % 3 == 1 ? "t" : "tg"));
        CHECK_MEM(e.line.msg, e.line.msg_len, msg, len);
        CHECK_EQ_INT(e.dropped_before, 0);
        CHECK_EQ_INT(r.used, 0);
    }
    CHECK(r.high_water <= sizeof buf);
}

static void test_ring_overflow_is_counted_and_reported_in_place(void)
{
    uint8_t buf[200];
    logfwd_ring_t r;
    logfwd_ring_init(&r, buf, sizeof buf);
    logfwd_line_t l = { .lvl = 3, .tag = "t", .tag_len = 1, .msg = "0123456789012345678901234567890123", .msg_len = 34 };
    int stored = 0;
    while (logfwd_ring_push(&r, &l)) stored++;       /* 51 bytes each: 3 fit */
    CHECK_EQ_INT(stored, 3);
    CHECK_EQ_INT(r.pending_drop, 1);
    CHECK(!logfwd_ring_push(&r, &l));
    logfwd_ring_drop(&r);                            /* lost before the ring (busy / interrupt) */
    CHECK_EQ_INT(r.pending_drop, 3);
    CHECK_EQ_INT(logfwd_ring_take_drops(&r), 0);     /* not empty: the next stored line carries them */
    logfwd_entry_t e;
    CHECK(logfwd_ring_pop(&r, &e));
    CHECK_EQ_INT(e.dropped_before, 0);
    l.msg = "after";
    l.msg_len = 5;
    CHECK(logfwd_ring_push(&r, &l));                 /* room again: this one carries the 3 lost lines */
    CHECK_EQ_INT(r.pending_drop, 0);
    CHECK(logfwd_ring_pop(&r, &e) && e.dropped_before == 0);
    CHECK(logfwd_ring_pop(&r, &e) && e.dropped_before == 0);
    CHECK(logfwd_ring_pop(&r, &e));
    CHECK_EQ_INT(e.dropped_before, 3);
    CHECK(slice_is(e.line.msg, e.line.msg_len, "after"));
    /* drops with nothing stored after them: taken on their own once the ring is empty */
    logfwd_ring_drop(&r);
    logfwd_ring_drop(&r);
    CHECK(!logfwd_ring_pop(&r, &e));
    CHECK_EQ_INT(logfwd_ring_take_drops(&r), 2);
    CHECK_EQ_INT(logfwd_ring_take_drops(&r), 0);
    /* a line larger than the whole ring is a drop, never a partial entry */
    uint8_t tiny[20];
    logfwd_ring_init(&r, tiny, sizeof tiny);
    CHECK(!logfwd_ring_push(&r, &l) && r.used == 0 && r.pending_drop == 1);
}

/* ------------------------------------------------------------------------------------------------ forwarder */

static void reset(unsigned cap)
{
    logfwd_init(&g_f, g_ring, cap, NULL, NULL, NULL);
    memset(&g_rec, 0, sizeof g_rec);
}

static void test_capture_and_pump_in_order(void)
{
    reset(sizeof g_ring);
    capf(&g_f, "I (%lu) %s: hello %d\n", 10ul, "main", 1);
    capf(&g_f, "W (%lu) %s: warn %s\n", 11ul, "svc", "x");
    capf(&g_f, "E (%lu) %s: error\n", 12ul, "board");
    capf(&g_f, "D (%lu) %s: debug is above the default level\n", 13ul, "board");
    capf(&g_f, "plain %s\n", "text");
    CHECK_EQ_INT(g_f.c.captured, 4);
    CHECK_EQ_INT(g_f.c.filtered, 1);
    CHECK_EQ_INT(logfwd_pump(&g_f, 0, rec_send, &g_rec), LOGFWD_PUMP_IDLE);
    CHECK(!g_rec.bad);
    CHECK_EQ_INT(g_rec.n, 4);
    CHECK_STR(g_rec.rx[0].tag, "main");
    CHECK_STR(g_rec.rx[0].msg, "hello 1");
    CHECK_EQ_INT(g_rec.rx[0].lvl, 3);
    CHECK_EQ_INT(g_rec.rx[0].ms, 10);
    CHECK_EQ_INT(g_rec.rx[1].lvl, 2);
    CHECK_EQ_INT(g_rec.rx[2].lvl, 1);
    CHECK_STR(g_rec.rx[3].msg, "plain text");
    CHECK_STR(g_rec.rx[3].tag, "");
    CHECK_EQ_INT(g_rec.rx[3].ms, -1);
    CHECK_EQ_INT(g_f.c.sent, 4);
    logfwd_stats_t st;
    logfwd_stats(&g_f, &st);
    CHECK_EQ_INT(st.pending, 0);
    CHECK_EQ_INT(st.used, 0);
    CHECK_EQ_INT(st.size, sizeof g_ring);
    CHECK_EQ_INT(st.level, 3);
}

static void test_budget_limits_bytes_and_lines(void)
{
    reset(sizeof g_ring);
    for (int i = 0; i < 60; i++)                     /* ~100-byte payloads: ~6 KB queued */
        capf(&g_f, "I (%lu) %s: line %03d %s\n", (unsigned long)i, "flood", i,
             "the quick brown fox jumps over the lazy dog, again and again and again");
    CHECK_EQ_INT(g_f.c.captured, 60);
    /* first call: a full burst, but never more than LOGFWD_LINES_PER_PUMP frames */
    CHECK_EQ_INT(logfwd_pump(&g_f, 1000, rec_send, &g_rec), LOGFWD_PUMP_MORE);
    CHECK_EQ_INT(g_rec.n, LOGFWD_LINES_PER_PUMP);
    /* afterwards: at most RATE bytes per second on top of the burst, at every point in time */
    uint32_t now = 1000;
    while (logfwd_pump(&g_f, now += 100, rec_send, &g_rec) != LOGFWD_PUMP_IDLE) {
        CHECK(g_rec.bytes <= LOGFWD_BURST_BYTES + (size_t)(now - 1000) * LOGFWD_RATE_BPS / 1000);
        CHECK(now < 100000);
    }
    CHECK_EQ_INT(g_rec.n, 60);
    CHECK(!g_rec.bad);
    for (int i = 0; i < 60; i++) CHECK_EQ_INT(g_rec.rx[i].ms, i);     /* oldest first */
    /* a long quiet period refills the burst, not more */
    size_t before = g_rec.bytes;
    for (int i = 0; i < 60; i++) capf(&g_f, "I (%lu) %s: %0100d\n", 1ul, "t", 0);
    now += 3600000;
    for (int i = 0; i < 20; i++) logfwd_pump(&g_f, now, rec_send, &g_rec);
    CHECK(g_rec.bytes - before <= LOGFWD_BURST_BYTES);
    CHECK(g_rec.bytes - before > LOGFWD_BURST_BYTES - 200);
}

static void test_overflow_marker_accounting(void)
{
    reset(1024);
    for (int i = 0; i < 200; i++) capf(&g_f, "I (%lu) %s: spam %d\n", (unsigned long)i, "spam", i);
    CHECK(g_f.c.dropped > 0);
    CHECK_EQ_INT(g_f.c.captured + g_f.c.dropped, 200);
    drain(&g_f, &g_rec, 0);
    /* in-place marker after the stored head; nothing stored after the drops -> a trailing marker */
    long long marked = 0;
    size_t lines = 0;
    for (size_t i = 0; i < g_rec.n; i++) {
        if (g_rec.rx[i].dropped >= 0) {
            marked += g_rec.rx[i].dropped;
            CHECK_STR(g_rec.rx[i].tag, "logfwd");
            CHECK_EQ_INT(g_rec.rx[i].lvl, 2);
        } else {
            lines++;
        }
    }
    CHECK_EQ_INT(marked, g_f.c.dropped);
    CHECK_EQ_INT(lines, g_f.c.captured);
    CHECK_EQ_INT(g_f.c.markers, 1);
    CHECK(g_rec.rx[g_rec.n - 1].dropped > 0);
    /* drops between stored lines: the marker sits exactly at the gap */
    reset(1024);
    for (int i = 0; i < 200; i++) capf(&g_f, "I (%lu) %s: spam %d\n", (unsigned long)i, "spam", i);
    logfwd_pump(&g_f, 0, rec_send, &g_rec);                                  /* make some room */
    capf(&g_f, "I (%lu) %s: after the gap\n", 999ul, "t");
    drain(&g_f, &g_rec, 0);
    size_t gap = 0;
    while (gap < g_rec.n && g_rec.rx[gap].dropped < 0) gap++;
    CHECK(gap < g_rec.n);
    CHECK_EQ_INT(g_rec.rx[gap].dropped, g_f.c.dropped);
    CHECK_STR(g_rec.rx[gap + 1].msg, "after the gap");
    CHECK_EQ_INT(gap + 2, g_rec.n);
}

static void test_level_filter(void)
{
    reset(sizeof g_ring);
    logfwd_set_level(&g_f, 2);
    CHECK_EQ_INT(logfwd_level(&g_f), 2);
    capf(&g_f, "I (%lu) %s: info\n", 1ul, "t");
    capf(&g_f, "W (%lu) %s: warn\n", 2ul, "t");
    capf(&g_f, "E (%lu) %s: error\n", 3ul, "t");
    CHECK_EQ_INT(g_f.c.filtered, 1);
    CHECK_EQ_INT(g_f.c.captured, 2);
    /* raised after storing: applied when sending */
    logfwd_set_level(&g_f, 1);
    drain(&g_f, &g_rec, 0);
    CHECK_EQ_INT(g_rec.n, 1);
    CHECK_STR(g_rec.rx[0].msg, "error");
    CHECK_EQ_INT(g_f.c.filtered, 2);
    /* 0: nothing captured, nothing sent (stored lines wait) */
    logfwd_set_level(&g_f, 3);
    capf(&g_f, "I (%lu) %s: kept\n", 4ul, "t");
    logfwd_set_level(&g_f, 0);
    capf(&g_f, "E (%lu) %s: not captured\n", 5ul, "t");
    CHECK_EQ_INT(g_f.c.captured, 3);
    CHECK_EQ_INT(logfwd_pump(&g_f, 0, rec_send, &g_rec), LOGFWD_PUMP_IDLE);
    CHECK_EQ_INT(g_rec.n, 1);
    logfwd_set_level(&g_f, 9);                       /* clamped */
    CHECK_EQ_INT(logfwd_level(&g_f), 5);
    drain(&g_f, &g_rec, 0);
    CHECK_EQ_INT(g_rec.n, 2);
    CHECK_STR(g_rec.rx[1].msg, "kept");
}

static void test_transport_refusal_keeps_the_line(void)
{
    reset(sizeof g_ring);
    capf(&g_f, "I (%lu) %s: one\n", 1ul, "t");
    capf(&g_f, "I (%lu) %s: two\n", 2ul, "t");
    capf(&g_f, "I (%lu) %s: three\n", 3ul, "t");
    g_rec.retry_next = 1;
    CHECK_EQ_INT(logfwd_pump(&g_f, 0, rec_send, &g_rec), LOGFWD_PUMP_BLOCKED);
    CHECK_EQ_INT(g_rec.n, 0);
    CHECK_EQ_INT(g_f.c.retries, 1);
    logfwd_stats_t st;
    logfwd_stats(&g_f, &st);
    CHECK_EQ_INT(st.pending, 3);                     /* two in the ring + the held one */
    /* a rejected payload (not a transport problem) is lost and counted, the rest goes on */
    g_rec.reject_next = 1;
    CHECK_EQ_INT(logfwd_pump(&g_f, 100, rec_send, &g_rec), LOGFWD_PUMP_IDLE);
    CHECK_EQ_INT(g_rec.n, 2);
    CHECK_STR(g_rec.rx[0].msg, "two");
    CHECK_STR(g_rec.rx[1].msg, "three");
    CHECK_EQ_INT(g_f.c.dropped, 1);
    /* a held drop marker survives a refusal too */
    reset(sizeof g_ring);
    logfwd_note_isr(&g_f);
    g_rec.retry_next = 1;
    CHECK_EQ_INT(logfwd_pump(&g_f, 0, rec_send, &g_rec), LOGFWD_PUMP_BLOCKED);
    CHECK_EQ_INT(logfwd_pump(&g_f, 100, rec_send, &g_rec), LOGFWD_PUMP_IDLE);
    CHECK_EQ_INT(g_rec.n, 1);
    CHECK_EQ_INT(g_rec.rx[0].dropped, 1);
}

static void test_interrupt_and_suppressed_lines(void)
{
    reset(sizeof g_ring);
    capf(&g_f, "I (%lu) %s: before\n", 1ul, "t");
    logfwd_note_isr(&g_f);                           /* a line logged from an interrupt: counted, never formatted, */
    logfwd_note_suppressed(&g_f);                    /* no lock; the sending task's own line: not a loss */
    capf(&g_f, "I (%lu) %s: after\n", 2ul, "t");
    CHECK_EQ_INT(g_f.ring.pending_drop, 0);          /* the interrupt path did not touch the ring */
    drain(&g_f, &g_rec, 0);
    CHECK_EQ_INT(g_rec.n, 3);
    CHECK_EQ_INT(g_rec.rx[0].dropped, 1);            /* reported with the next send: its place is unknown */
    CHECK_STR(g_rec.rx[1].msg, "before");
    CHECK_STR(g_rec.rx[2].msg, "after");
    CHECK_EQ_INT(g_f.c.isr, 1);
    CHECK_EQ_INT(g_f.c.dropped, 1);
    CHECK_EQ_INT(g_f.c.suppressed, 1);
}

static void test_long_formatted_line_is_cut_safely(void)
{
    reset(sizeof g_ring);
    char big[1000];
    memset(big, 'z', sizeof big - 1);
    big[sizeof big - 1] = 0;
    capf(&g_f, "I (%lu) %s: %s\n", 1ul, "t", big);
    drain(&g_f, &g_rec, 0);
    CHECK_EQ_INT(g_rec.n, 1);
    CHECK(g_rec.rx[0].trunc);
    CHECK_EQ_INT(strlen(g_rec.rx[0].msg), LOGFWD_MSG_MAX);
    CHECK(!g_rec.bad);
}

/* ------------------------------------------------------------------------------------------- several threads */

static pthread_mutex_t g_mu = PTHREAD_MUTEX_INITIALIZER;
static void mu_lock(void *c) { (void)c; pthread_mutex_lock(&g_mu); }
static void mu_unlock(void *c) { (void)c; pthread_mutex_unlock(&g_mu); }

#define PRODUCERS 6                                  /* more than LOGFWD_SCRATCH_SLOTS: "busy" drops can happen */
#define PER_PRODUCER 3000

static int g_finished;

static void *producer(void *arg)
{
    const int id = (int)(size_t)arg;
    for (int i = 0; i < PER_PRODUCER; i++)
        capf(&g_f, "I (%lu) p%d: seq %d %s\n", (unsigned long)i, id, i, i % 7 ? "" : "with a longer tail .........");
    __atomic_fetch_add(&g_finished, 1, __ATOMIC_SEQ_CST);
    return NULL;
}

static void test_concurrent_producers(void)
{
    static uint8_t ring[2048];
    logfwd_init(&g_f, ring, sizeof ring, mu_lock, mu_unlock, NULL);
    g_finished = 0;
    memset(&g_rec, 0, sizeof g_rec);
    static rec_t rec;                                /* unbounded consumer view: last seq per producer */
    memset(&rec, 0, sizeof rec);
    pthread_t th[PRODUCERS];
    for (int i = 0; i < PRODUCERS; i++) CHECK(pthread_create(&th[i], NULL, producer, (void *)(size_t)i) == 0);
    int last[PRODUCERS];
    for (int i = 0; i < PRODUCERS; i++) last[i] = -1;
    long long lines = 0, marked = 0;
    bool order_ok = true, bad = false;
    uint32_t now = 0;
    /* consume while they produce: every LINE well-formed, each producer's lines in order */
    for (int round = 0; round < 1000000; round++) {
        const bool all_done = __atomic_load_n(&g_finished, __ATOMIC_SEQ_CST) == PRODUCERS;
        rec.n = 0;
        now += 1000;                                 /* a full burst every round */
        const logfwd_pump_t pr = logfwd_pump(&g_f, now, rec_send, &rec);
        bad |= rec.bad;
        for (size_t k = 0; k < rec.n && k < REC_MAX; k++) {
            const rx_t *x = &rec.rx[k];
            if (x->dropped >= 0) {
                marked += x->dropped;
                continue;
            }
            int p = -1, s = -1;
            if (sscanf(x->tag, "p%d", &p) != 1 || sscanf(x->msg, "seq %d", &s) != 1 || p < 0 || p >= PRODUCERS ||
                x->ms != s) {
                bad = true;
                continue;
            }
            if (s <= last[p]) order_ok = false;
            last[p] = s;
            lines++;
        }
        if (all_done && pr == LOGFWD_PUMP_IDLE) break;
    }
    for (int i = 0; i < PRODUCERS; i++) pthread_join(th[i], NULL);
    CHECK(!bad);
    CHECK(order_ok);
    CHECK_EQ_INT(g_f.c.captured + g_f.c.dropped, PRODUCERS * PER_PRODUCER);
    CHECK_EQ_INT(lines, g_f.c.captured);
    CHECK_EQ_INT(marked, g_f.c.dropped);
    CHECK_EQ_INT(g_f.scratch_busy, 0);
    logfwd_stats_t st;
    logfwd_stats(&g_f, &st);
    CHECK_EQ_INT(st.pending, 0);
    CHECK_EQ_INT(st.used, 0);
}

TT_SUITE(run_logfwd_tests, 1000)
{
    RUN(test_format_level);
    RUN(test_parse_esp_log_lines);
    RUN(test_parse_sanitizes_to_utf8);
    RUN(test_parse_truncation);
    RUN(test_payloads_match_golden_vectors);
    RUN(test_ring_wraps_and_keeps_content);
    RUN(test_ring_overflow_is_counted_and_reported_in_place);
    RUN(test_capture_and_pump_in_order);
    RUN(test_budget_limits_bytes_and_lines);
    RUN(test_overflow_marker_accounting);
    RUN(test_level_filter);
    RUN(test_transport_refusal_keeps_the_line);
    RUN(test_interrupt_and_suppressed_lines);
    RUN(test_long_formatted_line_is_cut_safely);
    RUN(test_concurrent_producers);
}
