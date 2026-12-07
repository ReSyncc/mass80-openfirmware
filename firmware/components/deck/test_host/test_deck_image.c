/*
 * Icons (docs/contracts/deck/README.md "Icons", "Acceptance tests" firmware, icon host tests): the theme's
 * image_fmt0/1/2.json decode to their pixels; wrong magic, a wrong length, fmt 3, w 0 and w 481 count as no icon; the
 * files of fixtures/icons.json load from /cache/icons/<hh>/<hex>; an fmt 2 icon takes the tile's content colour
 * (hue-<n>, hue-<n>-on when a toggle is on, fg when present, hue-neutral for hue 0); fmt 0 and 1 are never tinted;
 * and the rest of the looks table (design/components/keyboard/tile.md "States").
 */
#include <string.h>
#include "deck_fixtures.h"
#include "ui_theme.h"
#include "deck_test_util.h"

static void test_theme_images_decode_to_their_pixels(void)
{
    for (int f = 0; f < 3; f++) {
        const deck_fix_image_t *e = &DECK_FIX_IMAGES[f];
        deck_image_t im;
        CHECK(deck_image_check(e->data, e->len, e->len, &im));
        CHECK_EQ_INT(im.w, e->w);
        CHECK_EQ_INT(im.h, e->h);
        CHECK_EQ_INT(im.fmt, e->fmt);
        for (int y = 0; y < e->h; y++)
            for (int x = 0; x < e->w; x++) {
                uint32_t rgb;
                uint8_t a;
                CHECK(deck_image_pixel(e->data, e->len, &im, (unsigned)x, (unsigned)y, &rgb, &a));
                CHECK_EQ_INT(rgb, e->rgb[y * e->w + x]);
                CHECK_EQ_INT(a, e->alpha[y * e->w + x]);
            }
        uint32_t rgb;
        uint8_t a;
        CHECK(!deck_image_pixel(e->data, e->len, &im, (unsigned)e->w, 0, &rgb, &a));
    }
}

static void test_header_rules(void)
{
    uint8_t f[12 + 16];
    memcpy(f, DECK_FIX_IMAGES[2].data, sizeof f); /* a valid 4 x 4 fmt 2 file */
    CHECK(deck_image_check(f, sizeof f, sizeof f, NULL));
    CHECK(!deck_image_check(f, sizeof f, sizeof f - 1, NULL)); /* a wrong length */
    CHECK(!deck_image_check(f, sizeof f, sizeof f + 1, NULL));
    CHECK(!deck_image_check(f, 11, sizeof f, NULL));           /* not even a header */
    uint8_t g[sizeof f];
    memcpy(g, f, sizeof f);
    g[0] = 'm';                                                /* wrong magic */
    CHECK(!deck_image_check(g, sizeof g, sizeof g, NULL));
    memcpy(g, f, sizeof f);
    g[8] = 3;                                                  /* fmt 3 */
    CHECK(!deck_image_check(g, sizeof g, sizeof g, NULL));
    memcpy(g, f, sizeof f);
    g[4] = 0, g[5] = 0;                                        /* w 0 */
    CHECK(!deck_image_check(g, sizeof g, 12, NULL));
    g[4] = 481 & 0xFF, g[5] = 481 >> 8;                        /* w 481 */
    CHECK(!deck_image_check(g, sizeof g, 12 + 481 * 4, NULL));
    g[4] = 480 & 0xFF, g[5] = 480 >> 8;                        /* w 480 is fine */
    CHECK(deck_image_check(g, sizeof g, 12 + 480 * 4, NULL));
    memcpy(g, f, sizeof f);
    g[6] = 0, g[7] = 0;                                        /* h 0 */
    CHECK(!deck_image_check(g, sizeof g, 12, NULL));
    memcpy(g, f, sizeof f);
    g[9] = 7, g[10] = 1, g[11] = 2;                            /* reserved bytes are ignored */
    CHECK(deck_image_check(g, sizeof g, sizeof g, NULL));
}

static void test_icons_load_from_the_cache(void)
{
    dt_card_reset();
    for (int i = 0; i < DECK_FIX_N_ICONS; i++) {
        char path[128];
        snprintf(path, sizeof path, "/cache/icons/%.2s/%s", DECK_FIX_ICONS[i].sha, DECK_FIX_ICONS[i].sha);
        dt_put(path, DECK_FIX_ICONS[i].data, DECK_FIX_ICONS[i].len);
    }
    for (int i = 0; i < DECK_FIX_N_ICONS; i++) {
        uint8_t sha[32];
        dt_unhex(DECK_FIX_ICONS[i].sha, sha, 32);
        char path[96];
        deck_icon_path(path, sizeof path, sha);
        CHECK_EQ_INT(strlen(path), 80);
        CHECK(strncmp(path, "/cache/icons/", 13) == 0 && strncmp(path + 13, DECK_FIX_ICONS[i].sha, 2) == 0);
        deck_icon_t ic;
        CHECK(deck_icon_load(&DT_FS, sha, &ic));
        CHECK_EQ_INT(ic.im.w, DECK_FIX_ICONS[i].w);
        CHECK_EQ_INT(ic.im.h, DECK_FIX_ICONS[i].h);
        CHECK_EQ_INT(ic.im.fmt, DECK_FIX_ICONS[i].fmt);
        CHECK_MEM(ic.data, ic.len, DECK_FIX_ICONS[i].data, DECK_FIX_ICONS[i].len);
        deck_icon_free(&DT_FS, &ic);
        CHECK(ic.data == NULL);
    }
    /* missing, truncated, or in the flat directory: no icon */
    uint8_t sha[32];
    dt_unhex(DECK_FIX_ICONS[0].sha, sha, 32);
    char path[96];
    deck_icon_path(path, sizeof path, sha);
    dt_put(path, DECK_FIX_ICONS[0].data, DECK_FIX_ICONS[0].len - 1);
    deck_icon_t ic;
    CHECK(!deck_icon_load(&DT_FS, sha, &ic));
    CHECK(ic.data == NULL);
    dt_card_reset();
    char flat[128];
    snprintf(flat, sizeof flat, "/cache/icons/%s", DECK_FIX_ICONS[0].sha);
    dt_put(flat, DECK_FIX_ICONS[0].data, DECK_FIX_ICONS[0].len);
    CHECK(!deck_icon_load(&DT_FS, sha, &ic));
    dt_card_reset();
    CHECK(!deck_icon_load(&DT_FS, sha, &ic));
}

static bool is_tk(deck_color_t c, ui_token_t t) { return c.kind == DECK_COLOR_TOKEN && c.v == (uint32_t)t; }
static bool is_rgb(deck_color_t c, uint32_t v) { return c.kind == DECK_COLOR_RGB && c.v == v; }

static void test_fmt2_tint_is_the_content_colour(void)
{
    deck_paint_t p;
    for (uint8_t h = 1; h <= 8; h++) {
        ui_token_t hue = (ui_token_t)(UI_TK_HUE_FIRST + (h - 1) * UI_TK_HUE_STRIDE);
        for (uint8_t style = 0; style < 2; style++) {
            deck_paint(DECK_LOOK_IDLE, DECK_TILE_PUSH, h, false, 0, false, 0, style, &p);
            CHECK(is_tk(p.content, hue));                         /* hue-<n> */
            deck_paint(DECK_LOOK_ON, DECK_TILE_TOGGLE, h, false, 0, false, 0, style, &p);
            CHECK(is_tk(p.content, (ui_token_t)(hue + 3)));       /* hue-<n>-on on the solid block */
            CHECK(is_tk(p.body, hue));
        }
    }
    deck_paint(DECK_LOOK_IDLE, DECK_TILE_PUSH, 0, false, 0, false, 0, UI_TILE_STYLE_TINTED, &p);
    CHECK(is_tk(p.content, UI_TK_HUE_NEUTRAL));                   /* hue 0: hue-neutral (text-2) */
    CHECK(is_tk(p.content, UI_TK_TEXT_2));
    deck_paint(DECK_LOOK_IDLE, DECK_TILE_PUSH, 9, false, 0, false, 0, UI_TILE_STYLE_TINTED, &p);
    CHECK(is_tk(p.content, UI_TK_HUE_NEUTRAL));                   /* above 8: neutral */
    /* own colours: fg wins for the content, with or without bg; bg alone: color.text */
    deck_paint(DECK_LOOK_CUSTOM, DECK_TILE_PUSH, 3, true, 0x1F2A37, true, 0xF5D76E, UI_TILE_STYLE_TINTED, &p);
    CHECK(is_rgb(p.content, 0xF5D76E) && is_rgb(p.label, 0xF5D76E) && is_rgb(p.body, 0x1F2A37));
    CHECK(p.rim.kind == DECK_COLOR_NONE);
    deck_paint(DECK_LOOK_CUSTOM, DECK_TILE_TOGGLE, 3, false, 0, true, 0x123456, UI_TILE_STYLE_TINTED, &p);
    CHECK(is_rgb(p.content, 0x123456) && is_tk(p.body, UI_TK_HUE_YELLOW_FILL) && is_tk(p.rim, UI_TK_HUE_YELLOW_EDGE));
    deck_paint(DECK_LOOK_CUSTOM, DECK_TILE_PUSH, 3, false, 0, true, 0x123456, UI_TILE_STYLE_GLYPH, &p);
    CHECK(is_rgb(p.content, 0x123456) && is_tk(p.body, UI_TK_SURFACE) && is_tk(p.rim, UI_TK_LINE));
    deck_paint(DECK_LOOK_CUSTOM, DECK_TILE_PUSH, 3, true, 0x000001, false, 0, UI_TILE_STYLE_GLYPH, &p);
    CHECK(is_tk(p.content, UI_TK_TEXT) && is_tk(p.label, UI_TK_TEXT) && is_rgb(p.body, 1));
    /* full-colour images (fmt 0 / 1) are drawn untinted where the look draws the icon at all */
    deck_paint(DECK_LOOK_IDLE, DECK_TILE_PUSH, 2, false, 0, false, 0, UI_TILE_STYLE_TINTED, &p);
    CHECK(p.image && p.glyph == DECK_GLYPH_ICON);
    deck_paint(DECK_LOOK_PRESSED, DECK_TILE_PUSH, 2, false, 0, false, 0, UI_TILE_STYLE_TINTED, &p);
    CHECK(!p.image);
    deck_paint(DECK_LOOK_ACK_OK, DECK_TILE_PUSH, 2, false, 0, false, 0, UI_TILE_STYLE_TINTED, &p);
    CHECK(!p.image && p.glyph == DECK_GLYPH_CHECK);
}

static void test_looks_table(void)
{
    deck_paint_t p;
    /* idle: tinted hue.fill / hue.edge; glyph style surface / line; label text-2 */
    deck_paint(DECK_LOOK_IDLE, DECK_TILE_PUSH, 6, false, 0, false, 0, UI_TILE_STYLE_TINTED, &p);
    CHECK(is_tk(p.body, UI_TK_HUE_BLUE_FILL) && is_tk(p.rim, UI_TK_HUE_BLUE_EDGE) && is_tk(p.label, UI_TK_TEXT_2));
    CHECK(is_tk(p.track, UI_TK_HUE_BLUE_EDGE) && is_tk(p.bar, UI_TK_HUE_BLUE) && p.progress && p.badge);
    deck_paint(DECK_LOOK_IDLE, DECK_TILE_PUSH, 6, false, 0, false, 0, UI_TILE_STYLE_GLYPH, &p);
    CHECK(is_tk(p.body, UI_TK_SURFACE) && is_tk(p.rim, UI_TK_LINE) && is_tk(p.track, UI_TK_TRACK));
    deck_paint(DECK_LOOK_IDLE, DECK_TILE_FOLDER, 0, false, 0, false, 0, UI_TILE_STYLE_TINTED, &p);
    CHECK(is_tk(p.body, UI_TK_RAISE) && is_tk(p.rim, UI_TK_LINE) && !p.progress); /* neutral fill = raise */
    /* pressed / long: raise, no rim, text; no badge or progress; the ring for long */
    deck_paint(DECK_LOOK_PRESSED, DECK_TILE_TOGGLE, 6, false, 0, false, 0, UI_TILE_STYLE_TINTED, &p);
    CHECK(is_tk(p.body, UI_TK_RAISE) && p.rim.kind == DECK_COLOR_NONE && is_tk(p.content, UI_TK_TEXT) &&
          is_tk(p.label, UI_TK_TEXT) && !p.ring && !p.badge && !p.progress);
    deck_paint(DECK_LOOK_LONG, DECK_TILE_PUSH, 6, true, 5, true, 6, UI_TILE_STYLE_TINTED, &p);
    CHECK(is_tk(p.body, UI_TK_RAISE) && p.ring && !p.progress);  /* own colours do not change it */
    /* off: surface / line, off glyph, muted label (both styles) */
    for (uint8_t s = 0; s < 2; s++) {
        deck_paint(DECK_LOOK_OFF, DECK_TILE_TOGGLE, 4, false, 0, false, 0, s, &p);
        CHECK(is_tk(p.body, UI_TK_SURFACE) && is_tk(p.rim, UI_TK_LINE) && is_tk(p.content, UI_TK_OFF) &&
              is_tk(p.label, UI_TK_MUTED));
        deck_paint(DECK_LOOK_UNAVAILABLE, DECK_TILE_PUSH, 4, true, 1, true, 2, s, &p);
        CHECK(is_tk(p.body, UI_TK_SURFACE) && is_tk(p.rim, UI_TK_LINE) && is_tk(p.content, UI_TK_OFF) &&
              is_tk(p.label, UI_TK_MUTED) && !p.badge && !p.progress);
        deck_paint(DECK_LOOK_BACK, DECK_TILE_BACK, 0, false, 0, false, 0, s, &p);
        CHECK(is_tk(p.body, UI_TK_SURFACE_2) && is_tk(p.rim, UI_TK_LINE) && is_tk(p.content, UI_TK_TEXT_2) &&
              is_tk(p.label, UI_TK_TEXT_2) && p.glyph == DECK_GLYPH_BACK && !p.badge);
    }
    deck_paint(DECK_LOOK_ACK_FAILED, DECK_TILE_PUSH, 4, false, 0, false, 0, UI_TILE_STYLE_TINTED, &p);
    CHECK(is_tk(p.body, UI_TK_SURFACE_2) && is_tk(p.rim, UI_TK_LINE) && is_tk(p.content, UI_TK_ERROR) &&
          is_tk(p.label, UI_TK_TEXT_2) && p.glyph == DECK_GLYPH_X && !p.badge && !p.progress);
    deck_paint(DECK_LOOK_ACK_OK, DECK_TILE_PUSH, 4, false, 0, false, 0, UI_TILE_STYLE_TINTED, &p);
    CHECK(is_tk(p.content, UI_TK_OK) && p.glyph == DECK_GLYPH_CHECK);
    deck_paint(DECK_LOOK_PRESSED, DECK_TILE_BACK, 0, false, 0, false, 0, UI_TILE_STYLE_TINTED, &p);
    CHECK(p.glyph == DECK_GLYPH_BACK && is_tk(p.body, UI_TK_RAISE));
    CHECK_STR(deck_look_name(DECK_LOOK_ACK_FAILED), "ack_failed");
    CHECK_STR(deck_look_name(DECK_LOOK_CUSTOM), "custom");
    CHECK_STR(deck_tile_kind_name(DECK_TILE_BACK), "back");
}

static void test_own_colour_snap(void)
{
    CHECK_EQ_INT(deck_rgb565(0x000000), 0x0000);
    CHECK_EQ_INT(deck_rgb565(0xFFFFFF), 0xFFFF);
    CHECK_EQ_INT(deck_rgb565(0x1F2A37), (4 << 11) | (10 << 5) | 7); /* rounding: 31 -> 4, 42 -> 10, 55 -> 7 */
    CHECK_EQ_INT(deck_rgb565(0xF5D76E), (30 << 11) | (53 << 5) | 13);
    /* every theme colour is its own snap (its rgb888 is the expansion of its rgb565) */
    for (int t = 0; t < UI_BUILTIN_THEME_COUNT; t++)
        for (int k = 0; k < UI_TK_COUNT; k++)
            CHECK_EQ_INT(deck_rgb565(UI_BUILTIN_THEMES[t].rgb888[k]), UI_BUILTIN_THEMES[t].rgb565[k]);
}

TT_SUITE(run_deck_image_tests, 1000)
{
    RUN(test_own_colour_snap);
    RUN(test_theme_images_decode_to_their_pixels);
    RUN(test_header_rules);
    RUN(test_icons_load_from_the_cache);
    RUN(test_fmt2_tint_is_the_content_colour);
    RUN(test_looks_table);
}
