/*
 * media_core (media_core.h) under ASan/UBSan with a fake device (media_fake.h): the device rules of channel 8's STATE
 * (docs/contracts/media/channel.md "Device rules"; README "Acceptance tests", firmware), the extrapolation with fake
 * clocks, the time and bar arithmetic of the widget, COMMANDs and their toasts, the cover buffers, the clean-up of
 * /cache/media/, HELLO and link loss, dbg.media. The wire (vectors, the registry) is test_media_chan.c's.
 */
#include <stdlib.h>
#include "tiny_test.h"
#include "m80_frame.h"
#include "m80_reg.h"
#include "media_core.h"
#include "media_fake.h"
#include "media_icons.h"
#include "vectors.h"

static const uint8_t COVER[MEDIA_HASH] = {0xC0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15,
                                          16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31};
static const uint8_t BG[MEDIA_HASH] = {0xB6, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15,
                                       16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31};

/* A STATE through the core: 0 or the error; *bad the key named. */
static int state(m80_cbor_item_t body, const char **bad)
{
    const char *b = NULL;
    const int e = media_core_state(body, &b);
    if (bad) *bad = b;
    return e;
}

static int state_vec(const char *name)
{
    const golden_vec_t *v = golden_find(name);
    if (!v) return -100;
    return state(item_of(v->payload, v->payload_len), NULL);
}

static const media_state_t *cur(void) { return media_core_current(); }

/* the full form of the fixtures (state_full.json's keys, with this file's hashes) */
static void full_keys(pl_t *p)
{
    m80_cbor_kv_text(&p->w, "form", "full");
    m80_cbor_kv_uint(&p->w, "track", 7);
    m80_cbor_kv_bool(&p->w, "playing", true);
    m80_cbor_kv_text(&p->w, "title", "Weightless");
    m80_cbor_kv_text(&p->w, "artist", "Marconi Union");
    m80_cbor_kv_text(&p->w, "source", "MUSIC");
    m80_cbor_kv_uint(&p->w, "dur_ms", 480000);
    m80_cbor_kv_uint(&p->w, "pos_ms", 61000);
    m80_cbor_kv_bytes(&p->w, "cover", COVER, MEDIA_HASH);
    m80_cbor_kv_bytes(&p->w, "bg", BG, MEDIA_HASH);
}

static void full_with(pl_t *p, uint32_t track, const uint8_t cover[MEDIA_HASH])
{
    pl_begin(p);
    m80_cbor_kv_text(&p->w, "form", "full");
    m80_cbor_kv_uint(&p->w, "track", track);
    m80_cbor_kv_bytes(&p->w, "cover", cover, MEDIA_HASH);
    m80_cbor_kv_bytes(&p->w, "bg", BG, MEDIA_HASH);
}

/* ------------------------------------------------------------------------------------------------ the fixtures */
static void test_media_fixture_states_apply(void)
{
    fake_setup();
    /* state_full.json without its files on the card: applied, shown no_artwork */
    CHECK_EQ_INT(state_vec("media_state_full_req"), 0);
    CHECK_EQ_INT(cur()->form, MEDIA_FORM_FULL);
    CHECK_EQ_INT(cur()->shown, MEDIA_FORM_NO_ARTWORK);
    CHECK_EQ_INT(cur()->track, 7);
    CHECK_EQ_INT(cur()->playing, 1);
    CHECK(!cur()->has_can && cur()->can == MEDIA_CAN_ALL);
    CHECK_STR(cur()->title, "Weightless");
    CHECK_STR(cur()->artist, "Marconi Union");
    CHECK_STR(cur()->source, "MUSIC");
    CHECK(!cur()->has_app);                                  /* app: transport only (ignored in other forms) */
    CHECK_EQ_INT(cur()->dur_ms, 480000);
    CHECK_EQ_INT(cur()->pos_ms, 61000);
    CHECK(cur()->has_ts && cur()->ts_ms == 1794500000000ull);
    CHECK_EQ_INT(cur()->rate, 1000);
    CHECK(cur()->has_cover && cur()->has_bg && !cur()->cover_ok && !cur()->bg_ok);

    CHECK_EQ_INT(state_vec("media_state_paused_req"), 0);
    CHECK_EQ_INT(cur()->playing, 0);
    CHECK_EQ_INT(cur()->rate, 0);
    CHECK_EQ_INT(cur()->pos_ms, 95500);

    CHECK_EQ_INT(state_vec("media_state_no_artwork_req"), 0);  /* a live stream: no position */
    CHECK_EQ_INT(cur()->shown, MEDIA_FORM_NO_ARTWORK);
    CHECK(!cur()->has_dur && !media_has_position(cur()));
    CHECK_STR(cur()->source, "CHROME");
    CHECK_STR(cur()->artist, "Radio Caf\xc3\xa9");
    CHECK_EQ_INT(cur()->rate, 1000);                         /* absent: 1000 while playing */

    CHECK_EQ_INT(state_vec("media_state_transport_req"), 0);
    CHECK_EQ_INT(cur()->shown, MEDIA_FORM_TRANSPORT);
    CHECK(cur()->has_app);
    CHECK_STR(cur()->app, "Spotify");
    CHECK(!cur()->has_title);
    CHECK_EQ_INT(cur()->playing, -1);                        /* not given: the play glyph */

    CHECK_EQ_INT(state_vec("media_state_transport_bare_req"), 0);
    CHECK(!cur()->has_app && cur()->track == 10);

    CHECK_EQ_INT(state_vec("media_state_absent_req"), 0);
    CHECK_EQ_INT(cur()->form, MEDIA_FORM_ABSENT);
    CHECK_EQ_INT(cur()->shown, MEDIA_FORM_ABSENT);
    CHECK_EQ_INT(cur()->track, 0);

    CHECK_EQ_INT(state_vec("media_state_longest_req"), 0);    /* every text at its limit */
    CHECK_EQ_INT(strlen(cur()->title), 128);
    CHECK_EQ_INT(strlen(cur()->artist), 128);
    CHECK_EQ_INT(strlen(cur()->source), 24);
    CHECK_EQ_INT(cur()->track, 4294967295u);
    CHECK_EQ_INT(cur()->rate, 8000);

    CHECK_EQ_INT(state_vec("media_state_can_req"), 0);         /* play/pause only */
    CHECK(cur()->has_can && cur()->can == 1u << MEDIA_CMD_PLAY_PAUSE);
    CHECK_EQ_INT(state_vec("media_state_can_empty_req"), 0);   /* transport only, no button */
    CHECK(cur()->has_can && cur()->can == 0 && cur()->shown == MEDIA_FORM_TRANSPORT);
    CHECK_EQ_INT(state_vec("media_state_longest_can_req"), 0);
    CHECK(cur()->has_can && cur()->can == MEDIA_CAN_ALL);
    CHECK_EQ_INT(strlen(cur()->title), 128);
}

/* ------------------------------------------------------------------------------------------------ device rules */
/* A value of the wrong type for a key of type t (0 text, 1 uint, 2 bool, 3 array, 4 hash), three per type. */
static void put_bad(m80_cbor_writer_t *w, int t, int variant)
{
    switch (t * 3 + variant) {
    case 0: m80_cbor_put_uint(w, 1); break;
    case 1: m80_cbor_put_bool(w, true); break;
    case 2: m80_cbor_put_bytes(w, COVER, 4); break;
    case 3: m80_cbor_put_int(w, -1); break;
    case 4: m80_cbor_put_text(w, "12"); break;
    case 5: m80_cbor_put_bool(w, true); break;
    case 6: m80_cbor_put_uint(w, 1); break;
    case 7: m80_cbor_put_text(w, "true"); break;
    case 8: m80_cbor_put_null(w); break;
    case 9: m80_cbor_put_text(w, "next"); break;
    case 10: m80_cbor_put_uint(w, 7); break;
    case 11: m80_cbor_map_begin(w), m80_cbor_map_end(w); break;
    case 12: m80_cbor_put_bytes(w, COVER, 4); break;
    case 13: m80_cbor_put_bytes(w, COVER, 31); break;
    default: m80_cbor_put_text(w, "6ed0b01113e12d70378743fc2717867da1e7e76171f284bc1c57b303b1581ff2"); break;
    }
}

static void test_media_ill_typed_keys_keep_the_previous_state(void)
{
    static const struct { const char *key; int type; } BAD[] = {
        {"form", 0}, {"track", 1}, {"playing", 2}, {"can", 3}, {"title", 0}, {"artist", 0}, {"source", 0},
        {"app", 0}, {"dur_ms", 1}, {"pos_ms", 1}, {"ts_ms", 1}, {"rate", 1}, {"cover", 4}, {"bg", 4},
    };
    fake_setup();
    CHECK_EQ_INT(state_vec("media_state_paused_req"), 0);
    const media_state_t before = *cur();
    for (size_t i = 0; i < sizeof BAD / sizeof BAD[0]; i++) {
        for (int variant = 0; variant < 3; variant++) {
            pl_t p;
            pl_begin(&p);
            /* every other key valid, this one of a wrong type */
            if (strcmp(BAD[i].key, "form") != 0) m80_cbor_kv_text(&p.w, "form", "full");
            if (strcmp(BAD[i].key, "track") != 0) m80_cbor_kv_uint(&p.w, "track", 9);
            m80_cbor_put_text(&p.w, BAD[i].key);
            put_bad(&p.w, BAD[i].type, variant);
            const char *bad = NULL;
            CHECK_EQ_INT(state(pl_end(&p), &bad), M80_ERR_BAD_PAYLOAD);
            CHECK(bad != NULL);
            CHECK_STR(bad, BAD[i].key);
            CHECK(memcmp(cur(), &before, sizeof before) == 0);   /* the previous state stays */
        }
    }
    /* invalid UTF-8 in a text key: ERR 2 naming it */
    static const char *const TEXTS[] = {"title", "artist", "source", "app"};
    for (int i = 0; i < 4; i++) {
        pl_t p;
        pl_begin(&p);
        m80_cbor_kv_text(&p.w, "form", "no_artwork");
        m80_cbor_kv_uint(&p.w, "track", 3);
        m80_cbor_put_text(&p.w, TEXTS[i]);
        m80_cbor_put_textn(&p.w, "ab\xc3(", 4);                  /* a lead byte without its continuation */
        const char *bad = NULL;
        CHECK_EQ_INT(state(pl_end(&p), &bad), M80_ERR_BAD_PAYLOAD);
        CHECK_STR(bad, TEXTS[i]);
        CHECK(memcmp(cur(), &before, sizeof before) == 0);
    }
    /* no payload, not a map, form absent: "form"; track missing in a form that needs it, or above 32 bits: "track" */
    const char *bad = NULL;
    CHECK_EQ_INT(state((m80_cbor_item_t){0}, &bad), M80_ERR_BAD_PAYLOAD);
    CHECK_STR(bad, "form");
    static const uint8_t ARR[] = {0x80};
    CHECK_EQ_INT(state(item_of(ARR, 1), &bad), M80_ERR_BAD_PAYLOAD);
    CHECK_STR(bad, "form");
    pl_t p;
    pl_begin(&p);
    m80_cbor_kv_uint(&p.w, "track", 1);
    CHECK_EQ_INT(state(pl_end(&p), &bad), M80_ERR_BAD_PAYLOAD);
    CHECK_STR(bad, "form");
    for (int f = 1; f < 4; f++) {
        pl_begin(&p);
        m80_cbor_kv_text(&p.w, "form", media_form_name(f));
        CHECK_EQ_INT(state(pl_end(&p), &bad), M80_ERR_BAD_PAYLOAD);
        CHECK_STR(bad, "track");
    }
    pl_begin(&p);
    m80_cbor_kv_text(&p.w, "form", "transport");
    m80_cbor_kv_uint(&p.w, "track", 4294967296ull);
    CHECK_EQ_INT(state(pl_end(&p), &bad), M80_ERR_BAD_PAYLOAD);
    CHECK_STR(bad, "track");
    CHECK(memcmp(cur(), &before, sizeof before) == 0);
    pl_begin(&p);                                                /* absent needs no track */
    m80_cbor_kv_text(&p.w, "form", "absent");
    CHECK_EQ_INT(state(pl_end(&p), &bad), 0);
    CHECK_EQ_INT(cur()->form, MEDIA_FORM_ABSENT);
}

static void test_media_unknown_form_is_absent(void)
{
    fake_setup();
    CHECK_EQ_INT(state_vec("media_state_transport_req"), 0);
    pl_t p;
    pl_begin(&p);
    m80_cbor_kv_text(&p.w, "form", "hologram");                  /* a newer service's form */
    m80_cbor_kv_uint(&p.w, "track", 12);
    m80_cbor_kv_text(&p.w, "title", "x");
    m80_cbor_kv_uint(&p.w, "future_key", 5);                     /* unknown keys: ignored */
    CHECK_EQ_INT(state(pl_end(&p), NULL), 0);
    CHECK_EQ_INT(cur()->form, MEDIA_FORM_ABSENT);
    CHECK_EQ_INT(cur()->shown, MEDIA_FORM_ABSENT);
    CHECK_EQ_INT(cur()->track, 0);
    CHECK(!cur()->has_title);
}

static void test_media_text_limits(void)
{
    fake_setup();
    /* a 130-byte title cut to 128 at a character boundary: 127 'T' and a 2-byte e-acute straddling byte 128 */
    char title[131];
    memset(title, 'T', 127);
    memcpy(title + 127, "\xc3\xa9", 2);
    title[129] = 'Z';
    title[130] = '\0';
    pl_t p;
    pl_begin(&p);
    m80_cbor_kv_text(&p.w, "form", "no_artwork");
    m80_cbor_kv_uint(&p.w, "track", 1);
    m80_cbor_kv_text(&p.w, "title", title);                      /* 130 bytes */
    m80_cbor_kv_text(&p.w, "source", "CAF\xc3\x89 radio 24/7 FM"); /* E-acute, lower case, '/' dropped */
    CHECK_EQ_INT(state(pl_end(&p), NULL), 0);
    CHECK_EQ_INT(strlen(cur()->title), 127);                     /* 128 would split the e-acute */
    CHECK(memcmp(cur()->title, title, 127) == 0);
    CHECK_STR(cur()->source, "CAF  247 FM");
    /* one ASCII byte over: cut to exactly 128 */
    memset(title, 'a', 129);
    title[129] = '\0';
    pl_begin(&p);
    m80_cbor_kv_text(&p.w, "form", "no_artwork");
    m80_cbor_kv_uint(&p.w, "track", 1);
    m80_cbor_kv_text(&p.w, "title", title);
    m80_cbor_kv_text(&p.w, "artist", title);
    CHECK_EQ_INT(state(pl_end(&p), NULL), 0);
    CHECK_EQ_INT(strlen(cur()->title), 128);
    CHECK_EQ_INT(strlen(cur()->artist), 128);
    /* app: 48 bytes; source: 24 (after the dropping) */
    char app[60];
    memset(app, 'A', 59);
    app[59] = '\0';
    pl_begin(&p);
    m80_cbor_kv_text(&p.w, "form", "transport");
    m80_cbor_kv_uint(&p.w, "track", 2);
    m80_cbor_kv_text(&p.w, "app", app);
    CHECK_EQ_INT(state(pl_end(&p), NULL), 0);
    CHECK_EQ_INT(strlen(cur()->app), 48);
    pl_begin(&p);
    m80_cbor_kv_text(&p.w, "form", "full");
    m80_cbor_kv_uint(&p.w, "track", 2);
    m80_cbor_kv_text(&p.w, "source", "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789");
    CHECK_EQ_INT(state(pl_end(&p), NULL), 0);
    CHECK_STR(cur()->source, "ABCDEFGHIJKLMNOPQRSTUVWX");
    /* UTF-8 rules */
    CHECK(media_utf8_valid("a\xc3\xa9\xe2\x80\x93\xf0\x9f\x8e\xb5", 10));
    CHECK(!media_utf8_valid("\xc0\xaf", 2));                     /* overlong */
    CHECK(!media_utf8_valid("\xed\xa0\x80", 3));                 /* a surrogate */
    CHECK(!media_utf8_valid("\xf4\x90\x80\x80", 4));             /* above U+10FFFF */
    CHECK(!media_utf8_valid("\x80", 1));
    CHECK(!media_utf8_valid("\xe2\x80", 2));                     /* cut short */
    CHECK_EQ_INT(media_utf8_cut("ab\xe2\x80\x93", 5, 4), 2);
    CHECK_EQ_INT(media_utf8_cut("ab\xe2\x80\x93", 5, 5), 5);
    CHECK_EQ_INT(media_utf8_cut("abc", 3, 2), 2);
}

static void test_media_rate_cover_can_rules(void)
{
    fake_setup();
    fake_add_file(COVER, true, false);
    fake_add_file(BG, false, true);
    pl_t p;
    /* rate 9000 -> 8000 */
    pl_begin(&p);
    full_keys(&p);
    m80_cbor_kv_uint(&p.w, "rate", 9000);
    CHECK_EQ_INT(state(pl_end(&p), NULL), 0);
    CHECK_EQ_INT(cur()->rate, 8000);
    CHECK_EQ_INT(cur()->shown, MEDIA_FORM_FULL);
    /* absent rate, not playing: 0 */
    pl_begin(&p);
    m80_cbor_kv_text(&p.w, "form", "no_artwork");
    m80_cbor_kv_uint(&p.w, "track", 3);
    m80_cbor_kv_uint(&p.w, "dur_ms", 1000);
    CHECK_EQ_INT(state(pl_end(&p), NULL), 0);
    CHECK_EQ_INT(cur()->rate, 0);
    /* cover and bg in no_artwork: ignored */
    pl_begin(&p);
    m80_cbor_kv_text(&p.w, "form", "no_artwork");
    m80_cbor_kv_uint(&p.w, "track", 3);
    m80_cbor_kv_bytes(&p.w, "cover", COVER, MEDIA_HASH);
    m80_cbor_kv_bytes(&p.w, "bg", BG, MEDIA_HASH);
    const int loads = F.cover_loads[0] + F.cover_loads[1];
    CHECK_EQ_INT(state(pl_end(&p), NULL), 0);
    CHECK(!cur()->has_cover && !cur()->has_bg && !cur()->cover_ok && cur()->cover_buf == -1);
    CHECK_EQ_INT(F.cover_loads[0] + F.cover_loads[1], loads);    /* nothing read */
    /* can: 7 and ["next", 3] -> ERR 2 "can" */
    const char *bad;
    pl_begin(&p);
    m80_cbor_kv_text(&p.w, "form", "transport");
    m80_cbor_kv_uint(&p.w, "track", 4);
    m80_cbor_kv_uint(&p.w, "can", 7);
    CHECK_EQ_INT(state(pl_end(&p), &bad), M80_ERR_BAD_PAYLOAD);
    CHECK_STR(bad, "can");
    pl_begin(&p);
    m80_cbor_kv_text(&p.w, "form", "transport");
    m80_cbor_kv_uint(&p.w, "track", 4);
    m80_cbor_put_text(&p.w, "can");
    m80_cbor_array_begin(&p.w);
    m80_cbor_put_text(&p.w, "next");
    m80_cbor_put_uint(&p.w, 3);
    m80_cbor_array_end(&p.w);
    CHECK_EQ_INT(state(pl_end(&p), &bad), M80_ERR_BAD_PAYLOAD);
    CHECK_STR(bad, "can");
    /* absent -> all three; [] -> none; ["next", "rewind"] -> next only; ["next", "previous", "next"] -> previous and
     * next; in every form but absent */
    static const struct { const char *names[3]; int n; uint8_t want; } CAN[] = {
        {{NULL}, -1, MEDIA_CAN_ALL},
        {{NULL}, 0, 0},
        {{"next", "rewind"}, 2, 1u << MEDIA_CMD_NEXT},
        {{"next", "previous", "next"}, 3, 1u << MEDIA_CMD_PREVIOUS | 1u << MEDIA_CMD_NEXT},
        {{"play_pause"}, 1, 1u << MEDIA_CMD_PLAY_PAUSE},
    };
    for (size_t i = 0; i < sizeof CAN / sizeof CAN[0]; i++) {
        for (int f = 1; f < 4; f++) {
            pl_begin(&p);
            m80_cbor_kv_text(&p.w, "form", media_form_name(f));
            m80_cbor_kv_uint(&p.w, "track", 5);
            if (CAN[i].n >= 0) {
                m80_cbor_put_text(&p.w, "can");
                m80_cbor_array_begin(&p.w);
                for (int k = 0; k < CAN[i].n; k++) m80_cbor_put_text(&p.w, CAN[i].names[k]);
                m80_cbor_array_end(&p.w);
            }
            CHECK_EQ_INT(state(pl_end(&p), NULL), 0);
            CHECK_EQ_INT(cur()->can, CAN[i].want);
            CHECK(cur()->has_can == (CAN[i].n >= 0));
        }
    }
}

/* ------------------------------------------------------------------------------------------------ extrapolation */
static media_state_t pos_state(uint64_t dur, uint64_t pos, uint64_t ts, bool has_ts, uint32_t rate, uint64_t rx)
{
    media_state_t s;
    media_state_absent(&s);
    s.form = s.shown = MEDIA_FORM_FULL;
    s.dur_ms = dur, s.has_dur = true, s.pos_ms = pos, s.ts_ms = ts, s.has_ts = has_ts, s.rate = rate, s.rx_ms = rx;
    return s;
}

static void test_media_extrapolation(void)
{
    const uint64_t T = 1794500000000ull;
    media_clock_t c = {.mono_ms = 50000, .wall_ms = T + 1500, .wall_valid = true};
    /* a valid device time, ts_ms 1.5 s in the past: pos + 1500 (received just now) */
    media_state_t s = pos_state(480000, 61000, T, true, 1000, 50000);
    CHECK_EQ_INT(media_elapsed_ms(&s, &c), 62500);
    /* the time not valid: from receipt (0 now, 2000 two seconds later) */
    c.wall_valid = false;
    CHECK_EQ_INT(media_elapsed_ms(&s, &c), 61000);
    c.mono_ms += 2000;
    CHECK_EQ_INT(media_elapsed_ms(&s, &c), 63000);
    /* ts_ms in the future: 0 added (while the device's clock is behind it) */
    c = (media_clock_t){.mono_ms = 60000, .wall_ms = T - 5000, .wall_valid = true};
    CHECK_EQ_INT(media_elapsed_ms(&s, &c), 61000);
    /* 11 min old: from receipt */
    c = (media_clock_t){.mono_ms = 53000, .wall_ms = T + 11 * 60000, .wall_valid = true};
    CHECK_EQ_INT(media_elapsed_ms(&s, &c), 64000);
    /* exactly 10 min old: still the wall time */
    s = pos_state(3600000, 1000, T, true, 1000, 50000);
    c.wall_ms = T + 600000;
    CHECK_EQ_INT(media_elapsed_ms(&s, &c), 601000);
    /* without ts_ms: from receipt */
    s = pos_state(480000, 61000, 0, false, 1000, 50000);
    c = (media_clock_t){.mono_ms = 51500, .wall_ms = T, .wall_valid = true};
    CHECK_EQ_INT(media_elapsed_ms(&s, &c), 62500);
    /* rate 0 holds; 2000 doubles; it stops at dur_ms */
    s = pos_state(480000, 95500, T, true, 0, 50000);
    c = (media_clock_t){.mono_ms = 90000, .wall_ms = T + 40000, .wall_valid = true};
    CHECK_EQ_INT(media_elapsed_ms(&s, &c), 95500);
    s.rate = 2000;
    CHECK_EQ_INT(media_elapsed_ms(&s, &c), 95500 + 80000);
    s.rate = 1000;
    c.wall_ms = T + 500000;                                      /* past the end, within the window */
    CHECK_EQ_INT(media_elapsed_ms(&s, &c), 480000);
    s.pos_ms = 999999;                                           /* a position past the total */
    CHECK_EQ_INT(media_elapsed_ms(&s, &c), 480000);
    /* no position: 0 */
    s = pos_state(0, 5000, T, true, 1000, 50000);
    CHECK(!media_has_position(&s));
    CHECK_EQ_INT(media_elapsed_ms(&s, &c), 0);
    s = pos_state(480000, 61000, T, true, 1000, 50000);
    s.form = MEDIA_FORM_TRANSPORT;
    CHECK(!media_has_position(&s));
    /* huge values do not overflow (UBSan) */
    s = pos_state(UINT64_MAX, 0, 0, false, 8000, 0);
    c = (media_clock_t){.mono_ms = UINT64_MAX / 2};
    CHECK_EQ_INT(media_elapsed_ms(&s, &c) == UINT64_MAX, 1);
    c.mono_ms = 1000;
    CHECK_EQ_INT(media_elapsed_ms(&s, &c), 8000);
}

/* The elapsed box changes once a second while the rate is above 0, and stops at the total. */
static void test_media_ticker(void)
{
    media_state_t s = pos_state(238000, 101500, 0, false, 1000, 10000);
    media_clock_t c = {.mono_ms = 10000};
    media_ticker_t t = {0};
    CHECK(media_ticker_step(&t, &s, &c, true));
    CHECK_EQ_INT(t.shown_s, 101);
    int changes = 0;
    for (int ms = 0; ms < 10000; ms += 250) {                    /* 10 s at the 250 ms refresh */
        c.mono_ms = 10000 + (uint64_t)ms + 250;
        changes += media_ticker_step(&t, &s, &c, false);
    }
    CHECK_EQ_INT(changes, 10);
    CHECK_EQ_INT(t.shown_s, 111);
    /* paused: never */
    s.rate = 0;
    s.pos_ms = t.shown_ms;
    s.rx_ms = c.mono_ms;
    for (int k = 0; k < 20; k++) {
        c.mono_ms += 250;
        CHECK(!media_ticker_step(&t, &s, &c, false));
    }
    /* 2x: once a second (the box shows 2 s more), never twice in a second */
    s = pos_state(238000, 0, 0, false, 2000, c.mono_ms);
    t = (media_ticker_t){0};
    CHECK(media_ticker_step(&t, &s, &c, true));
    changes = 0;
    uint64_t last = c.mono_ms;
    for (int k = 0; k < 40; k++) {
        c.mono_ms += 250;
        if (media_ticker_step(&t, &s, &c, false)) {
            CHECK(c.mono_ms - last >= 1000);
            last = c.mono_ms;
            changes++;
        }
    }
    CHECK_EQ_INT(changes, 10);
    CHECK_EQ_INT(t.shown_s, 20);
    /* the end: it stops at dur_ms */
    s = pos_state(5000, 3000, 0, false, 1000, c.mono_ms);
    t = (media_ticker_t){0};
    media_ticker_step(&t, &s, &c, true);
    changes = 0;
    for (int k = 0; k < 40; k++) {
        c.mono_ms += 250;
        changes += media_ticker_step(&t, &s, &c, false);
    }
    CHECK_EQ_INT(changes, 2);
    CHECK_EQ_INT(t.shown_s, 5);
    CHECK_EQ_INT(t.shown_ms, 5000);
}

/* ------------------------------------------------------------------------------------------------ times, bar */
static void test_media_times_and_bar(void)
{
    char b[24];
    CHECK_EQ_INT(media_time_pattern(238000), MEDIA_TIME_M_SS);
    CHECK_EQ_INT(media_time_pattern(599999), MEDIA_TIME_M_SS);
    CHECK_EQ_INT(media_time_pattern(600000), MEDIA_TIME_MM_SS);
    CHECK_EQ_INT(media_time_pattern(3599999), MEDIA_TIME_MM_SS);
    CHECK_EQ_INT(media_time_pattern(3600000), MEDIA_TIME_H_MM_SS);
    media_time_format(102000, MEDIA_TIME_M_SS, b, sizeof b);
    CHECK_STR(b, "1:42");
    media_time_format(238999, MEDIA_TIME_M_SS, b, sizeof b);
    CHECK_STR(b, "3:58");
    media_time_format(61000, MEDIA_TIME_MM_SS, b, sizeof b);     /* the total's pattern for both boxes */
    CHECK_STR(b, "01:01");
    media_time_format(0, MEDIA_TIME_H_MM_SS, b, sizeof b);
    CHECK_STR(b, "0:00:00");
    media_time_format(359999999, MEDIA_TIME_H_MM_SS, b, sizeof b);
    CHECK_STR(b, "99:59:59");
    media_time_format(480000, MEDIA_TIME_M_SS, b, sizeof b);
    CHECK_STR(b, "8:00");
    /* bar.md: 1:42 of 3:58 lights 10; at least 1 above 0, at most 23 below the end */
    CHECK_EQ_INT(media_bar_lit(102000, 238000, 24), 10);
    CHECK_EQ_INT(media_bar_lit(0, 238000, 24), 0);
    CHECK_EQ_INT(media_bar_lit(1, 238000, 24), 1);
    CHECK_EQ_INT(media_bar_lit(237999, 238000, 24), 23);
    CHECK_EQ_INT(media_bar_lit(238000, 238000, 24), 24);
    CHECK_EQ_INT(media_bar_lit(5, 0, 24), 0);
    CHECK_EQ_INT(media_bar_lit(UINT64_MAX - 1, UINT64_MAX, 24), 23);
    /* the segments of a bar between two 4-character boxes tile it: gaps of 4, the last ends at w */
    const int w = media_bar_width(37);
    CHECK_EQ_INT(w, 416 - 74 - 24);
    int end = -4;
    for (int k = 0; k < 24; k++) {
        int x0, x1;
        media_bar_segment(k, 24, w, &x0, &x1);
        CHECK_EQ_INT(x0, end + 4);
        CHECK(x1 - x0 >= 9 && x1 - x0 <= 10);
        end = x1;
    }
    CHECK_EQ_INT(end, w);
    CHECK_EQ_INT(media_bar_width(300), 0);
    CHECK_EQ_INT(media_bar_fill(0, 100, 300, 8), 0);
    CHECK_EQ_INT(media_bar_fill(1, 1000, 300, 8), 8);            /* at least as wide as high */
    CHECK_EQ_INT(media_bar_fill(50, 100, 300, 8), 150);
    CHECK_EQ_INT(media_bar_fill(100, 100, 300, 8), 300);
}

/* ------------------------------------------------------------------------------------------------ the glyphs */
static void test_media_glyphs(void)
{
    static const char *const NAMES[] = {"prev", "play", "pause", "next", "note"};
    for (int i = 0; i < 5; i++) {
        const media_icon_t *g = media_icon_find(NAMES[i], 28);
        CHECK(g != NULL);
        CHECK_EQ_INT(g->size, 28);
        int ink = 0;
        for (int k = 0; k < 28 * 28; k++) ink += g->a8[k] > 128;
        CHECK(ink > 60);
    }
    CHECK(media_icon_find("play", 20) == NULL);
    CHECK(media_icon_find("rewind", 28) == NULL);
    /* the filled variant: the inside of the play triangle is ink (a stroke-only glyph is empty there) */
    const media_icon_t *play = media_icon_find("play", 28);
    CHECK_EQ_INT(play->a8[14 * 28 + 12], 255);
    const media_icon_t *note = media_icon_find("note", 28);
    CHECK_EQ_INT(note->a8[22 * 28 + 7], 0);                     /* the note's circles stay open */
}

/* ------------------------------------------------------------------------------------------------ COMMAND */
static void test_media_answer_toasts(void)
{
    char t[96];
    static const uint8_t OK[] = {0xA1, 0x62, 'o', 'k', 0xF5};
    CHECK(media_answer_toast("Next", M80_KIND_RSP, OK, sizeof OK, t, sizeof t) == NULL);
    const golden_vec_t *refused = golden_find("media_command_refused_rsp");
    const golden_vec_t *unsupported = golden_find("media_command_not_supported_rsp");
    const golden_vec_t *err = golden_find("media_command_err_cmd");
    CHECK(refused && unsupported && err);
    CHECK_STR(media_answer_toast("Next", M80_KIND_RSP, refused->payload, refused->payload_len, t, sizeof t),
              "Next failed: nothing playing");
    CHECK(media_answer_toast("Previous", M80_KIND_RSP, unsupported->payload, unsupported->payload_len, t, sizeof t) ==
          NULL);
    CHECK_STR(media_answer_toast("Pause", M80_KIND_ERR, err->payload, err->payload_len, t, sizeof t),
              "Pause failed: not accepted");
    CHECK_STR(media_answer_toast("Play", -1, NULL, 0, t, sizeof t), "Play failed: no reply");
    /* a 60-byte reason: cut to 48 */
    pl_t p;
    pl_begin(&p);
    m80_cbor_kv_bool(&p.w, "ok", false);
    m80_cbor_kv_text(&p.w, "reason", "abcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwxyz01234567");
    m80_cbor_item_t it = pl_end(&p);
    CHECK_STR(media_answer_toast("Next", M80_KIND_RSP, it.p, it.n, t, sizeof t),
              "Next failed: abcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuv");
    /* not {"ok": bool}: not accepted */
    static const uint8_t EMPTY[] = {0xA0};
    CHECK_STR(media_answer_toast("Next", M80_KIND_RSP, EMPTY, 1, t, sizeof t), "Next failed: not accepted");
    CHECK_STR(media_cmd_label(MEDIA_CMD_PLAY_PAUSE, true), "Pause");
    CHECK_STR(media_cmd_label(MEDIA_CMD_PLAY_PAUSE, false), "Play");
    CHECK_STR(media_cmd_label(MEDIA_CMD_PREVIOUS, true), "Previous");
    CHECK_STR(media_cmd_label(MEDIA_CMD_NEXT, false), "Next");
}

static void test_media_commands(void)
{
    fake_setup();
    /* a press is sent by the next tick: {"cmd": "next"} with a 5 s timeout */
    CHECK(media_core_press(MEDIA_CMD_NEXT, true));
    CHECK_EQ_INT(F.n_reqs, 0);
    media_core_tick();
    CHECK_EQ_INT(F.n_reqs, 1);
    const golden_vec_t *next = golden_find("media_command_next_req");
    CHECK(next != NULL);
    CHECK_MEM(F.req[0].payload, F.req[0].n, next->payload, next->payload_len);
    CHECK_EQ_INT(F.req[0].timeout, 5000);
    /* at most four in flight: the fifth tap does nothing */
    CHECK(media_core_press(MEDIA_CMD_PLAY_PAUSE, true));
    CHECK(media_core_press(MEDIA_CMD_PREVIOUS, true));
    CHECK(media_core_press(MEDIA_CMD_PLAY_PAUSE, false));
    CHECK(!media_core_press(MEDIA_CMD_NEXT, true));
    media_core_tick();
    CHECK_EQ_INT(F.n_reqs, 4);                                   /* in the order tapped */
    const golden_vec_t *pp = golden_find("media_command_play_pause_req");
    const golden_vec_t *prev = golden_find("media_command_previous_req");
    CHECK_MEM(F.req[1].payload, F.req[1].n, pp->payload, pp->payload_len);
    CHECK_MEM(F.req[2].payload, F.req[2].n, prev->payload, prev->payload_len);
    CHECK_MEM(F.req[3].payload, F.req[3].n, pp->payload, pp->payload_len);
    /* answers: ok -> nothing; refused -> the toast by the glyph tapped; not supported -> nothing; none -> no reply */
    const golden_vec_t *ok = golden_find("media_command_ok_rsp");
    const golden_vec_t *refused = golden_find("media_command_refused_rsp");
    const golden_vec_t *unsupported = golden_find("media_command_not_supported_rsp");
    media_core_answer(F.req[0].slot, M80_KIND_RSP, ok->payload, ok->payload_len);
    CHECK_EQ_INT(F.n_toasts, 0);
    media_core_answer(F.req[1].slot, M80_KIND_RSP, refused->payload, refused->payload_len);
    CHECK_EQ_INT(F.n_toasts, 1);
    CHECK_STR(F.toast[0], "Pause failed: nothing playing");
    media_core_answer(F.req[2].slot, M80_KIND_RSP, unsupported->payload, unsupported->payload_len);
    CHECK_EQ_INT(F.n_toasts, 1);
    media_core_answer(F.req[3].slot, -1, NULL, 0);
    CHECK_EQ_INT(F.n_toasts, 2);
    CHECK_STR(F.toast[1], "Play failed: no reply");
    media_core_answer(F.req[3].slot, -1, NULL, 0);               /* a second answer to a freed slot: nothing */
    CHECK_EQ_INT(F.n_toasts, 2);
    /* all answered: four may fly again */
    for (int i = 0; i < 4; i++) CHECK(media_core_press(MEDIA_CMD_NEXT, false));
    CHECK(!media_core_press(MEDIA_CMD_NEXT, false));
    /* not sent (the link refuses: no free request slot, no link): "no reply" at once, the slots freed */
    F.refuse_requests = true;
    media_core_tick();
    CHECK_EQ_INT(F.n_toasts, 6);
    CHECK_STR(F.toast[5], "Next failed: no reply");
    CHECK(media_core_press(MEDIA_CMD_NEXT, false));
    /* dbg.media counts the COMMANDs sent */
    uint8_t buf[1024];
    m80_cbor_writer_t w;
    m80_cbor_writer_init(&w, buf, sizeof buf);
    media_core_dbg(&w);
    m80_cbor_item_t map = item_of(buf, (size_t)m80_cbor_writer_finish(&w)), v;
    uint64_t n = 0;
    CHECK(m80_cbor_map_get(map, "commands", &v) && m80_cbor_get_uint(v, &n));
    CHECK_EQ_INT(n, 4);
}

/* ------------------------------------------------------------------------------------------------ the cover */
static void test_media_full_needs_both_files(void)
{
    fake_setup();
    pl_t p;
    /* neither file: no_artwork */
    pl_begin(&p);
    full_keys(&p);
    CHECK_EQ_INT(state(pl_end(&p), NULL), 0);
    CHECK_EQ_INT(cur()->shown, MEDIA_FORM_NO_ARTWORK);
    CHECK(!cur()->cover_ok && !cur()->bg_ok && cur()->cover_buf == -1);
    /* the cover only */
    fake_add_file(COVER, true, false);
    pl_begin(&p);
    full_keys(&p);
    CHECK_EQ_INT(state(pl_end(&p), NULL), 0);
    CHECK_EQ_INT(cur()->shown, MEDIA_FORM_NO_ARTWORK);
    CHECK(cur()->cover_ok && !cur()->bg_ok && cur()->cover_buf == -1);
    /* the background only (the cover file is no 84 x 84 fmt 0 image) */
    fake_setup();
    fake_add_file(COVER, false, false);
    fake_add_file(BG, false, true);
    pl_begin(&p);
    full_keys(&p);
    CHECK_EQ_INT(state(pl_end(&p), NULL), 0);
    CHECK_EQ_INT(cur()->shown, MEDIA_FORM_NO_ARTWORK);
    CHECK(!cur()->cover_ok && cur()->bg_ok);
    /* both: full */
    fake_setup();
    fake_add_file(COVER, true, false);
    fake_add_file(BG, false, true);
    pl_begin(&p);
    full_keys(&p);
    CHECK_EQ_INT(state(pl_end(&p), NULL), 0);
    CHECK_EQ_INT(cur()->shown, MEDIA_FORM_FULL);
    CHECK(cur()->cover_ok && cur()->bg_ok && cur()->cover_buf == 0);
    /* full without a cover key: not usable */
    pl_begin(&p);
    m80_cbor_kv_text(&p.w, "form", "full");
    m80_cbor_kv_uint(&p.w, "track", 7);
    m80_cbor_kv_bytes(&p.w, "bg", BG, MEDIA_HASH);
    CHECK_EQ_INT(state(pl_end(&p), NULL), 0);
    CHECK_EQ_INT(cur()->shown, MEDIA_FORM_NO_ARTWORK);
}

/* The widget's buffer is never loaded into; the same cover is not read twice; the LVGL side takes each state once. */
static void test_media_cover_buffers(void)
{
    fake_setup();
    uint8_t c2[MEDIA_HASH], c3[MEDIA_HASH];
    memcpy(c2, COVER, MEDIA_HASH), c2[0] = 0xC2;
    memcpy(c3, COVER, MEDIA_HASH), c3[0] = 0xC3;
    fake_add_file(COVER, true, false);
    fake_add_file(c2, true, false);
    fake_add_file(c3, true, false);
    fake_add_file(BG, false, true);
    media_state_t ui;
    media_state_absent(&ui);
    uint32_t gen = 0;
    CHECK(media_core_take(&ui, &gen));                           /* the first: absent */
    CHECK(!media_core_take(&ui, &gen));                          /* nothing new */
    CHECK_EQ_INT(media_core_pinned(), -1);
    pl_t p;
    pl_begin(&p);
    full_keys(&p);
    CHECK_EQ_INT(state(pl_end(&p), NULL), 0);                    /* COVER into buffer 0 */
    CHECK_EQ_INT(F.last_load_buf, 0);
    CHECK(media_core_take(&ui, &gen));
    CHECK_EQ_INT(ui.cover_buf, 0);
    CHECK_EQ_INT(media_core_pinned(), 0);
    /* a second track: into buffer 1 (the widget draws from 0) */
    full_with(&p, 8, c2);
    CHECK_EQ_INT(state(pl_end(&p), NULL), 0);
    CHECK_EQ_INT(F.last_load_buf, 1);
    CHECK_EQ_INT(cur()->cover_buf, 1);
    /* not taken yet: a third track goes into buffer 1 again (0 is still pinned); the untaken second state is gone */
    full_with(&p, 9, c3);
    CHECK_EQ_INT(state(pl_end(&p), NULL), 0);
    CHECK_EQ_INT(F.last_load_buf, 1);
    CHECK(media_core_take(&ui, &gen));
    CHECK_EQ_INT(ui.track, 9);
    CHECK_EQ_INT(ui.cover_buf, 1);
    CHECK_EQ_INT(media_core_pinned(), 1);
    /* the first cover again: still in buffer 0, not read again */
    const int loads = F.cover_loads[0] + F.cover_loads[1];
    pl_begin(&p);
    full_keys(&p);
    CHECK_EQ_INT(state(pl_end(&p), NULL), 0);
    CHECK_EQ_INT(F.cover_loads[0] + F.cover_loads[1], loads);
    CHECK_EQ_INT(cur()->cover_buf, 0);
    CHECK(media_core_take(&ui, &gen));
    CHECK_EQ_INT(media_core_pinned(), 0);
    /* a state without a cover keeps the pin (the old cover may still be on screen until Home rebuilds) */
    CHECK_EQ_INT(state_vec("media_state_transport_req"), 0);
    CHECK(media_core_take(&ui, &gen));
    CHECK_EQ_INT(media_core_pinned(), 0);
    full_with(&p, 10, c2);
    CHECK_EQ_INT(state(pl_end(&p), NULL), 0);
    CHECK_EQ_INT(cur()->cover_buf, 1);                           /* c2 into buffer 1 (0 is pinned) */
    full_with(&p, 11, c3);
    CHECK_EQ_INT(state(pl_end(&p), NULL), 0);
    CHECK_EQ_INT(F.last_load_buf, 1);                            /* never 0 while pinned */
}

/* ------------------------------------------------------------------------------------------------ HELLO, link */
static void test_media_hello_and_link_loss_discard(void)
{
    fake_setup();
    CHECK_EQ_INT(state_vec("media_state_paused_req"), 0);
    media_state_t ui;
    uint32_t gen = 0;
    CHECK(media_core_take(&ui, &gen));
    CHECK_EQ_INT(ui.shown, MEDIA_FORM_NO_ARTWORK);
    media_core_hello();
    CHECK_EQ_INT(cur()->form, MEDIA_FORM_ABSENT);
    CHECK(media_core_take(&ui, &gen));
    CHECK_EQ_INT(ui.shown, MEDIA_FORM_ABSENT);
    /* linked: the tick keeps it; the link lost: discarded */
    CHECK_EQ_INT(state_vec("media_state_transport_req"), 0);
    media_core_tick();
    CHECK_EQ_INT(cur()->form, MEDIA_FORM_TRANSPORT);
    F.linked = false;
    media_core_tick();
    CHECK_EQ_INT(cur()->form, MEDIA_FORM_ABSENT);
    CHECK(media_core_take(&ui, &gen));
    CHECK_EQ_INT(ui.shown, MEDIA_FORM_ABSENT);
}

/* ------------------------------------------------------------------------------------------------ the cache */
static void name_of(int i, char out[2 * MEDIA_HASH + 1])
{
    uint8_t sha[MEDIA_HASH];
    memset(sha, 0x11, MEDIA_HASH);
    sha[0] = (uint8_t)i;
    sha[1] = (uint8_t)(0xE0 + i / 256);
    fake_hex(sha, out);
}

static void test_media_cache_clear_at_start(void)
{
    fake_setup();
    char n[65];
    for (int i = 0; i < 30; i++) name_of(i, n), fake_dir_add(n);
    fake_dir_add("notes.txt");
    CHECK_EQ_INT(media_core_cache_clear(), 31);
    CHECK_EQ_INT(F.n_dir, 0);
    F.no_folder = true;                                          /* no folder (no card): nothing */
    CHECK_EQ_INT(media_core_cache_clear(), 0);
}

/* 70 files and a new track: 48 remain, the current state's two among them; the 16 last states' files are kept. */
static void test_media_cache_trim(void)
{
    fake_setup();
    fake_add_file(COVER, true, false);
    fake_add_file(BG, false, true);
    char n[65], cover_hex[65], bg_hex[65];
    fake_hex(COVER, cover_hex);
    fake_hex(BG, bg_hex);
    for (int i = 0; i < 34; i++) name_of(i, n), fake_dir_add(n);
    fake_dir_add(cover_hex);                                     /* the current state's two, in the middle */
    fake_dir_add(bg_hex);
    for (int i = 34; i < 68; i++) name_of(i, n), fake_dir_add(n);
    CHECK_EQ_INT(F.n_dir, 70);
    pl_t p;
    pl_begin(&p);
    full_keys(&p);
    CHECK_EQ_INT(state(pl_end(&p), NULL), 0);                    /* a new track (7) */
    CHECK_EQ_INT(F.n_dir, 70);                                   /* answered first: the clean-up at the tick */
    media_core_tick();
    CHECK_EQ_INT(F.n_dir, 48);
    CHECK(fake_dir_has(cover_hex) && fake_dir_has(bg_hex));
    name_of(0, n);
    CHECK(!fake_dir_has(n));                                     /* directory order: the first went first */
    name_of(67, n);
    CHECK(fake_dir_has(n));
    /* the same track again: no clean-up, whatever the count */
    for (int i = 100; i < 120; i++) name_of(i, n), fake_dir_add(n);
    pl_begin(&p);
    full_keys(&p);
    CHECK_EQ_INT(state(pl_end(&p), NULL), 0);
    media_core_tick();
    CHECK_EQ_INT(F.n_dir, 68);
    /* 64 files and a new track: nothing; 65: down to 48 */
    while (F.n_dir > 64) fake_remove(F.dir[F.n_dir - 1]);
    CHECK_EQ_INT(state_vec("media_state_transport_req"), 0);
    media_core_tick();
    CHECK_EQ_INT(F.n_dir, 64);
    name_of(200, n);
    fake_dir_add(n);
    CHECK_EQ_INT(state_vec("media_state_transport_bare_req"), 0);
    media_core_tick();
    CHECK_EQ_INT(F.n_dir, 48);
    CHECK(fake_dir_has(cover_hex) && fake_dir_has(bg_hex));     /* referred to by a state of the last 16 */
    /* 16 states later the first one's files are no longer kept */
    for (int k = 0; k < 16; k++)
        CHECK_EQ_INT(state_vec(k % 2 ? "media_state_transport_req" : "media_state_absent_req"), 0);
    for (int i = 300; i < 317; i++) name_of(i, n), fake_dir_add(n);
    CHECK_EQ_INT(F.n_dir, 65);
    CHECK_EQ_INT(media_core_cache_trim(), 17);
    CHECK_EQ_INT(F.n_dir, 48);
    CHECK(!fake_dir_has(cover_hex));                             /* (they were early in directory order) */
}

/* ------------------------------------------------------------------------------------------------ dbg.media */
static void test_media_dbg(void)
{
    fake_setup();
    fake_add_file(COVER, true, false);
    fake_add_file(BG, false, true);
    char n[65];
    name_of(1, n);
    fake_dir_add(n);
    pl_t p;
    pl_begin(&p);
    full_keys(&p);
    m80_cbor_put_text(&p.w, "can");
    m80_cbor_array_begin(&p.w);
    m80_cbor_put_text(&p.w, "next");
    m80_cbor_put_text(&p.w, "previous");
    m80_cbor_array_end(&p.w);
    CHECK_EQ_INT(state(pl_end(&p), NULL), 0);
    F.clock.mono_ms += 2500;                                     /* no ts_ms, clock invalid: from receipt */
    uint8_t buf[1024];
    m80_cbor_writer_t w;
    m80_cbor_writer_init(&w, buf, sizeof buf);
    media_core_dbg(&w);
    const int len = m80_cbor_writer_finish(&w);
    CHECK(len > 0);
    m80_cbor_item_t map = item_of(buf, (size_t)len), v;
    char t[80];
    uint64_t u;
    bool b;
    CHECK(m80_cbor_map_get(map, "form", &v) && m80_cbor_get_text_buf(v, t, sizeof t));
    CHECK_STR(t, "full");
    CHECK(m80_cbor_map_get(map, "shown", &v) && m80_cbor_get_text_buf(v, t, sizeof t));
    CHECK_STR(t, "full");
    CHECK(m80_cbor_map_get(map, "track", &v) && m80_cbor_get_uint(v, &u) && u == 7);
    CHECK(m80_cbor_map_get(map, "playing", &v) && m80_cbor_get_bool(v, &b) && b);
    CHECK(m80_cbor_map_get(map, "can", &v) && m80_cbor_count(v) == 2);   /* in the order previous, next */
    m80_cbor_item_t e;
    CHECK(m80_cbor_array_at(v, 0, &e) && m80_cbor_get_text_buf(e, t, sizeof t));
    CHECK_STR(t, "previous");
    CHECK(m80_cbor_map_get(map, "app", &v) && m80_cbor_type(v) == M80_CBOR_SIMPLE);   /* null */
    CHECK(m80_cbor_map_get(map, "elapsed_ms", &v) && m80_cbor_get_uint(v, &u) && u == 63500);
    CHECK(m80_cbor_map_get(map, "dur_ms", &v) && m80_cbor_get_uint(v, &u) && u == 480000);
    CHECK(m80_cbor_map_get(map, "rate", &v) && m80_cbor_get_uint(v, &u) && u == 1000);
    char hex[65];
    fake_hex(COVER, hex);
    CHECK(m80_cbor_map_get(map, "cover", &v) && m80_cbor_get_text_buf(v, t, sizeof t));
    CHECK_STR(t, hex);
    CHECK(m80_cbor_map_get(map, "cover_ok", &v) && m80_cbor_get_bool(v, &b) && b);
    CHECK(m80_cbor_map_get(map, "bg_ok", &v) && m80_cbor_get_bool(v, &b) && b);
    CHECK(m80_cbor_map_get(map, "states", &v) && m80_cbor_get_uint(v, &u) && u == 1);
    CHECK(m80_cbor_map_get(map, "commands", &v) && m80_cbor_get_uint(v, &u) && u == 0);
    CHECK(m80_cbor_map_get(map, "cache_files", &v) && m80_cbor_get_uint(v, &u) && u == 1);
    static const char *const KEYS[] = {"form", "shown", "track", "playing", "can", "title", "artist", "source", "app",
                                       "dur_ms", "elapsed_ms", "rate", "cover", "bg", "cover_ok", "bg_ok", "states",
                                       "commands", "cache_files"};
    CHECK_EQ_INT(m80_cbor_count(map), (int)(sizeof KEYS / sizeof KEYS[0]));
    for (size_t i = 0; i < sizeof KEYS / sizeof KEYS[0]; i++) CHECK(m80_cbor_map_get(map, KEYS[i], &v));
    /* absent: nulls */
    media_core_hello();
    m80_cbor_writer_init(&w, buf, sizeof buf);
    media_core_dbg(&w);
    map = item_of(buf, (size_t)m80_cbor_writer_finish(&w));
    CHECK(m80_cbor_map_get(map, "form", &v) && m80_cbor_get_text_buf(v, t, sizeof t));
    CHECK_STR(t, "absent");
    CHECK(m80_cbor_map_get(map, "can", &v) && m80_cbor_type(v) == M80_CBOR_SIMPLE);
    CHECK(m80_cbor_map_get(map, "playing", &v) && m80_cbor_type(v) == M80_CBOR_SIMPLE);
    CHECK(m80_cbor_map_get(map, "track", &v) && m80_cbor_get_uint(v, &u) && u == 0);
}

TT_SUITE(run_media_tests, 1000)
{
    RUN(test_media_fixture_states_apply);
    RUN(test_media_ill_typed_keys_keep_the_previous_state);
    RUN(test_media_unknown_form_is_absent);
    RUN(test_media_text_limits);
    RUN(test_media_rate_cover_can_rules);
    RUN(test_media_extrapolation);
    RUN(test_media_ticker);
    RUN(test_media_times_and_bar);
    RUN(test_media_glyphs);
    RUN(test_media_answer_toasts);
    RUN(test_media_commands);
    RUN(test_media_full_needs_both_files);
    RUN(test_media_cover_buffers);
    RUN(test_media_hello_and_link_loss_discard);
    RUN(test_media_cache_clear_at_start);
    RUN(test_media_cache_trim);
    RUN(test_media_dbg);
    media_core_init(NULL);
}
