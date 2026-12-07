/*
 * The theme.cbor decoder (theme_section.c) against the contract's fixtures (docs/contracts/theme/fixtures, as the
 * generated theme_fixtures.h) and every row of "Device behaviour when reading the section".
 */
#include <string.h>
#include "tiny_test.h"
#include "theme_test_util.h"

static uint8_t g_buf[THEME_SECTION_MAX + 64];
static theme_section_t g_s;

static const ui_builtin_theme_t *graphite(void) { return &UI_BUILTIN_THEMES[UI_BUILTIN_THEME_DEFAULT]; }

static void decode_spec(const sec_spec_t *spec)
{
    size_t n = sec_build(spec, g_buf, sizeof g_buf);
    theme_section_decode(g_buf, n, &g_s);
}

/* the section was not used: the default theme, nothing else */
static int is_default_only(theme_why_t why)
{
    ui_theme_t d;
    theme_default(&d);
    return g_s.why == why && memcmp(&g_s.top, &d, sizeof d) == 0 && g_s.colors == 0 && g_s.n_alt == 0 &&
           g_s.n_wp == 0 && g_s.wp_ok == 0 && g_s.wp_rotate_s == 0;
}

/* ------------------------------------------------------------------------------------------------ fixtures */

static void test_section_fixtures_decode_to_their_resolved_themes(void)
{
    CHECK_EQ_INT(THEME_FX_SECTION_COUNT, 5);
    for (int i = 0; i < THEME_FX_SECTION_COUNT; i++) {
        const theme_fx_section_t *f = &THEME_FX_SECTIONS[i];
        theme_section_decode(f->cbor, f->cbor_len, &g_s);
        CHECK_EQ_INT(g_s.why, THEME_WHY_NONE);
        CHECK_STR(g_s.top.id, f->id);
        CHECK_EQ_INT(g_s.top.scheme, f->scheme);
        CHECK_MEM(g_s.top.sw, 4, f->sw, 4);
        CHECK_MEM(g_s.top.rgb565, sizeof g_s.top.rgb565, f->words, sizeof f->words);
        CHECK_EQ_INT(g_s.colors, UI_TK_COUNT);
        CHECK_EQ_INT(g_s.n_alt, 0);
        CHECK_EQ_INT(g_s.n_wp, 0);
        CHECK_EQ_INT(g_s.wp_rotate_s, 0);
    }
}

static void test_builtins_equal_their_fixture_sections(void)
{
    CHECK_EQ_INT(UI_BUILTIN_THEME_COUNT, THEME_FX_SECTION_COUNT);
    CHECK_STR(UI_BUILTIN_THEMES[0].id, "graphite"); /* entry 0 is the default */
    CHECK_EQ_INT(UI_BUILTIN_THEME_DEFAULT, 0);
    for (int i = 0; i < UI_BUILTIN_THEME_COUNT; i++) {
        const ui_builtin_theme_t *b = &UI_BUILTIN_THEMES[i];
        const theme_fx_section_t *f = &THEME_FX_SECTIONS[i]; /* same order: graphite slate midnight ember paper */
        CHECK_STR(b->id, f->id);
        theme_section_decode(f->cbor, f->cbor_len, &g_s);
        CHECK_MEM(b->rgb565, sizeof b->rgb565, g_s.top.rgb565, sizeof g_s.top.rgb565);
        CHECK_MEM(b->switches, 4, g_s.top.sw, 4);
        CHECK_EQ_INT(b->scheme, g_s.top.scheme);
        for (int k = 0; k < UI_TK_COUNT; k++) CHECK_EQ_INT(b->rgb888[k], ui_rgb565_to_rgb888(b->rgb565[k]));
    }
}

static void check_fx_theme(const ui_theme_t *t, const theme_fx_theme_t *f)
{
    CHECK_STR(t->id, f->id);
    CHECK_EQ_INT(t->scheme, f->scheme);
    CHECK_MEM(t->sw, 4, f->sw, 4);
    CHECK_EQ_INT(f->nwords, UI_TK_COUNT);
    CHECK_MEM(t->rgb565, sizeof t->rgb565, f->words, UI_TK_COUNT * 2);
}

static void test_alt_example_decodes_to_its_decoded_value(void)
{
    theme_section_decode(THEME_FX_ALT_CBOR, THEME_FX_ALT_CBOR_LEN, &g_s);
    CHECK_EQ_INT(g_s.why, THEME_WHY_NONE);
    check_fx_theme(&g_s.top, &THEME_FX_ALT_TOP);
    CHECK_EQ_INT(g_s.colors, UI_TK_COUNT);
    CHECK_EQ_INT(g_s.n_alt, THEME_FX_ALT_COUNT);
    CHECK_EQ_INT(THEME_FX_ALT_COUNT, 2);
    for (int i = 0; i < THEME_FX_ALT_COUNT; i++) {
        check_fx_theme(&g_s.alt[i].t, &THEME_FX_ALT_ENTRIES[i]);
        CHECK_STR(g_s.alt[i].name, THEME_FX_ALT_ENTRIES[i].name);
        CHECK_EQ_INT(g_s.alt[i].colors, UI_TK_COUNT);
    }
    CHECK_STR(g_s.alt[0].t.id, "tide");
    CHECK_STR(g_s.alt[1].t.id, "dawn");
    CHECK_EQ_INT(g_s.n_wp, 0);
}

/* ------------------------------------------------------------------------------------------------ whole file */

static void test_unusable_files(void)
{
    static const uint8_t empty[1] = {0};
    theme_section_decode(NULL, 0, &g_s);
    CHECK(is_default_only(THEME_WHY_MALFORMED));
    theme_section_decode(empty, 0, &g_s); /* an empty file */
    CHECK(is_default_only(THEME_WHY_MALFORMED));
    const theme_fx_section_t *p = &THEME_FX_SECTIONS[4];
    for (size_t n = 1; n < p->cbor_len; n++) { /* every truncation */
        theme_section_decode(p->cbor, n, &g_s);
        CHECK(is_default_only(THEME_WHY_MALFORMED));
    }
    memcpy(g_buf, p->cbor, p->cbor_len); /* trailing bytes after the map: not one CBOR item */
    g_buf[p->cbor_len] = 0x00;
    theme_section_decode(g_buf, p->cbor_len + 1, &g_s);
    CHECK(is_default_only(THEME_WHY_MALFORMED));
    static const uint8_t not_maps[][4] = {{0x83, 0x01, 0x02, 0x03}, {0x01}, {0x61, 0x76}, {0xf6}, {0x40}};
    static const size_t lens[] = {4, 1, 2, 1, 1};
    for (int i = 0; i < 5; i++) {
        theme_section_decode(not_maps[i], lens[i], &g_s);
        CHECK(is_default_only(THEME_WHY_MALFORMED));
    }
    static const uint8_t indefinite[] = {0xbf, 0x61, 0x76, 0x01, 0xff}; /* {_ "v": 1} */
    theme_section_decode(indefinite, sizeof indefinite, &g_s);
    CHECK(is_default_only(THEME_WHY_MALFORMED));
}

static void test_size_limit(void)
{
    sec_spec_t s = sec_paper();
    s.pad = 1;
    size_t base = sec_build(&s, g_buf, sizeof g_buf);
    CHECK(base > 0);
    s.pad = THEME_SECTION_MAX + 1 - base - 8; /* grow to 8193 bytes (the byte string's header grows with it) */
    size_t n;
    while ((n = sec_build(&s, g_buf, sizeof g_buf)) < THEME_SECTION_MAX + 1) s.pad++;
    CHECK_EQ_INT(n, THEME_SECTION_MAX + 1);
    theme_section_decode(g_buf, n, &g_s);
    CHECK(is_default_only(THEME_WHY_UNREADABLE));
    s.pad--;
    n = sec_build(&s, g_buf, sizeof g_buf);
    CHECK_EQ_INT(n, THEME_SECTION_MAX); /* exactly 8192: used */
    theme_section_decode(g_buf, n, &g_s);
    CHECK_EQ_INT(g_s.why, THEME_WHY_NONE);
    CHECK_STR(g_s.top.id, "paper");
}

/* ------------------------------------------------------------------------------------------------ v and c */

static void test_version_key(void)
{
    sec_spec_t s = sec_paper();
    s.v = T_ABSENT;
    decode_spec(&s);
    CHECK(is_default_only(THEME_WHY_MALFORMED));
    s.v = T_TEXT; /* "1" */
    decode_spec(&s);
    CHECK(is_default_only(THEME_WHY_MALFORMED));
    s.v = 0;
    decode_spec(&s);
    CHECK(is_default_only(THEME_WHY_VERSION));
    s.v = 2; /* the whole section is ignored, alt and wallpaper keys included */
    s.alt_n = 1;
    s.alt[0] = alt_from("tide", "Tide", "slate");
    s.wp_n = 2;
    s.wp_rotate_s = 60;
    decode_spec(&s);
    CHECK(is_default_only(THEME_WHY_VERSION));
    s.v = 1;
    decode_spec(&s);
    CHECK_EQ_INT(g_s.why, THEME_WHY_NONE);
    CHECK_EQ_INT(g_s.n_alt, 1);
    CHECK_EQ_INT(g_s.n_wp, 2);
}

static void test_colour_key(void)
{
    const uint16_t *paper = fx_words("paper");
    sec_spec_t s = sec_paper();
    s.c_bytes = T_ABSENT;
    decode_spec(&s);
    CHECK(is_default_only(THEME_WHY_MALFORMED));
    s.c_bytes = T_TEXT;
    decode_spec(&s);
    CHECK(is_default_only(THEME_WHY_MALFORMED));
    static const int sizes[] = {0, 90, 97, 98, 128, 200};
    static const int words[] = {0, 45, 48, 49, 49, 49};
    for (int i = 0; i < 6; i++) {
        s.c_bytes = sizes[i];
        decode_spec(&s);
        CHECK_EQ_INT(g_s.why, THEME_WHY_NONE);
        CHECK_EQ_INT(g_s.colors, words[i]);
        for (int k = 0; k < UI_TK_COUNT; k++)
            CHECK_EQ_INT(g_s.top.rgb565[k], k < words[i] ? paper[k] : graphite()->rgb565[k]);
        CHECK_STR(g_s.top.id, "paper"); /* the other keys as given */
        CHECK_EQ_INT(g_s.top.scheme, UI_SCHEME_LIGHT);
    }
}

/* ------------------------------------------------------------------------------------------------ the other keys */

static void check_sw(const sec_spec_t *s, uint8_t a, uint8_t b, uint8_t c, uint8_t d)
{
    decode_spec(s);
    CHECK_EQ_INT(g_s.why, THEME_WHY_NONE);
    const uint8_t want[4] = {a, b, c, d};
    CHECK_MEM(g_s.top.sw, 4, want, 4);
}

static void test_switch_key(void)
{
    const uint8_t *def = graphite()->switches; /* tinted soft segmented geist */
    sec_spec_t s = sec_paper();                /* paper: glyph soft segmented geist (0 1 0 0) */
    s.sw_n = T_ABSENT;
    check_sw(&s, def[0], def[1], def[2], def[3]);
    s.sw_n = T_TEXT;
    check_sw(&s, def[0], def[1], def[2], def[3]);
    s.sw_n = 4;
    s.sw[0] = 0, s.sw[1] = 2, s.sw[2] = 1, s.sw[3] = 1;
    check_sw(&s, 0, 2, 1, 1);
    s.sw_n = 3; /* the missing position at its default */
    check_sw(&s, 0, 2, 1, def[3]);
    s.sw_n = 6; /* extra entries ignored */
    s.sw[4] = 9, s.sw[5] = 1;
    check_sw(&s, 0, 2, 1, 1);
    s.sw_n = 4;
    s.sw[1] = 7; /* an unknown value: that switch at its default, the others as given */
    check_sw(&s, 0, def[1], 1, 1);
    s.sw[1] = T_TEXT; /* "x" */
    check_sw(&s, 0, def[1], 1, 1);
    s.sw[1] = 257; /* not truncated to 1 */
    check_sw(&s, 0, def[1], 1, 1);
    s.sw[0] = 2, s.sw[1] = 3, s.sw[2] = 2, s.sw[3] = 2; /* every one unknown */
    check_sw(&s, def[0], def[1], def[2], def[3]);
    CHECK(UI_THEME_HAVE_ALEXANDRIA); /* alexandria renders: kept */
    s.sw[0] = 1, s.sw[1] = 0, s.sw[2] = 0, s.sw[3] = 1;
    check_sw(&s, 1, 0, 0, 1);
}

static void test_scheme_and_id_keys(void)
{
    sec_spec_t s = sec_paper();
    s.scheme = 5;
    decode_spec(&s);
    CHECK_EQ_INT(g_s.top.scheme, UI_SCHEME_DARK);
    s.scheme = T_ABSENT;
    decode_spec(&s);
    CHECK_EQ_INT(g_s.top.scheme, UI_SCHEME_DARK);
    s.scheme = T_TEXT;
    decode_spec(&s);
    CHECK_EQ_INT(g_s.top.scheme, UI_SCHEME_DARK);
    s.scheme = 1;
    decode_spec(&s);
    CHECK_EQ_INT(g_s.top.scheme, UI_SCHEME_LIGHT);

    s.id_len = T_ABSENT; /* the theme is applied all the same; its id reads "" */
    decode_spec(&s);
    CHECK_EQ_INT(g_s.why, THEME_WHY_NONE);
    CHECK_STR(g_s.top.id, "");
    CHECK_EQ_INT(g_s.colors, UI_TK_COUNT);
    s.id_len = T_UINT;
    decode_spec(&s);
    CHECK_STR(g_s.top.id, "");
    s.id_len = 33;
    decode_spec(&s);
    CHECK_STR(g_s.top.id, "");
    s.id_len = 32;
    decode_spec(&s);
    CHECK_EQ_INT(strlen(g_s.top.id), 32);
    CHECK_EQ_INT(g_s.top.id[0], 'a');
}

static void test_unknown_keys_are_ignored(void)
{
    sec_spec_t s = sec_paper();
    decode_spec(&s);
    theme_section_t plain = g_s;
    s.unknown = true;
    s.alt_n = 0; /* an empty alt: no user themes */
    s.pad = 100;
    decode_spec(&s);
    CHECK(memcmp(&g_s, &plain, sizeof g_s) == 0);
}

static void test_wallpaper_keys(void)
{
    sec_spec_t s = sec_paper();
    s.wp_n = 3;
    s.wp_len[1] = 31; /* skipped */
    s.wp_seed = 0x10;
    s.wp_rotate_s = 300;
    decode_spec(&s);
    CHECK_EQ_INT(g_s.n_wp, 3);
    CHECK_EQ_INT(g_s.wp_ok, 0x5);
    uint8_t h[32];
    wp_hash(&s, 2, h);
    CHECK_MEM(g_s.wp[2], 32, h, 32);
    CHECK_EQ_INT(g_s.wp_rotate_s, 300);
    s.wp_n = 70; /* only the first 64 */
    s.wp_len[1] = 0;
    decode_spec(&s);
    CHECK_EQ_INT(g_s.n_wp, THEME_WP_MAX);
    CHECK(g_s.wp_ok == ~0ull);
    s.wp_n = T_TEXT;
    s.wp_rotate_s = T_TEXT;
    decode_spec(&s);
    CHECK_EQ_INT(g_s.why, THEME_WHY_NONE);
    CHECK_EQ_INT(g_s.n_wp, 0);
    CHECK_EQ_INT(g_s.wp_rotate_s, 0);
}

/* ------------------------------------------------------------------------------------------------ alt */

static void test_alt_key(void)
{
    const uint16_t *slate = fx_words("slate");
    sec_spec_t s = sec_paper();
    s.alt_n = T_TEXT;
    decode_spec(&s);
    CHECK_EQ_INT(g_s.why, THEME_WHY_NONE);
    CHECK_EQ_INT(g_s.n_alt, 0);

    s.alt_n = 10;
    s.alt[0] = alt_from("one", "One", "slate");
    s.alt[1] = alt_from("two", "Two", "slate");
    s.alt[1].not_a_map = true;
    s.alt[2] = alt_from("three", "Three", "slate");
    s.alt[2].id_len = T_ABSENT;
    s.alt[3] = alt_from("four", "Four", "slate");
    s.alt[3].name_len = T_ABSENT;
    s.alt[4] = alt_from("five", "Five", "slate");
    s.alt[4].c_bytes = T_ABSENT;
    s.alt[5] = alt_from("six", "", "slate");
    s.alt[5].name_len = 49; /* too long */
    s.alt[6] = alt_from("one", "Again", "slate"); /* a duplicated id */
    s.alt[7] = alt_from("eight", "", "slate");
    s.alt[7].name_len = 48; /* the longest name */
    s.alt[7].c_bytes = 20;  /* short c: the rest from the default theme */
    s.alt[7].sw_n = 2;
    s.alt[7].sw[0] = 0, s.alt[7].sw[1] = 7;
    s.alt[7].scheme = 9;
    s.alt[7].unknown = true;
    s.alt[8] = alt_from("nine", "Nine", "slate"); /* beyond the first 8 */
    s.alt[9] = alt_from("ten", "Ten", "slate");
    decode_spec(&s);
    CHECK_EQ_INT(g_s.n_alt, 2);
    CHECK_STR(g_s.alt[0].t.id, "one");
    CHECK_STR(g_s.alt[0].name, "One");
    CHECK_MEM(g_s.alt[0].t.rgb565, sizeof g_s.alt[0].t.rgb565, slate, UI_TK_COUNT * 2);
    CHECK_EQ_INT(g_s.alt[0].colors, UI_TK_COUNT);
    CHECK_MEM(g_s.alt[0].t.sw, 4, graphite()->switches, 4); /* no sw: defaults */
    CHECK_EQ_INT(g_s.alt[0].t.scheme, UI_SCHEME_DARK);
    const theme_alt_t *e = &g_s.alt[1];
    CHECK_STR(e->t.id, "eight");
    CHECK_EQ_INT(strlen(e->name), 48);
    CHECK_EQ_INT(e->colors, 10);
    for (int k = 0; k < UI_TK_COUNT; k++) CHECK_EQ_INT(e->t.rgb565[k], k < 10 ? slate[k] : graphite()->rgb565[k]);
    const uint8_t sw[4] = {0, graphite()->switches[1], graphite()->switches[2], graphite()->switches[3]};
    CHECK_MEM(e->t.sw, 4, sw, 4);
    CHECK_EQ_INT(e->t.scheme, UI_SCHEME_DARK);

    s.alt_n = 9; /* nine usable entries: only the first 8 */
    for (int i = 0; i < 9; i++) {
        s.alt[i] = alt_from("", "Name", "slate");
        s.alt[i].id_len = i + 1; /* "a", "ab", "abc", ...: distinct */
    }
    decode_spec(&s);
    CHECK_EQ_INT(g_s.n_alt, THEME_ALT_MAX);
    CHECK_EQ_INT(strlen(g_s.alt[7].t.id), 8);

    s.alt_n = 3; /* ids: empty (ignored), 32 bytes (kept), 33 bytes (ignored); a name that is not text */
    s.alt[0] = alt_from("", "Empty", "slate");
    s.alt[1] = alt_from("", "Long", "slate");
    s.alt[1].id_len = 32;
    s.alt[2] = alt_from("", "Longer", "slate");
    s.alt[2].id_len = 33;
    decode_spec(&s);
    CHECK_EQ_INT(g_s.n_alt, 1);
    CHECK_EQ_INT(strlen(g_s.alt[0].t.id), 32);
    s.alt_n = 2;
    s.alt[0] = alt_from("x", "", "slate");
    s.alt[0].name_len = T_UINT;
    s.alt[1] = alt_from("paper", "Not the built-in", "slate"); /* a built-in's id: still an entry of its own */
    decode_spec(&s);
    CHECK_EQ_INT(g_s.n_alt, 1);
    CHECK_STR(g_s.alt[0].t.id, "paper");
    CHECK_STR(g_s.alt[0].name, "Not the built-in");
}

/* ------------------------------------------------------------------------------------------------ robustness */

static void test_mutations_never_crash_and_always_give_a_whole_theme(void)
{
    unsigned seed = 0x7e3e;
    for (int round = 0; round < 3000; round++) {
        size_t n = THEME_FX_ALT_CBOR_LEN;
        memcpy(g_buf, THEME_FX_ALT_CBOR, n);
        int flips = 1 + (int)(tt_rand(&seed) % 4);
        for (int k = 0; k < flips; k++) g_buf[tt_rand(&seed) % n] ^= (uint8_t)(1u << (tt_rand(&seed) % 8));
        if (tt_rand(&seed) % 4 == 0) n = tt_rand(&seed) % n;
        theme_section_decode(g_buf, n, &g_s);
        CHECK(g_s.why <= THEME_WHY_VERSION);
        CHECK(g_s.n_alt <= THEME_ALT_MAX);
        CHECK(g_s.n_wp <= THEME_WP_MAX);
        CHECK(g_s.colors <= UI_TK_COUNT);
        CHECK(memchr(g_s.top.id, 0, sizeof g_s.top.id) != NULL);
        for (int i = 0; i < UI_SWITCH_COUNT; i++)
            CHECK_EQ_INT(g_s.top.sw[i], ui_theme_switch_in_effect((ui_switch_t)i, g_s.top.sw[i]));
        for (int i = 0; i < g_s.n_alt; i++) {
            CHECK(g_s.alt[i].t.id[0] != 0 && memchr(g_s.alt[i].t.id, 0, sizeof g_s.alt[i].t.id));
            CHECK(g_s.alt[i].name[0] != 0 && memchr(g_s.alt[i].name, 0, sizeof g_s.alt[i].name));
        }
        if (g_s.why != THEME_WHY_NONE) CHECK(is_default_only(g_s.why));
    }
}

TT_SUITE(run_theme_section_tests, 1000)
{
    RUN(test_section_fixtures_decode_to_their_resolved_themes);
    RUN(test_builtins_equal_their_fixture_sections);
    RUN(test_alt_example_decodes_to_its_decoded_value);
    RUN(test_unusable_files);
    RUN(test_size_limit);
    RUN(test_version_key);
    RUN(test_colour_key);
    RUN(test_switch_key);
    RUN(test_scheme_and_id_keys);
    RUN(test_unknown_keys_are_ignored);
    RUN(test_wallpaper_keys);
    RUN(test_alt_key);
    RUN(test_mutations_never_crash_and_always_give_a_whole_theme);
}
