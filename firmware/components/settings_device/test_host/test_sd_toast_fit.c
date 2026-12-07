/*
 * The toast's room rule (sd_fmt_toast_fit, design/components/keyboard/toast.md "Room"; settings-device contract amended
 * 2026-11-15): with a fake width (a fixed number of px per byte) and with Geist's own advances for type.text-m (the
 * compiled-in m80_font_geist_text_m.c, kerning left out). The drawn result in the emulator, measured by LVGL itself:
 * tests/test_m80fw_settings_device.py test_toast_room_rule.
 */
#include <string.h>
#include "tiny_test.h"
#include "../sd_fmt.h"

/* a fixed number of px per byte (ctx: an int) */
static int fake_w(const char *s, size_t len, void *ctx)
{
    (void)s;
    return (int)len * *(const int *)ctx;
}

/* firmware/components/ui/fonts/m80_font_geist_text_m.c glyph_dsc adv_w (1/16 px) of U+0020..U+007E, Geist 500 20 px */
static const unsigned short GEIST_M[95] = {
    78,  73,  116, 165, 206, 259, 208, 60,  93,  93,  137, 180, 68,  134, 68,  158, 196, 196, 196, 196, 196, 196, 196, 196,
    196, 196, 97,  97,  175, 174, 175, 182, 296, 220, 220, 228, 224, 195, 190, 228, 229, 90,  194, 210, 186, 285, 238, 240,
    210, 238, 218, 209, 182, 222, 220, 310, 202, 190, 180, 116, 150, 116, 140, 178, 82,  181, 194, 180, 194, 184, 132, 194,
    189, 82,  91,  195, 90,  283, 189, 188, 194, 194, 126, 172, 131, 188, 179, 265, 194, 177, 177, 126, 88,  126, 167,
};

/* LVGL's sum: each glyph's advance rounded to a whole px ((adv_w + 8) >> 4); a UTF-8 sequence beyond ASCII counts as
 * one glyph of 12 px (Latin-1 letters are about that wide) */
static int geist_w(const char *s, size_t len, void *ctx)
{
    (void)ctx;
    int w = 0;
    for (size_t i = 0; i < len; i++) {
        const unsigned char c = (unsigned char)s[i];
        if (c >= 0x20 && c < 0x7F) w += (GEIST_M[c - 0x20] + 8) >> 4;
        else if ((c & 0xC0u) != 0x80u) w += 12;
    }
    return w;
}

static int geist(const char *s) { return geist_w(s, strlen(s), NULL); }

static size_t s_fit_n;                       /* what the last fit() returned: the length written */
static const char *fit(const char *text, sd_text_width_t w, void *ctx)
{
    static char out[160];
    s_fit_n = sd_fmt_toast_fit(text, w, ctx, out, sizeof out);
    return out;
}

/* a cut label: "<prefix>..." in at most room px, and one more character (or the spaces it dropped and one more) would
 * not fit */
static void check_label_cut(const char *drawn, const char *label, int room)
{
    const char *dots = strstr(drawn, "...");
    CHECK(dots != NULL);
    if (!dots) return;
    const size_t p = (size_t)(dots - drawn);
    CHECK(p > 0 && strncmp(drawn, label, p) == 0);
    CHECK(drawn[p - 1] != ' ');                                      /* no space before the dots */
    CHECK(geist_w(drawn, p + 3, NULL) <= room);
    size_t q = p;
    while (label[q] == ' ') q++;
    char longer[160];
    memcpy(longer, label, q + 1);
    memcpy(longer + q + 1, "...", 4);
    CHECK(geist(longer) > room);
}

static void test_fits_as_it_is(void)
{
    const int unit = 10;                                             /* 38 bytes fit */
    CHECK_STR(fit("Theme failed: unknown theme", fake_w, (void *)&unit), "Theme failed: unknown theme");
    CHECK_STR(fit("Theme failed: unknown theme", geist_w, NULL), "Theme failed: unknown theme");
    CHECK_STR(fit("Mute needs the computer", geist_w, NULL), "Mute needs the computer");
    CHECK_STR(fit("Deploy finished", geist_w, NULL), "Deploy finished");
    char exact[39];
    memset(exact, 'a', 38);
    exact[38] = 0;
    CHECK_STR(fit(exact, fake_w, (void *)&unit), exact);             /* 380 px: fits */
    CHECK_STR(fit("", geist_w, NULL), "");
    CHECK_STR(fit(NULL, geist_w, NULL), "");
}

static void test_the_label_gives_way_to_the_reason(void)
{
    /* the design's example: the label is cut, " failed: computer locked" stays whole */
    const char *t = "Open the project folder in the editor failed: computer locked";
    CHECK(geist(t) > SD_TOAST_TEXT_W);
    const char *d = fit(t, geist_w, NULL);
    CHECK_STR(d, "Open the proj... failed: computer locked");
    CHECK_EQ_INT(s_fit_n, strlen(d));
    CHECK(geist(d) <= SD_TOAST_TEXT_W);
    check_label_cut(d, "Open the project folder in the editor", SD_TOAST_TEXT_W - geist(" failed: computer locked"));
    /* fake width: 10 px a byte, " failed: x" leaves 384 - 100 = 284: "<25 bytes>..." (280 px) */
    const int unit = 10;
    d = fit("abcdefghijklmnopqrstuvwxyz0123456789ABCD failed: x", fake_w, (void *)&unit);
    CHECK_STR(d, "abcdefghijklmnopqrstuvwxy... failed: x");
    /* the spaces before the cut go */
    d = fit("abcdefghijklmnopqrstuvwx yz0123456789ABCD failed: x", fake_w, (void *)&unit);
    CHECK_STR(d, "abcdefghijklmnopqrstuvwx... failed: x");
}

static void test_a_cut_label_keeps_126_px(void)
{
    /* a reason of about 190 px (ours are at most 190): the label is cut to its 126 px floor and the reason stays whole */
    const char *label = "Open the project folder in the editor";
    CHECK(geist("theme needs fixing") <= 190);
    const char *d = fit("Open the project folder in the editor failed: theme needs fixing", geist_w, NULL);
    CHECK_STR(d, "Open the pr... failed: theme needs fixing");
    CHECK(geist(d) <= SD_TOAST_TEXT_W);
    check_label_cut(d, label, SD_TOAST_LABEL_MIN_W);
    CHECK(strstr(d, " failed: theme needs fixing") == d + strlen(d) - strlen(" failed: theme needs fixing"));
    /* a long reason that is not ours (an OS message, 300 px): the label at its floor, then the line cut at its end */
    const char *os = "Open the project folder in the editor failed: the system said that the file could not be opened";
    d = fit(os, geist_w, NULL);
    CHECK_STR(d, "Open the pr... failed: the system said th...");
    CHECK(geist(d) <= SD_TOAST_TEXT_W);
    /* a short label is never cut: "Keep awake" and a 48-byte reason -- the line is cut at its end */
    d = fit("Keep awake failed: the computer refused the request for some reason", geist_w, NULL);
    CHECK_STR(d, "Keep awake failed: the computer refu...");
    /* fake width: a tail of 30 bytes (300 px) leaves 84 -- the room is 126 all the same: "<9 bytes>..." (120 px) */
    const int unit = 10;
    d = fit("abcdefghijklmnopqrstuvwxyz failed: 0123456789abcdefghijk", fake_w, (void *)&unit);
    CHECK(strncmp(d, "abcdefghi... failed: ", 21) == 0);
    CHECK_EQ_INT((int)strlen(d) * unit <= SD_TOAST_TEXT_W, 1);
    CHECK(strcmp(d + strlen(d) - 3, "...") == 0);
}

static void test_other_tails_and_none(void)
{
    const char *d = fit("Open the project folder in the editor finished", geist_w, NULL);
    CHECK_STR(d, "Open the project folder in the... finished");
    d = fit("Open the project folder in the editor needs the computer", geist_w, NULL);
    CHECK_STR(d, "Open the project... needs the computer");
    d = fit("Open the project folder in the editor and also on the other screen failed", geist_w, NULL);
    CHECK(strcmp(d + strlen(d) - strlen("... failed"), "... failed") == 0 && geist(d) <= SD_TOAST_TEXT_W);
    /* " failed: " first: a label that ends in "finished" is still a label */
    d = fit("Copy the folder of the project that has finished failed: no reply", geist_w, NULL);
    CHECK(strstr(d, "... failed: no reply") != NULL);
    /* no tail: the plain cut at the end, as LVGL's LV_LABEL_LONG_DOT */
    d = fit("Open the project folder in the editor and then some more text here", geist_w, NULL);
    CHECK_STR(d, "Open the project folder in the editor a...");
    CHECK(geist(d) <= SD_TOAST_TEXT_W);
    /* the tail at the very start: no label to cut */
    d = fit(" failed: the system said that the file could not be opened at all today", geist_w, NULL);
    CHECK(strcmp(d + strlen(d) - 3, "...") == 0 && geist(d) <= SD_TOAST_TEXT_W && strncmp(d, " failed: ", 9) == 0);
}

static void test_multibyte_and_small_buffers(void)
{
    /* never a cut inside a UTF-8 sequence (Latin-1 letters are two bytes) */
    const int unit = 10;
    const char *t = "\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9"
                    "\xc3\xa9\xc3\xa9\xc3\xa9 failed: no reply";               /* 15 x U+00E9, 30 bytes */
    const char *d = fit(t, fake_w, (void *)&unit);                          /* 47 bytes = 470 px */
    CHECK(strstr(d, "... failed: no reply") != NULL);
    const size_t p = (size_t)(strstr(d, "...") - d);
    CHECK_EQ_INT(p % 2, 0);                                                   /* whole characters */
    CHECK(p * unit + 30 + 170 <= SD_TOAST_TEXT_W);
    for (size_t i = 0; i < p; i += 2) CHECK((unsigned char)d[i] == 0xC3 && (unsigned char)d[i + 1] == 0xA9);
    d = fit("\xc3\xa9t\xc3\xa9 \xc3\xa0 la plage avec les enfants et le chien failed: no reply", geist_w, NULL);
    CHECK(geist(d) <= SD_TOAST_TEXT_W && strstr(d, "... failed: no reply") != NULL);
    for (const unsigned char *c = (const unsigned char *)d; *c; c++)       /* still valid UTF-8 */
        if (*c >= 0xC0) CHECK((c[1] & 0xC0) == 0x80);
    /* the output cut to its buffer, on a character boundary */
    char out[6];
    CHECK_EQ_INT(sd_fmt_toast_fit("Theme failed: unknown theme", geist_w, NULL, out, sizeof out), 5);
    CHECK_STR(out, "Theme");
    CHECK_EQ_INT(sd_fmt_toast_fit("\xc3\xa9\xc3\xa9\xc3\xa9", geist_w, NULL, out, sizeof out), 4);
    CHECK_STR(out, "\xc3\xa9\xc3\xa9");
    CHECK_EQ_INT(sd_fmt_toast_fit("x", geist_w, NULL, NULL, 0), 0);
    CHECK_EQ_INT(sd_fmt_toast_fit("x", geist_w, NULL, out, 0), 0);
    CHECK_EQ_INT(sd_fmt_toast_fit("x", geist_w, NULL, out, 1), 0);
    CHECK_STR(out, "");
}

TT_SUITE(run_sd_toast_fit_tests, 1000)
{
    RUN(test_fits_as_it_is);
    RUN(test_the_label_gives_way_to_the_reason);
    RUN(test_a_cut_label_keeps_126_px);
    RUN(test_other_tails_and_none);
    RUN(test_multibyte_and_small_buffers);
}
