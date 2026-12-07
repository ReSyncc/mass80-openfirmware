/* CRC, COBS, frame codec and stream deframer, including every golden vector and robustness/fuzz cases. */
#include <stdlib.h>
#include "tiny_test.h"
#include "vectors.h"
#include "m80_crc16.h"
#include "m80_cobs.h"
#include "m80_frame.h"

static void test_crc16_check_value(void)
{
    CHECK_EQ_INT(m80_crc16((const uint8_t *)"123456789", 9), 0x29B1);
    CHECK_EQ_INT(m80_crc16(NULL, 0), 0xFFFF);
    /* incremental == one-shot */
    const uint8_t *s = (const uint8_t *)"123456789";
    CHECK_EQ_INT(m80_crc16_update(m80_crc16_update(M80_CRC16_INIT, s, 4), s + 4, 5), 0x29B1);
}

static void test_cobs_known(void)
{
    uint8_t out[600], dec[600];
    CHECK_EQ_INT(m80_cobs_encode(NULL, 0, out, sizeof out), 1);
    CHECK_EQ_INT(out[0], 0x01);
    const uint8_t z[] = { 0 };
    CHECK_EQ_INT(m80_cobs_encode(z, 1, out, sizeof out), 2);
    CHECK(out[0] == 1 && out[1] == 1);
    const uint8_t a[] = { 0x11, 0x22, 0x00, 0x33 };
    const uint8_t a_enc[] = { 0x03, 0x11, 0x22, 0x02, 0x33 };
    size_t n = m80_cobs_encode(a, sizeof a, out, sizeof out);
    CHECK_MEM(out, n, a_enc, sizeof a_enc);
    /* exactly 254 non-zero bytes: full block plus a trailing 0x01 block (matches tools/m80link.py) */
    uint8_t run[254];
    memset(run, 0x5A, sizeof run);
    n = m80_cobs_encode(run, sizeof run, out, sizeof out);
    CHECK_EQ_INT(n, 256);
    CHECK(out[0] == 0xFF && out[255] == 0x01);
    int d = m80_cobs_decode(out, n, dec, sizeof dec);
    CHECK_MEM(dec, d, run, sizeof run);
}

static void test_cobs_roundtrip_random(void)
{
    unsigned seed = 0x1234567u;
    uint8_t in[1200], enc[M80_COBS_MAX_ENCODED(1200)], dec[1200];
    for (int iter = 0; iter < 3000; iter++) {
        size_t n = tt_rand(&seed) % sizeof in;
        int zero_bias = (int)(tt_rand(&seed) % 4);
        for (size_t i = 0; i < n; i++) {
            unsigned r = tt_rand(&seed);
            in[i] = (zero_bias == 0 || (r & 7) != 0) ? (uint8_t)(r >> 8) : 0;
            if (zero_bias == 3) in[i] |= 1; /* long zero-free runs */
        }
        size_t e = m80_cobs_encode(in, n, enc, sizeof enc);
        CHECK(e > 0 && e <= M80_COBS_MAX_ENCODED(n));
        CHECK(memchr(enc, 0, e) == NULL);
        int d = m80_cobs_decode(enc, e, dec, sizeof dec);
        CHECK_MEM(dec, d, in, n);
    }
}

static void test_cobs_overflow_and_malformed(void)
{
    uint8_t in[300], out[300];
    memset(in, 7, sizeof in);
    CHECK_EQ_INT(m80_cobs_encode(in, sizeof in, out, 100), 0);           /* output too small */
    const uint8_t bad_zero[] = { 0x02, 0x11, 0x00 };
    CHECK_EQ_INT(m80_cobs_decode(bad_zero, sizeof bad_zero, out, sizeof out), -1);
    const uint8_t bad_run[] = { 0x05, 0x11, 0x22 };                      /* block past the end */
    CHECK_EQ_INT(m80_cobs_decode(bad_run, sizeof bad_run, out, sizeof out), -1);
    const uint8_t ok[] = { 0x03, 0x11, 0x22, 0x02, 0x33 };
    CHECK_EQ_INT(m80_cobs_decode(ok, sizeof ok, out, 3), -1);            /* decoded does not fit */
    CHECK_EQ_INT(m80_cobs_decode(ok, sizeof ok, out, 4), 4);
}

static void test_golden_encode_exact(void)
{
    uint8_t wire[M80_MAX_WIRE];
    for (int i = 0; i < GOLDEN_COUNT; i++) {
        const golden_vec_t *v = &GOLDEN[i];
        tt_current = v->name;
        m80_hdr_t h = { M80_PROTO_VER, v->chan, v->kind, v->seq, v->method };
        int n = m80_frame_encode(&h, v->payload, v->payload_len, M80_MAX_FRAME, wire, sizeof wire);
        CHECK(n > 0);
        CHECK_MEM(wire, n, v->wire, v->wire_len);
    }
    tt_current = "test_golden_encode_exact";
}

static void test_golden_decode(void)
{
    uint8_t buf[M80_MAX_FRAME];
    for (int i = 0; i < GOLDEN_COUNT; i++) {
        const golden_vec_t *v = &GOLDEN[i];
        tt_current = v->name;
        m80_hdr_t h;
        const uint8_t *p;
        size_t pl;
        CHECK(v->wire[v->wire_len - 1] == 0);
        CHECK_EQ_INT(m80_frame_decode(v->wire, v->wire_len - 1, buf, sizeof buf, &h, &p, &pl), M80_OK);
        CHECK_EQ_INT(h.ver, 1);
        CHECK_EQ_INT(h.chan, v->chan);
        CHECK_EQ_INT(h.kind, v->kind);
        CHECK_EQ_INT(h.seq, v->seq);
        CHECK_EQ_INT(h.method, v->method);
        CHECK_MEM(p, pl, v->payload, v->payload_len);
        CHECK_MEM(buf, pl + M80_MIN_FRAME, v->decoded, v->decoded_len);
    }
    tt_current = "test_golden_decode";
}

typedef struct {
    int count;
    m80_hdr_t last;
    uint8_t payload[M80_MAX_PAYLOAD];
    size_t plen;
    int names_seen[GOLDEN_COUNT];
} sink_t;

static void sink_cb(void *ctx, const m80_hdr_t *h, const uint8_t *p, size_t n)
{
    sink_t *s = (sink_t *)ctx;
    s->count++;
    s->last = *h;
    memcpy(s->payload, p, n);
    s->plen = n;
    for (int i = 0; i < GOLDEN_COUNT; i++)
        if (GOLDEN[i].seq == h->seq && GOLDEN[i].method == h->method && GOLDEN[i].chan == h->chan &&
            GOLDEN[i].payload_len == n && memcmp(GOLDEN[i].payload, p, n) == 0)
            s->names_seen[i]++;
}

static m80_deframer_t g_df; /* large: keep off the stack */

static void test_deframer_chunked_stream(void)
{
    static uint8_t stream[64 * 1024];
    size_t len = 0;
    for (int rep = 0; rep < 3; rep++)
        for (int i = 0; i < GOLDEN_COUNT; i++) {
            if (rep == 1) stream[len++] = 0; /* extra idle delimiters are harmless */
            memcpy(stream + len, GOLDEN[i].wire, GOLDEN[i].wire_len);
            len += GOLDEN[i].wire_len;
        }
    unsigned seed = 99;
    for (int pass = 0; pass < 20; pass++) {
        sink_t s;
        memset(&s, 0, sizeof s);
        m80_deframer_init(&g_df, sink_cb, &s);
        size_t off = 0;
        while (off < len) {
            size_t chunk = 1 + tt_rand(&seed) % (pass == 0 ? 1 : 700);
            if (chunk > len - off) chunk = len - off;
            m80_deframer_feed(&g_df, stream + off, chunk);
            off += chunk;
        }
        CHECK_EQ_INT(s.count, 3 * GOLDEN_COUNT);
        CHECK_EQ_INT(g_df.dropped, 0);
        for (int i = 0; i < GOLDEN_COUNT; i++) CHECK_EQ_INT(s.names_seen[i], 3);
    }
}

static void test_deframer_recovers_from_garbage(void)
{
    sink_t s;
    memset(&s, 0, sizeof s);
    m80_deframer_init(&g_df, sink_cb, &s);
    const golden_vec_t *ping = golden_find("ping_req");

    /* garbage without delimiter, then a delimiter, then a valid frame */
    const uint8_t junk[] = { 0x13, 0x37, 0xFF, 0xFE, 0x01, 0x02 };
    m80_deframer_feed(&g_df, junk, sizeof junk);
    m80_deframer_feed(&g_df, (const uint8_t *)"\0", 1);
    m80_deframer_feed(&g_df, ping->wire, ping->wire_len);
    CHECK_EQ_INT(s.count, 1);
    CHECK_EQ_INT(g_df.dropped, 1);

    /* bad CRC: flip one payload byte */
    uint8_t bad[64];
    memcpy(bad, ping->wire, ping->wire_len);
    bad[7] ^= 0x01;
    m80_deframer_feed(&g_df, bad, ping->wire_len);
    CHECK_EQ_INT(s.count, 1);
    CHECK_EQ_INT(g_df.dropped, 2);

    /* truncated frame followed directly by a delimiter */
    m80_deframer_feed(&g_df, ping->wire, 5);
    m80_deframer_feed(&g_df, (const uint8_t *)"\0", 1);
    CHECK_EQ_INT(g_df.dropped, 3);
    /* truncated frame glued to the start of a valid frame: one drop, the next frame still parses */
    m80_deframer_feed(&g_df, ping->wire, 5);
    m80_deframer_feed(&g_df, (const uint8_t *)"\0", 1);
    m80_deframer_feed(&g_df, ping->wire, ping->wire_len);
    CHECK_EQ_INT(s.count, 2);

    /* wrong protocol version with a correct CRC is dropped */
    uint8_t dec[16] = { 2, 0, 0, 1, 0, 2, 0 };
    uint16_t c = m80_crc16(dec, 7);
    dec[7] = (uint8_t)c; dec[8] = (uint8_t)(c >> 8);
    uint8_t w[32];
    size_t wn = m80_cobs_encode(dec, 9, w, sizeof w);
    w[wn++] = 0;
    uint32_t dropped = g_df.dropped;
    m80_deframer_feed(&g_df, w, wn);
    CHECK_EQ_INT(g_df.dropped, dropped + 1);
    CHECK_EQ_INT(s.count, 2);
    m80_deframer_feed(&g_df, ping->wire, ping->wire_len);
    CHECK_EQ_INT(s.count, 3);
}

static void test_deframer_oversize(void)
{
    sink_t s;
    memset(&s, 0, sizeof s);
    m80_deframer_init(&g_df, sink_cb, &s);
    static uint8_t big[20000];
    memset(big, 0x42, sizeof big);
    m80_deframer_feed(&g_df, big, sizeof big);          /* never delimited: must not overflow */
    m80_deframer_feed(&g_df, (const uint8_t *)"\0", 1);
    CHECK_EQ_INT(g_df.dropped, 1);
    CHECK_EQ_INT(s.count, 0);
    m80_deframer_feed(&g_df, golden_find("ping_req")->wire, golden_find("ping_req")->wire_len);
    CHECK_EQ_INT(s.count, 1);

    /* a frame whose decoded size is exactly the limit is accepted; one byte more is rejected */
    static uint8_t payload[M80_MAX_PAYLOAD + 1];
    memset(payload, 0xAB, sizeof payload);
    static uint8_t wire[M80_MAX_WIRE + 64];
    m80_hdr_t h = { 1, 2, 0, 5, 4 };
    int n = m80_frame_encode(&h, payload, M80_MAX_PAYLOAD, M80_MAX_FRAME, wire, sizeof wire);
    CHECK(n > 0 && n <= M80_MAX_WIRE);
    m80_deframer_feed(&g_df, wire, (size_t)n);
    CHECK_EQ_INT(s.count, 2);
    CHECK_EQ_INT(s.plen, M80_MAX_PAYLOAD);
    CHECK_EQ_INT(m80_frame_encode(&h, payload, M80_MAX_PAYLOAD + 1, M80_MAX_FRAME, wire, sizeof wire), M80_E_ARG);
    /* hand-build the oversize frame anyway and make sure the receiver drops it */
    static uint8_t dec[M80_MAX_FRAME + 1];
    uint8_t hdr[7] = { 1, 2, 0, 5, 0, 4, 0 };
    memcpy(dec, hdr, 7);
    memset(dec + 7, 0xAB, M80_MAX_PAYLOAD + 1);
    uint16_t c = m80_crc16(dec, M80_MAX_FRAME - 1);
    dec[M80_MAX_FRAME - 1] = (uint8_t)c;
    dec[M80_MAX_FRAME] = (uint8_t)(c >> 8);
    size_t wn = m80_cobs_encode(dec, M80_MAX_FRAME + 1, wire, sizeof wire);
    CHECK(wn > 0);
    wire[wn++] = 0;
    uint32_t dropped = g_df.dropped;
    m80_deframer_feed(&g_df, wire, wn);
    CHECK_EQ_INT(g_df.dropped, dropped + 1);
    CHECK_EQ_INT(s.count, 2);
    /* encoder refuses to exceed a negotiated smaller max_frame */
    CHECK_EQ_INT(m80_frame_encode(&h, payload, 100, 64, wire, sizeof wire), M80_E_ARG);
    CHECK(m80_frame_encode(&h, payload, 50, 64, wire, sizeof wire) > 0);
    /* encoder refuses to overrun a small output buffer */
    CHECK_EQ_INT(m80_frame_encode(&h, payload, 50, M80_MAX_FRAME, wire, 20), M80_E_SPACE);
}

static void test_fuzz_random_bytes(void)
{
    sink_t s;
    memset(&s, 0, sizeof s);
    m80_deframer_init(&g_df, sink_cb, &s);
    unsigned seed = 0xC0FFEEu;
    static uint8_t buf[4096];
    for (int iter = 0; iter < 2000; iter++) {
        size_t n = 1 + tt_rand(&seed) % sizeof buf;
        int zero_rate = 1 + (int)(tt_rand(&seed) % 300);
        for (size_t i = 0; i < n; i++) {
            unsigned r = tt_rand(&seed);
            buf[i] = (r % (unsigned)zero_rate == 0) ? 0 : (uint8_t)(r >> 11);
        }
        m80_deframer_feed(&g_df, buf, n);
    }
    /* the stream must still work afterwards */
    m80_deframer_feed(&g_df, (const uint8_t *)"\0", 1);
    int before = s.count;
    const golden_vec_t *hello = golden_find("hello_req");
    m80_deframer_feed(&g_df, hello->wire, hello->wire_len);
    CHECK_EQ_INT(s.count, before + 1);
    CHECK_EQ_INT(s.last.method, hello->method);
}

static void test_fuzz_mutated_frames(void)
{
    sink_t s;
    memset(&s, 0, sizeof s);
    m80_deframer_init(&g_df, sink_cb, &s);
    unsigned seed = 4242;
    uint8_t w[M80_MAX_WIRE];
    int delivered = 0;
    for (int iter = 0; iter < 20000; iter++) {
        const golden_vec_t *v = &GOLDEN[tt_rand(&seed) % GOLDEN_COUNT];
        memcpy(w, v->wire, v->wire_len);
        size_t n = v->wire_len - 1;
        int muts = 1 + (int)(tt_rand(&seed) % 3);
        for (int k = 0; k < muts; k++) {
            unsigned r = tt_rand(&seed);
            size_t pos = r % n;
            switch ((r >> 16) % 3) {
            case 0: w[pos] ^= (uint8_t)(1u << ((r >> 8) & 7)); break;   /* bit flip */
            case 1: if (pos > 0) n = pos; else w[0] ^= 0x80; break;     /* truncate */
            case 2: w[pos] ^= (uint8_t)(1 + (r >> 24) % 255); break;    /* byte replace (always changes) */
            }
        }
        int before = s.count;
        m80_deframer_feed(&g_df, w, n);
        m80_deframer_feed(&g_df, (const uint8_t *)"\0", 1);
        delivered += s.count - before;
    }
    /* mutations almost always break COBS or the CRC; whatever got through must at least be sane */
    CHECK(delivered < 20);
    int before = s.count;
    m80_deframer_feed(&g_df, golden_find("stats_evt")->wire, golden_find("stats_evt")->wire_len);
    CHECK_EQ_INT(s.count, before + 1);
}

TT_SUITE(run_codec_tests, 100)
{
    RUN(test_crc16_check_value);
    RUN(test_cobs_known);
    RUN(test_cobs_roundtrip_random);
    RUN(test_cobs_overflow_and_malformed);
    RUN(test_golden_encode_exact);
    RUN(test_golden_decode);
    RUN(test_deframer_chunked_stream);
    RUN(test_deframer_recovers_from_garbage);
    RUN(test_deframer_oversize);
    RUN(test_fuzz_random_bytes);
    RUN(test_fuzz_mutated_frames);
}
