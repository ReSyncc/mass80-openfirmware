/*
 * Host unit tests of home's portable core (home_core.c; docs/contracts/home/README.md "Acceptance tests", firmware):
 * every fixtures/section_*.json decodes to what it says, every row of "Reading" (never a crash, the table's result),
 * every row of the stacking table, every case of fixtures/strip_format.json, the chip's name and cut, the dates.
 * make -C firmware/test/host test (ASan + UBSan).
 */
#include <string.h>
#include "tiny_test.h"
#include "home_core.h"
#include "home_fixtures.h"
#include "m80_cbor.h"
#include "stats_core.h"   /* the gaps1 contract's stat ids, which the strip's keys are (decision H4) */

/* What Home shows of a section, as the screen derives it: media, and the stats entries that are usable strips (the
 * only kind registered in these tests besides media; an unregistered kind takes no room). */
static int strips_of(const home_section_t *s, int cols[][HOME_STRIP_COLS], int max)
{
    int n = 0;
    for (int i = 0; i < s->n && n < max; i++) {
        if (strcmp(s->entry[i].kind, "stats") != 0) continue;
        if (home_strip_cols(home_entry_bytes(s, i), s->entry[i].len, cols[n])) n++;
    }
    return n;
}

static void read_bytes(const uint8_t *b, size_t n, home_section_t *s) { home_section_read(HOME_IN_PRESENT, b, n, s); }

/* ------------------------------------------------------------------------------------------------ fixtures */
static void test_home_section_fixtures(void)
{
    for (size_t i = 0; i < HOME_FIX_SECTIONS_N; i++) {
        const home_fix_section_t *f = &HOME_FIX_SECTIONS[i];
        home_section_t s;
        read_bytes(f->cbor, f->len, &s);
        if (s.status != HOME_SEC_PRESENT) fprintf(stderr, "  %s\n", f->name);
        CHECK_EQ_INT(s.status, HOME_SEC_PRESENT);
        CHECK_EQ_INT(s.media, f->media);
        int cols[8][HOME_STRIP_COLS];
        const int n = strips_of(&s, cols, 8);
        CHECK_EQ_INT(n, f->n);
        for (int k = 0; k < n; k++)
            for (int c = 0; c < HOME_STRIP_COLS; c++) CHECK_EQ_INT(cols[k][c], f->cols[k][c]);
    }
}

static void test_home_section_future_keeps_unknown_kinds_as_entries(void)
{
    const home_fix_section_t *f = &HOME_FIX_SECTIONS[3];
    CHECK_STR(f->name, "section_future");
    home_section_t s;
    read_bytes(f->cbor, f->len, &s);
    CHECK_EQ_INT(s.n, 3);                                  /* timer, stats, stats: the registry skips "timer" */
    CHECK_STR(s.entry[0].kind, "timer");
    CHECK_STR(s.entry[1].kind, "stats");
}

static void test_home_strip_format_fixture(void)
{
    for (size_t i = 0; i < HOME_FIX_STRIPS_N; i++) {
        const home_fix_strip_t *f = &HOME_FIX_STRIPS[i];
        const int id = home_stat_parse(f->key, strlen(f->key));
        CHECK(id >= 0);
        char buf[HOME_STRIP_TEXT];
        const bool present = home_strip_value(id, &f->stats, buf, sizeof buf);
        if (strcmp(buf, f->text) != 0) fprintf(stderr, "  case %zu: %s\n", i, f->key);
        CHECK_STR(buf, f->text);
        CHECK_EQ_INT(present, strcmp(f->text, "\xE2\x80\x94") != 0);
        CHECK(strlen(buf) < HOME_STRIP_TEXT);
    }
    char buf[HOME_STRIP_TEXT];
    CHECK(!home_strip_value(HOME_STAT_CPU, NULL, buf, sizeof buf));   /* nothing received yet */
    CHECK_STR(buf, "\xE2\x80\x94");
    const m80_stats_t hot = {.present = M80_STAT_CPU_TEMP | M80_STAT_GPU_TEMP, .cpu_temp = 99999, .gpu_temp = -9999};
    CHECK(home_strip_value(HOME_STAT_CPU_TEMP, &hot, buf, sizeof buf));
    CHECK_STR(buf, "999\xC2\xB0");                         /* clamped to -99 .. 999 */
    CHECK(home_strip_value(HOME_STAT_GPU_TEMP, &hot, buf, sizeof buf));
    CHECK_STR(buf, "-99\xC2\xB0");
    const m80_stats_t over = {.present = M80_STAT_GPU | M80_STAT_GPU_MEM_USED | M80_STAT_GPU_MEM_TOTAL,
                              .gpu = 65535, .gpu_mem_used = 0xFFFFFFFFu, .gpu_mem_total = 1};
    CHECK(home_strip_value(HOME_STAT_GPU, &over, buf, sizeof buf));
    CHECK_STR(buf, "100%");
    CHECK(home_strip_value(HOME_STAT_GPU_MEM, &over, buf, sizeof buf));
    CHECK_STR(buf, "100%");
}

/* ------------------------------------------------------------------------------------------------ reading */
typedef struct {
    m80_cbor_writer_t w;
    uint8_t buf[1400];
} sec_t;

static void sec_begin(sec_t *s) { m80_cbor_writer_init(&s->w, s->buf, sizeof s->buf); }

static void strip_entry(m80_cbor_writer_t *w, const char *a, const char *b, const char *c)
{
    m80_cbor_map_begin(w);
    m80_cbor_kv_text(w, "kind", "stats");
    m80_cbor_put_text(w, "keys");
    m80_cbor_array_begin(w);
    m80_cbor_put_text(w, a);
    m80_cbor_put_text(w, b);
    m80_cbor_put_text(w, c);
    m80_cbor_array_end(w);
    m80_cbor_map_end(w);
}

/* {v: 1, widgets: [<n strips>]} read */
static void read_strips(int n, home_section_t *out)
{
    sec_t s;
    sec_begin(&s);
    m80_cbor_map_begin(&s.w);
    m80_cbor_kv_uint(&s.w, "v", 1);
    m80_cbor_put_text(&s.w, "widgets");
    m80_cbor_array_begin(&s.w);
    for (int i = 0; i < n; i++) strip_entry(&s.w, "cpu", "mem", "cpu_temp");
    m80_cbor_array_end(&s.w);
    m80_cbor_map_end(&s.w);
    const int len = m80_cbor_writer_finish(&s.w);
    read_bytes(s.buf, (size_t)len, out);
}

static void test_home_reading_statuses(void)
{
    home_section_t s;
    home_section_read(HOME_IN_NONE, NULL, 0, &s);
    CHECK_EQ_INT(s.status, HOME_SEC_NONE);
    CHECK(s.media && s.n == 0);
    CHECK_STR(home_sec_status_name(s.status), "none");
    home_section_read(HOME_IN_ABSENT, NULL, 0, &s);
    CHECK_EQ_INT(s.status, HOME_SEC_ABSENT);
    CHECK_STR(home_sec_status_name(s.status), "absent");
    home_section_read(HOME_IN_TOO_LARGE, NULL, 0, &s);
    CHECK_EQ_INT(s.status, HOME_SEC_UNREADABLE);
    CHECK(s.media && s.n == 0);
    home_section_read(HOME_IN_UNREADABLE, NULL, 0, &s);
    CHECK_EQ_INT(s.status, HOME_SEC_UNREADABLE);
    CHECK_STR(home_sec_status_name(s.status), "unreadable");
    static uint8_t big[1025];
    memcpy(big, HOME_FIX_SECTIONS[0].cbor, HOME_FIX_SECTIONS[0].len);
    read_bytes(big, sizeof big, &s);                       /* 1025 bytes: as TOO_LARGE */
    CHECK_EQ_INT(s.status, HOME_SEC_UNREADABLE);
    CHECK(s.media && s.n == 0);
}

static void test_home_reading_malformed_and_version(void)
{
    home_section_t s;
    const uint8_t empty[1] = {0};
    read_bytes(empty, 0, &s);                              /* an empty file */
    CHECK_EQ_INT(s.status, HOME_SEC_MALFORMED);
    CHECK(s.media && s.n == 0);
    const home_fix_section_t *strip = &HOME_FIX_SECTIONS[1];
    for (size_t cut = 1; cut < strip->len; cut++) {        /* every truncation of section_strip */
        read_bytes(strip->cbor, cut, &s);
        CHECK_EQ_INT(s.status, HOME_SEC_MALFORMED);
        CHECK(s.media && s.n == 0);
    }
    const uint8_t array[] = {0x81, 0x01};                  /* [1] at the top */
    read_bytes(array, sizeof array, &s);
    CHECK_EQ_INT(s.status, HOME_SEC_MALFORMED);
    const uint8_t no_v[] = {0xa1, 0x65, 'm', 'e', 'd', 'i', 'a', 0xf4};    /* {media: false} */
    read_bytes(no_v, sizeof no_v, &s);
    CHECK_EQ_INT(s.status, HOME_SEC_MALFORMED);
    CHECK(s.media);                                        /* the defaults, not the file's false */
    const uint8_t v_text[] = {0xa1, 0x61, 'v', 0x61, '1'};                   /* {v: "1"} */
    read_bytes(v_text, sizeof v_text, &s);
    CHECK_EQ_INT(s.status, HOME_SEC_MALFORMED);
    CHECK_STR(home_sec_status_name(s.status), "malformed");
    const uint8_t trailing[] = {0xa1, 0x61, 'v', 0x01, 0x00};                /* {v: 1} and a byte more */
    read_bytes(trailing, sizeof trailing, &s);
    CHECK_EQ_INT(s.status, HOME_SEC_MALFORMED);
    for (uint8_t v = 0; v < 4; v++) {
        if (v == 1) continue;
        const uint8_t sec[] = {0xa2, 0x61, 'v', v, 0x65, 'm', 'e', 'd', 'i', 'a', 0xf4};   /* {v, media: false} */
        read_bytes(sec, sizeof sec, &s);
        CHECK_EQ_INT(s.status, HOME_SEC_VERSION);
        CHECK(s.media && s.n == 0);
        CHECK_STR(home_sec_status_name(s.status), "version");
    }
    const uint8_t v1[] = {0xa1, 0x61, 'v', 0x01};                            /* {v: 1}: the defaults, present */
    read_bytes(v1, sizeof v1, &s);
    CHECK_EQ_INT(s.status, HOME_SEC_PRESENT);
    CHECK(s.media && s.n == 0);
}

static void test_home_reading_keys(void)
{
    home_section_t s;
    sec_t b;
    int len;
    /* media 1 -> true; h12 "yes" ignored; widgets a map -> no strips */
    sec_begin(&b);
    m80_cbor_map_begin(&b.w);
    m80_cbor_kv_uint(&b.w, "v", 1);
    m80_cbor_kv_uint(&b.w, "media", 1);
    m80_cbor_kv_text(&b.w, "h12", "yes");
    m80_cbor_put_text(&b.w, "widgets");
    m80_cbor_map_begin(&b.w);
    m80_cbor_kv_text(&b.w, "kind", "stats");
    m80_cbor_map_end(&b.w);
    m80_cbor_map_end(&b.w);
    len = m80_cbor_writer_finish(&b.w);
    read_bytes(b.buf, (size_t)len, &s);
    CHECK_EQ_INT(s.status, HOME_SEC_PRESENT);
    CHECK(s.media);
    CHECK_EQ_INT(s.n, 0);
    /* media false, h12 true and an unknown key: media off, nothing else changes */
    sec_begin(&b);
    m80_cbor_map_begin(&b.w);
    m80_cbor_kv_uint(&b.w, "v", 1);
    m80_cbor_kv_bool(&b.w, "media", false);
    m80_cbor_kv_bool(&b.w, "h12", true);
    m80_cbor_kv_text(&b.w, "other", "x");
    m80_cbor_map_end(&b.w);
    len = m80_cbor_writer_finish(&b.w);
    read_bytes(b.buf, (size_t)len, &s);
    CHECK_EQ_INT(s.status, HOME_SEC_PRESENT);
    CHECK(!s.media);
    /* 9 entries: the first 8 are considered */
    read_strips(9, &s);
    CHECK_EQ_INT(s.n, 8);
    read_strips(3, &s);
    CHECK_EQ_INT(s.n, 3);
    read_strips(0, &s);
    CHECK_EQ_INT(s.n, 0);
}

static void test_home_reading_entries(void)
{
    home_section_t s;
    sec_t b;
    sec_begin(&b);
    m80_cbor_map_begin(&b.w);
    m80_cbor_kv_uint(&b.w, "v", 1);
    m80_cbor_put_text(&b.w, "widgets");
    m80_cbor_array_begin(&b.w);
    m80_cbor_put_uint(&b.w, 7);                            /* an entry 7 -> skipped */
    m80_cbor_map_begin(&b.w);                              /* a kind 3 -> skipped */
    m80_cbor_kv_uint(&b.w, "kind", 3);
    m80_cbor_map_end(&b.w);
    m80_cbor_map_begin(&b.w);                              /* a kind "timer" -> an entry the registry skips */
    m80_cbor_kv_text(&b.w, "kind", "timer");
    m80_cbor_map_end(&b.w);
    m80_cbor_map_begin(&b.w);                              /* keys a text -> the strip is skipped */
    m80_cbor_kv_text(&b.w, "kind", "stats");
    m80_cbor_kv_text(&b.w, "keys", "cpu");
    m80_cbor_map_end(&b.w);
    m80_cbor_map_begin(&b.w);                              /* 2 keys -> the third column empty */
    m80_cbor_kv_text(&b.w, "kind", "stats");
    m80_cbor_put_text(&b.w, "keys");
    m80_cbor_array_begin(&b.w);
    m80_cbor_put_text(&b.w, "gpu");
    m80_cbor_put_text(&b.w, "mem");
    m80_cbor_array_end(&b.w);
    m80_cbor_map_end(&b.w);
    m80_cbor_map_begin(&b.w);                              /* 4 keys -> the fourth ignored; a key 5, "net_up" */
    m80_cbor_kv_text(&b.w, "kind", "stats");
    m80_cbor_kv_uint(&b.w, "x", 1);                        /* (and a key of its own, ignored) */
    m80_cbor_put_text(&b.w, "keys");
    m80_cbor_array_begin(&b.w);
    m80_cbor_put_uint(&b.w, 5);
    m80_cbor_put_text(&b.w, "net_up");
    m80_cbor_put_text(&b.w, "gpu_temp");
    m80_cbor_put_text(&b.w, "cpu");
    m80_cbor_array_end(&b.w);
    m80_cbor_map_end(&b.w);
    m80_cbor_map_begin(&b.w);                              /* no keys -> skipped */
    m80_cbor_kv_text(&b.w, "kind", "stats");
    m80_cbor_map_end(&b.w);
    m80_cbor_map_begin(&b.w);                              /* net: a known stat id, but not a strip's */
    m80_cbor_kv_text(&b.w, "kind", "stats");
    m80_cbor_put_text(&b.w, "keys");
    m80_cbor_array_begin(&b.w);
    m80_cbor_put_text(&b.w, "net");
    m80_cbor_put_text(&b.w, "gpu_mem");
    m80_cbor_put_text(&b.w, "cpu_temp");
    m80_cbor_array_end(&b.w);
    m80_cbor_map_end(&b.w);
    m80_cbor_array_end(&b.w);
    m80_cbor_map_end(&b.w);
    const int len = m80_cbor_writer_finish(&b.w);
    CHECK(len > 0);
    read_bytes(b.buf, (size_t)len, &s);
    CHECK_EQ_INT(s.status, HOME_SEC_PRESENT);
    CHECK_EQ_INT(s.n, 6);                                  /* the maps with a text kind */
    CHECK_STR(s.entry[0].kind, "timer");
    int cols[8][HOME_STRIP_COLS];
    CHECK_EQ_INT(strips_of(&s, cols, 8), 3);
    const int want[3][3] = {{HOME_STAT_GPU, HOME_STAT_MEM, -1},
                            {-1, -1, HOME_STAT_GPU_TEMP},
                            {-1, HOME_STAT_GPU_MEM, HOME_STAT_CPU_TEMP}};
    for (int k = 0; k < 3; k++)
        for (int c = 0; c < 3; c++) CHECK_EQ_INT(cols[k][c], want[k][c]);
    int one[HOME_STRIP_COLS];
    CHECK(!home_strip_cols(home_entry_bytes(&s, 1), s.entry[1].len, one));   /* keys a text */
    CHECK(!home_strip_cols(NULL, 0, one));
    const uint8_t seven[] = {0x07};
    CHECK(!home_strip_cols(seven, 1, one));
}

static void test_home_reading_never_crashes(void)
{
    /* every byte of every fixture flipped, and random garbage: only a status, never a fault (ASan/UBSan) */
    home_section_t s;
    for (size_t i = 0; i < HOME_FIX_SECTIONS_N; i++) {
        const home_fix_section_t *f = &HOME_FIX_SECTIONS[i];
        uint8_t b[400];
        for (size_t at = 0; at < f->len; at++) {
            memcpy(b, f->cbor, f->len);
            b[at] ^= 0xFF;
            read_bytes(b, f->len, &s);
            CHECK(s.status >= HOME_SEC_PRESENT && s.n <= HOME_ENTRIES_MAX);
            int cols[8][HOME_STRIP_COLS];
            strips_of(&s, cols, 8);
        }
    }
    unsigned seed = 0x1234;
    uint8_t g[64];
    for (int round = 0; round < 2000; round++) {
        size_t n = tt_rand(&seed) % sizeof g;
        for (size_t i = 0; i < n; i++) g[i] = (uint8_t)tt_rand(&seed);
        read_bytes(g, n, &s);
        CHECK(s.n <= HOME_ENTRIES_MAX);
    }
}

static void test_home_section_equal(void)
{
    home_section_t a, b;
    read_bytes(HOME_FIX_SECTIONS[1].cbor, HOME_FIX_SECTIONS[1].len, &a);
    read_bytes(HOME_FIX_SECTIONS[1].cbor, HOME_FIX_SECTIONS[1].len, &b);
    CHECK(home_section_equal(&a, &b));
    read_bytes(HOME_FIX_SECTIONS[2].cbor, HOME_FIX_SECTIONS[2].len, &b);
    CHECK(!home_section_equal(&a, &b));
    home_section_read(HOME_IN_NONE, NULL, 0, &a);
    home_section_read(HOME_IN_ABSENT, NULL, 0, &b);
    CHECK(!home_section_equal(&a, &b));                    /* (the status differs; what Home shows does not) */
}

/* ------------------------------------------------------------------------------------------------ stacking */
static void stack(const int *h, int n, const int *want_y)
{
    int y[8];
    int placed = home_stack(h, n, y), want_n = 0;
    for (int i = 0; i < n; i++) {
        if (want_y[i] >= 0) want_n++;
        if (y[i] != want_y[i]) fprintf(stderr, "  panel %d: y %d, want %d\n", i, y[i], want_y[i]);
        CHECK_EQ_INT(y[i], want_y[i]);
    }
    CHECK_EQ_INT(placed, want_n);
}

static void test_home_stacking_table(void)
{
    /* design/components/keyboard/widget-panel.md and the contract's "Widgets shown"; fake heights 0, 84, 188, 220 */
    stack((const int[]){220}, 1, (const int[]){132});                                  /* media 132-352 */
    stack((const int[]){188}, 1, (const int[]){132});                                  /* transport only 132-320 */
    stack((const int[]){220, 84}, 2, (const int[]){132, 364});                         /* + 364-448 */
    stack((const int[]){188, 84}, 2, (const int[]){132, 332});                         /* + 332-416 */
    stack((const int[]){84}, 1, (const int[]){132});                                   /* 132-216 */
    stack((const int[]){84, 84}, 2, (const int[]){132, 228});                          /* + 228-312 */
    stack((const int[]){84, 84, 84}, 3, (const int[]){132, 228, 324});                /* + 324-408 */
    stack((const int[]){220, 84, 84, 84}, 4, (const int[]){132, 364, -1, -1});        /* media, the first strip */
    stack((const int[]){188, 84, 84, 84}, 4, (const int[]){132, 332, -1, -1});
    stack((const int[]){0, 84, 84}, 3, (const int[]){-1, 132, 228});                  /* a 0 takes no room */
    stack((const int[]){84, 0, 84}, 3, (const int[]){132, -1, 228});
    stack((const int[]){220, 220}, 2, (const int[]){132, -1});                         /* two large do not fit */
    stack((const int[]){220, 220, 84}, 3, (const int[]){132, -1, -1});                 /* ... nor anything after */
    stack((const int[]){0, 0}, 2, (const int[]){-1, -1});
    stack((const int[]){84, 84, 84, 84}, 4, (const int[]){132, 228, 324, -1});        /* a fourth would end at 504 */
}

/* ------------------------------------------------------------------------------------------------ ids */
static void test_home_strip_ids(void)
{
    const char *const keys[] = {"cpu", "gpu", "mem", "gpu_mem", "cpu_temp", "gpu_temp"};
    const char *const labels[] = {"CPU", "GPU", "MEM", "GPU MEM", "TEMP", "GPU TEMP"};
    const int hues[] = {6, 7, 4, 7, 1, 1};                 /* blue, purple, green, purple, red, red */
    for (int i = 0; i < HOME_STAT_COUNT; i++) {
        const home_stat_info_t *x = home_stat_info(i);
        CHECK(x != NULL);
        CHECK_STR(x->key, keys[i]);
        CHECK_STR(x->label, labels[i]);
        CHECK_EQ_INT(x->hue, hues[i]);
        CHECK_EQ_INT(home_stat_parse(keys[i], strlen(keys[i])), i);
        CHECK(stats_id_parse(keys[i], strlen(keys[i])) >= 0);   /* the gaps1 contract's stat id of the same name */
    }
    CHECK(home_stat_info(-1) == NULL && home_stat_info(HOME_STAT_COUNT) == NULL);
    CHECK_EQ_INT(home_stat_parse("net", 3), -1);           /* a stat id, but not offered in a strip (H4) */
    CHECK(stats_id_parse("net", 3) >= 0);
    CHECK_EQ_INT(home_stat_parse("net_up", 6), -1);
    CHECK_EQ_INT(home_stat_parse("cpu ", 4), -1);
    CHECK_EQ_INT(home_stat_parse(NULL, 0), -1);
    CHECK_EQ_INT(home_strip_stale_ms(1000), 3000);
    CHECK_EQ_INT(home_strip_stale_ms(250), 3000);
    CHECK_EQ_INT(home_strip_stale_ms(5000), 15000);
    CHECK_EQ_INT(home_strip_stale_ms(60000), 180000);
    for (uint32_t ms = 250; ms <= 60000; ms += 250) CHECK_EQ_INT(home_strip_stale_ms(ms), stats_stale_ms(ms));
}

/* ------------------------------------------------------------------------------------------------ chip */
/* Geist Mono at mono-s: 8 px per character and 1 px of tracking between characters (a UTF-8 sequence is one) */
static int mono_w(void *ctx, const char *s, size_t n)
{
    (void)ctx;
    int chars = 0;
    for (size_t i = 0; i < n; i++)
        if (((unsigned char)s[i] & 0xC0) != 0x80) chars++;
    return chars ? chars * 9 - 1 : 0;
}

static void test_home_chip_name(void)
{
    char b[HOME_CHIP_TEXT];
    home_chip_name("Studio Mac", "other", b, sizeof b);
    CHECK_STR(b, "STUDIO MAC");
    home_chip_name("", "Alex's mbp-2", b, sizeof b);
    CHECK_STR(b, "ALEX'S MBP-2");
    home_chip_name(NULL, NULL, b, sizeof b);
    CHECK_STR(b, "COMPUTER");
    home_chip_name("", "", b, sizeof b);
    CHECK_STR(b, "COMPUTER");
    home_chip_name("caf\xC3\xA9 \xC3\xA9t\xC3\xA9", NULL, b, sizeof b);   /* other bytes kept */
    CHECK_STR(b, "CAF\xC3\xA9 \xC3\xA9T\xC3\xA9");
    char small[4];
    home_chip_name("abcdef", NULL, small, sizeof small);
    CHECK_STR(small, "ABC");
}

static void test_home_chip_cut(void)
{
    char b[HOME_CHIP_TEXT + 4];
    CHECK_EQ_INT(home_cut("STUDIO MAC", 89, mono_w, NULL, b, sizeof b), 89);       /* fits: unchanged */
    CHECK_STR(b, "STUDIO MAC");
    /* one px short: the longest start with "..." that fits; a space before the cut is dropped */
    CHECK_EQ_INT(home_cut("STUDIO MAC", 88, mono_w, NULL, b, sizeof b), 80);
    CHECK_STR(b, "STUDIO...");                             /* not "STUDIO ..." */
    CHECK_EQ_INT(home_cut("STUDIO MACINTOSH", 98, mono_w, NULL, b, sizeof b), 98);
    CHECK_STR(b, "STUDIO M...");
    home_cut("ABCDEFGHIJ", 30, mono_w, NULL, b, sizeof b);
    CHECK_STR(b, "...");                                   /* nothing fits but the dots */
    home_cut("\xC3\xA9\xC3\xA9\xC3\xA9\xC3\xA9\xC3\xA9", 35, mono_w, NULL, b, sizeof b);
    CHECK_STR(b, "\xC3\xA9...");                           /* whole UTF-8 characters only */
    /* a 48-byte name in the idle chip's 448 px (dot 8 + gap 8 = 16): 48 x 9 - 1 = 431 fits */
    const char *n48 = "ABCDEFGHIJKLMNOPQRSTUVWXYZABCDEFGHIJKLMNOPQRSTUV";
    CHECK_EQ_INT(home_cut(n48, 448 - 16, mono_w, NULL, b, sizeof b), 431);
    CHECK_STR(b, n48);
    /* with the corner item: 288 - 16 = 272 px -> 27 characters and "..." (30 x 9 - 1 = 269) */
    CHECK_EQ_INT(home_cut(n48, 288 - 16, mono_w, NULL, b, sizeof b), 269);
    CHECK_STR(b, "ABCDEFGHIJKLMNOPQRSTUVWXYZA...");
    home_cut("", 10, mono_w, NULL, b, sizeof b);
    CHECK_STR(b, "");
}

/* ------------------------------------------------------------------------------------------------ dates */
static void test_home_dates(void)
{
    char b[48];
    struct tm t = {.tm_year = 126, .tm_mon = 10, .tm_mday = 12, .tm_wday = 4, .tm_hour = 10, .tm_min = 41};
    home_date_long(&t, b, sizeof b);
    CHECK_STR(b, "THURSDAY 12 NOVEMBER");
    home_date_short(&t, b, sizeof b);
    CHECK_STR(b, "THU 12 NOV");
    t = (struct tm){.tm_mon = 8, .tm_mday = 3, .tm_wday = 3};
    home_date_long(&t, b, sizeof b);
    CHECK_STR(b, "WEDNESDAY 3 SEPTEMBER");                 /* no leading zero on the day */
    home_date_short(&t, b, sizeof b);
    CHECK_STR(b, "WED 3 SEP");
    t = (struct tm){.tm_mon = 4, .tm_mday = 31, .tm_wday = 0};
    home_date_short(&t, b, sizeof b);
    CHECK_STR(b, "SUN 31 MAY");
}

TT_SUITE(run_home_tests, 1000)
{
    RUN(test_home_section_fixtures);
    RUN(test_home_section_future_keeps_unknown_kinds_as_entries);
    RUN(test_home_strip_format_fixture);
    RUN(test_home_reading_statuses);
    RUN(test_home_reading_malformed_and_version);
    RUN(test_home_reading_keys);
    RUN(test_home_reading_entries);
    RUN(test_home_reading_never_crashes);
    RUN(test_home_section_equal);
    RUN(test_home_stacking_table);
    RUN(test_home_strip_ids);
    RUN(test_home_chip_name);
    RUN(test_home_chip_cut);
    RUN(test_home_dates);
}
