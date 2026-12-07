/*
 * settings_device page helpers (sd_fmt.h, sd_icons.h): the bar and slider geometry of design/components/keyboard/bar.md
 * and slider.md, the About texts, and the compiled-in glyphs.
 */
#include <stdio.h>
#include <string.h>
#include "tiny_test.h"
#include "../sd_fmt.h"
#include "../sd_icons.h"

static void test_bar_quantisation_rule(void)
{
    /* bar.md examples at N 24: 12 % lights 3; 31 % lights 7; 7.9 of 32 lights 6; 1:42 of 3:58 lights 10; 70 % 17 */
    CHECK_EQ_INT(sd_bar_lit(12, 100, 24), 3);
    CHECK_EQ_INT(sd_bar_lit(31, 100, 24), 7);
    CHECK_EQ_INT(sd_bar_lit(79, 320, 24), 6);
    CHECK_EQ_INT(sd_bar_lit(102, 238, 24), 10);
    CHECK_EQ_INT(sd_bar_lit(70, 100, 24), 17);
    CHECK_EQ_INT(sd_bar_lit(0, 100, 24), 0);
    CHECK_EQ_INT(sd_bar_lit(1, 100, 24), 1);   /* f > 0: at least one */
    CHECK_EQ_INT(sd_bar_lit(99, 100, 24), 23); /* f < 1: at most N - 1 */
    CHECK_EQ_INT(sd_bar_lit(100, 100, 24), 24);
}

static void test_segments_tile_the_bar(void)
{
    int prev_end = -4;
    for (int k = 0; k < 24; k++) {
        int x0, x1;
        sd_bar_segment(k, 24, 448, &x0, &x1);
        CHECK_EQ_INT(x0, prev_end + 4); /* 4 px gaps */
        CHECK(x1 - x0 == 14 || x1 - x0 == 15);
        prev_end = x1;
    }
    CHECK_EQ_INT(prev_end, 448); /* the last ends exactly at W */
}

static void test_slider_thumb_and_touch(void)
{
    CHECK_EQ_INT(sd_slider_thumb_x(70, false), 318); /* slider.md: 70 %, thumb x 312..324 */
    CHECK_EQ_INT(sd_slider_thumb_x(0, false), 6);
    CHECK_EQ_INT(sd_slider_thumb_x(100, false), 442); /* clamped */
    CHECK_EQ_INT(sd_slider_thumb_x(50, true), 224);
    CHECK_EQ_INT(sd_slider_thumb_x(1, true), 20);     /* a fill above 0 is at least as wide as the bar is high */
    CHECK_EQ_INT(sd_bar_fill_w(0, 448, 20), 0);
    CHECK_EQ_INT(sd_slider_level_at(246, 0), 55);     /* round(246 / 448 x 100) */
    CHECK_EQ_INT(sd_slider_level_at(0, 0), 0);
    CHECK_EQ_INT(sd_slider_level_at(-30, 0), 0);
    CHECK_EQ_INT(sd_slider_level_at(500, 0), 100);
    CHECK_EQ_INT(sd_slider_level_at(10, SD_BRIGHTNESS_MIN), SD_BRIGHTNESS_MIN);
}

static void test_about_texts(void)
{
    char b[48];
    sd_fmt_storage(b, sizeof b, true, 31914983424ull, 31914983424ull - 13314398618ull); /* 29.7 GiB, 12.4 used */
    CHECK_STR(b, "12.4\tOF 29.7 GB");
    sd_fmt_storage(b, sizeof b, false, 0, 0);
    CHECK_STR(b, "NO CARD");
    sd_fmt_storage(b, sizeof b, true, 0, 0);
    CHECK_STR(b, "NO CARD");
    const uint8_t mac[6] = {0x60, 0x55, 0xf9, 0x01, 0x7f, 0x3a};
    sd_fmt_keyboard(b, sizeof b, mac, sizeof mac);
    CHECK_STR(b, "MASS 80 \xC2\xB7 7F3A");
    sd_fmt_upper(b, sizeof b, "Studio Mac 2");
    CHECK_STR(b, "STUDIO MAC 2");
    sd_fmt_upper(b, 4, "abcdef");
    CHECK_STR(b, "ABC");
    sd_fmt_computer(b, sizeof b, "Work", "Studio Mac");
    CHECK_STR(b, "Work");
    sd_fmt_computer(b, sizeof b, "", "Studio Mac");
    CHECK_STR(b, "Studio Mac");
    sd_fmt_computer(b, sizeof b, NULL, "");
    CHECK_STR(b, "Computer");
}

static void test_build_and_built_texts(void)
{
    char b[48];
    sd_fmt_build(b, sizeof b, "e82efec393f8f089-hw", true);  /* INFO "build": 8 characters + the profile */
    CHECK_STR(b, "e82efec3-hw");
    sd_fmt_build(b, sizeof b, "e82efec393f8f089-hw", false); /* without the profile */
    CHECK_STR(b, "e82efec3");
    sd_fmt_build(b, sizeof b, "e82efec393f8f089-test", true);
    CHECK_STR(b, "e82efec3-test");
    sd_fmt_build(b, sizeof b, "e82efec393f8f089", true);     /* no profile */
    CHECK_STR(b, "e82efec3");
    sd_fmt_build(b, sizeof b, "abc-emu", true);              /* already short */
    CHECK_STR(b, "abc-emu");
    sd_fmt_build(b, sizeof b, NULL, true);
    CHECK_STR(b, "");
    sd_fmt_build(b, 6, "e82efec393f8f089-hw", true);         /* cut to the buffer */
    CHECK_STR(b, "e82ef");

    /* __DATE__ / __TIME__ as the app descriptor keeps them -> "DD MON YYYY HH:MM" (design: "14 NOV 2026 09:32") */
    sd_fmt_built(b, sizeof b, "Nov 14 2026", "09:32:05");
    CHECK_STR(b, "14 NOV 2026 09:32");
    sd_fmt_built(b, sizeof b, "Jan  4 2027", "23:59:59");    /* a day below 10 is space-padded in __DATE__ */
    CHECK_STR(b, "04 JAN 2027 23:59");
    sd_fmt_built(b, sizeof b, "Dec 31 2026", "00:00:00");
    CHECK_STR(b, "31 DEC 2026 00:00");
    sd_fmt_built(b, sizeof b, "Nov 14 2026", "");            /* no time: the date only */
    CHECK_STR(b, "14 NOV 2026");
    sd_fmt_built(b, sizeof b, "Nov 14 2026", NULL);
    CHECK_STR(b, "14 NOV 2026");
    sd_fmt_built(b, sizeof b, "Nov 14 2026", "9:32");        /* not a time */
    CHECK_STR(b, "14 NOV 2026");
    sd_fmt_built(b, sizeof b, "Nov 14 2026", "25:00:00");
    CHECK_STR(b, "14 NOV 2026");
    sd_fmt_built(b, sizeof b, "Foo 14 2026", "09:32:05");    /* not a date: as given, upper case */
    CHECK_STR(b, "FOO 14 2026");
    sd_fmt_built(b, sizeof b, "eb 14 2026", "09:32:05");     /* not a month (a substring of the table) */
    CHECK_STR(b, "EB 14 2026");
    sd_fmt_built(b, sizeof b, "Nov 14 2026 x", "09:32:05");
    CHECK_STR(b, "NOV 14 2026 X");
    sd_fmt_built(b, sizeof b, "", "09:32:05");
    CHECK_STR(b, "");
    sd_fmt_built(b, sizeof b, NULL, NULL);
    CHECK_STR(b, "");
    sd_fmt_built(b, 12, "Nov 14 2026", "09:32:05");          /* cut to the buffer */
    CHECK_STR(b, "14 NOV 2026");
}

/* n characters of type.mono-s: Geist Mono 14 (fonts.json "geistmono mono-s": every ASCII glyph advances 134/16 px;
 * LVGL rounds each to 8, this bound does not) with tracking 1 */
static int mono_s_w(size_t n) { return n ? (int)((n * 134 + 15) / 16 + (n - 1)) : 0; }

static bool in_set(const char *s, unsigned char lo, unsigned char hi, bool newline)
{
    for (; *s; s++) {
        unsigned char c = (unsigned char)*s;
        if (!((c >= lo && c <= hi) || (newline && c == '\n'))) return false;
    }
    return true;
}

static void check_confirm_page(const sd_confirm_t *c)
{
    CHECK(c != NULL);
    CHECK(sd_icon_find(c->glyph, 28) != NULL); /* the hero's 28 px glyph is compiled in */
    /* the question names the verb and ends with "?"; the primary button repeats the verb (confirmation-page.md) */
    size_t ql = strlen(c->question);
    CHECK(ql > 1 && c->question[ql - 1] == '?');
    CHECK_EQ_INT(c->btn[0].kind, SD_CONFIRM_BTN_PRIMARY);
    CHECK_EQ_INT(c->btn[0].y, SD_CONFIRM_PRIMARY_Y);
    CHECK(strncmp(c->question, c->btn[0].label, strlen(c->btn[0].label)) == 0);
    /* glyph sets (design/tokens/core.json): text-m Latin-1 (here ASCII), mono-s ascii-plus (here ASCII, upper case) */
    CHECK(in_set(c->question, 0x20, 0x7E, false));
    CHECK(in_set(c->consequence, 0x20, 0x7E, true));
    for (const char *p = c->consequence; *p; p++) CHECK(!(*p >= 'a' && *p <= 'z'));
    /* the consequence: `lines` lines, each within 448 px, ending above the primary button */
    int lines = 1;
    const char *p = c->consequence;
    for (;;) {
        const char *nl = strchr(p, '\n');
        size_t n = nl ? (size_t)(nl - p) : strlen(p);
        CHECK(n > 0 && mono_s_w(n) <= 448);
        if (!nl) break;
        p = nl + 1;
        lines++;
    }
    CHECK_EQ_INT(lines, c->lines);
    CHECK(lines <= 2); /* confirmation-page.md: a consequence is two lines at most */
    CHECK(SD_CONFIRM_CONSEQ_Y + lines * SD_CONFIRM_LINE_H <= SD_CONFIRM_PRIMARY_Y);
    /* one primary; the buttons stack 8 px apart; Cancel last, plain, at 408, never moved; all inside 480 - 16 */
    for (int i = 1; i < c->nbtn; i++) {
        CHECK(c->btn[i].kind != SD_CONFIRM_BTN_PRIMARY);
        CHECK(c->btn[i].y >= c->btn[i - 1].y + 64 + 8);
        CHECK(in_set(c->btn[i].label, 0x20, 0x7E, false));
    }
    const sd_confirm_btn_t *cancel = &c->btn[c->nbtn - 1];
    CHECK_EQ_INT(cancel->kind, SD_CONFIRM_BTN_PLAIN);
    CHECK_EQ_INT(cancel->y, SD_CONFIRM_CANCEL_Y);
    CHECK_EQ_INT(cancel->act, SD_ACT_CANCEL);
    CHECK_STR(cancel->label, "Cancel");
    CHECK(cancel->y + 56 <= 480 - 16);
    CHECK(c->nbtn <= 3); /* confirmation-page.md: no third full-width button */
}

static void test_confirmation_pages(void)
{
    const sd_confirm_t *r = sd_confirm(SD_CONFIRM_RESTART), *f = sd_confirm(SD_CONFIRM_FLASH);
    check_confirm_page(r);
    check_confirm_page(f);
    CHECK(sd_confirm(SD_CONFIRM_COUNT) == NULL);
    /* Restart (design/screens/keyboard/settings.md, unchanged) */
    CHECK_STR(r->question, "Restart keyboard?");
    CHECK_STR(r->consequence, "THE SCREEN GOES DARK FOR A FEW SECONDS.\nYOUR SETTINGS ARE KEPT.");
    CHECK_EQ_INT(r->nbtn, 3);
    CHECK_STR(r->btn[0].label, "Restart");
    CHECK_EQ_INT(r->btn[0].act, SD_ACT_RESTART);
    CHECK_STR(r->btn[1].label, "Restart in safe mode");
    CHECK_EQ_INT(r->btn[1].kind, SD_CONFIRM_BTN_SECONDARY);
    CHECK_EQ_INT(r->btn[1].y, SD_CONFIRM_SECONDARY_Y);
    CHECK_EQ_INT(r->btn[1].act, SD_ACT_RESTART_SAFE);
    /* Enter flash mode (the owner's request; design, approved 2026-11-14): the question, two consequence lines
     * (about 433 and 423 px of the 448 px box), one primary that repeats the verb, no secondary, Cancel */
    CHECK_STR(f->question, "Enter flash mode?");
    CHECK_STR(f->consequence,
              "THE SCREEN STOPS SO FIRMWARE CAN BE INSTALLED.\nTO LEAVE, UNPLUG THE KEYBOARD AND PLUG IT IN.");
    CHECK_EQ_INT(f->lines, 2);
    CHECK_EQ_INT(f->nbtn, 2);
    CHECK_STR(f->btn[0].label, "Enter flash mode");
    CHECK_EQ_INT(f->btn[0].act, SD_ACT_FLASH_MODE);
    CHECK_STR(f->glyph, "download");
}

static void test_glyphs_compiled_in(void)
{
    static const char *const names[] = {"sun", "moon", "awake", "theme", "about", "ghosting", "restart", "download",
                                        "chevr", "back", "check", "x", "alert"};
    for (size_t i = 0; i < sizeof names / sizeof names[0]; i++) {
        const sd_icon_t *ic = sd_icon_find(names[i], 20);
        CHECK(ic != NULL);
        CHECK_EQ_INT(ic->size, 20);
        int ink = 0;
        for (int p = 0; p < 400; p++) ink += ic->a8[p] > 128;
        CHECK(ink > 20 && ink < 300); /* a drawn stroke, not empty, not a block */
    }
    CHECK(sd_icon_find("restart", 28) != NULL);
    CHECK(sd_icon_find("download", 28) != NULL);
    CHECK(sd_icon_find("restart", 24) == NULL);
    CHECK(sd_icon_find("deploy", 20) == NULL);
    CHECK(sd_icon_find(NULL, 20) == NULL);
}

TT_SUITE(run_settings_device_tests, 1000)
{
    RUN(test_bar_quantisation_rule);
    RUN(test_segments_tile_the_bar);
    RUN(test_slider_thumb_and_touch);
    RUN(test_about_texts);
    RUN(test_build_and_built_texts);
    RUN(test_confirmation_pages);
    RUN(test_glyphs_compiled_in);
}
