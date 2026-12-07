/*
 * Text: cuts at UTF-8 character boundaries (labels, reasons, badges), ASCII upper case, the toast texts (composed from
 * deck_strings.h: the expectations below are built from the same words, so a wording change needs no test edit) and
 * the label's "..." cut.
 */
#include <string.h>
#include "deck_strings.h"
#include "deck_test_util.h"

static void test_utf8_cut(void)
{
    CHECK_EQ_INT(deck_utf8_cut("abc", 3, 48), 3);
    CHECK_EQ_INT(deck_utf8_cut("abcdef", 6, 4), 4);
    const char *e = "\xc3\xa9\xc3\xa9\xc3\xa9"; /* "ééé" */
    CHECK_EQ_INT(deck_utf8_cut(e, 6, 5), 4);
    CHECK_EQ_INT(deck_utf8_cut(e, 6, 4), 4);
    CHECK_EQ_INT(deck_utf8_cut(e, 6, 1), 0);
    const char *euro = "\xe2\x82\xac\xe2\x82\xac"; /* "€€" */
    CHECK_EQ_INT(deck_utf8_cut(euro, 6, 5), 3);
    CHECK_EQ_INT(deck_utf8_cut(euro, 6, 3), 3);
    CHECK_EQ_INT(deck_utf8_cut(euro, 6, 2), 0);
    /* a 60-byte reason ("é" x 30) cut to 48 bytes: "é" x 24 (vector deck_ack_reason_cut) */
    char r[61], out[49];
    for (int i = 0; i < 30; i++) memcpy(r + 2 * i, "\xc3\xa9", 2);
    r[60] = '\0';
    deck_copy_cut(out, r, 60, 48);
    CHECK_EQ_INT(strlen(out), 48);
    CHECK(memcmp(out, r, 48) == 0);
    char odd[50];
    memset(odd, 'a', 47);
    memcpy(odd + 47, "\xc3\xa9", 2);
    odd[49] = '\0';
    deck_copy_cut(out, odd, 49, 48); /* 47 + a 2-byte character at the cut */
    CHECK_EQ_INT(strlen(out), 47);
}

static void test_first_chars_and_upper(void)
{
    char b[16];
    deck_first_chars(b, sizeof b, "12345", 3);
    CHECK_STR(b, "123");
    deck_first_chars(b, sizeof b, "99+", 3);
    CHECK_STR(b, "99+");
    deck_first_chars(b, sizeof b, "\xc2\xb0\xc2\xb7x!", 3); /* "°·x!" */
    CHECK_STR(b, "\xc2\xb0\xc2\xb7x");
    deck_first_chars(b, sizeof b, "", 3);
    CHECK_STR(b, "");
    deck_first_chars(b, 3, "abcdef", 3);
    CHECK_STR(b, "ab");
    deck_upper(b, sizeof b, "Sign-off 9:30");
    CHECK_STR(b, "SIGN-OFF 9:30");
    deck_upper(b, sizeof b, "caf\xc3\xa9?");
    CHECK_STR(b, "CAF\xc3\xa9?"); /* a-z only */
}

static void test_toast_texts(void)
{
    char t[DECK_TOAST_MAX];
    deck_toast_text(t, DECK_TEXT_FINISHED, "Deploy", NULL);
    CHECK_STR(t, "Deploy" DECK_STR_FINISHED);
    deck_toast_text(t, DECK_TEXT_FAILED, "Deploy", "exit code 1");
    CHECK_STR(t, "Deploy" DECK_STR_FAILED DECK_STR_REASON_SEP "exit code 1");
    deck_toast_text(t, DECK_TEXT_FAILED, "Deploy", NULL);
    CHECK_STR(t, "Deploy" DECK_STR_FAILED);
    deck_toast_text(t, DECK_TEXT_NEEDS_COMPUTER, "Terminal", NULL);
    CHECK_STR(t, "Terminal" DECK_STR_NEEDS_COMPUTER);
    deck_toast_text(t, DECK_TEXT_FAILED, "", DECK_STR_NO_REPLY);
    CHECK_STR(t, DECK_STR_NO_LABEL DECK_STR_FAILED DECK_STR_REASON_SEP DECK_STR_NO_REPLY);
    deck_toast_text(t, DECK_TEXT_FINISHED, NULL, NULL);
    CHECK_STR(t, DECK_STR_NO_LABEL DECK_STR_FINISHED);
    /* the longest: a 48-byte label and a 48-byte reason, cut at a character boundary below 96 bytes */
    char label[49], reason[49];
    for (int i = 0; i < 16; i++) memcpy(label + 3 * i, "\xe2\x82\xac", 3);
    label[48] = '\0';
    for (int i = 0; i < 24; i++) memcpy(reason + 2 * i, "\xc3\xa9", 2);
    reason[48] = '\0';
    deck_toast_text(t, DECK_TEXT_FAILED, label, reason);
    CHECK(strlen(t) < DECK_TOAST_MAX);
    CHECK(strncmp(t, label, 48) == 0);
    size_t n = strlen(t);
    CHECK(n > 0 && ((uint8_t)t[n - 1] & 0xC0) != 0xC0); /* never ends with a lead byte */
    deck_toast_text(t, DECK_TEXT_FAILED, label, NULL);
    CHECK_STR(t + 48, DECK_STR_FAILED);
}

/* 9 px per character (code point) */
static int nine(void *ctx, const char *s, size_t n)
{
    (void)ctx;
    int w = 0;
    for (size_t i = 0; i < n; i++) w += ((uint8_t)s[i] & 0xC0) != 0x80 ? 9 : 0;
    return w;
}

static void test_ellipsis(void)
{
    char out[DECK_LABEL_MAX + 4];
    deck_ellipsis(out, sizeof out, "TERMINAL", 87, nine, NULL); /* 72 px: fits */
    CHECK_STR(out, "TERMINAL");
    deck_ellipsis(out, sizeof out, "STANDUP MEETING", 87, nine, NULL); /* 135 px: 6 characters + "..." = 81 */
    CHECK_STR(out, "STANDU...");
    deck_ellipsis(out, sizeof out, "ABCDEFGHIJ", 90, nine, NULL); /* exactly 90 px: fits */
    CHECK_STR(out, "ABCDEFGHIJ");
    deck_ellipsis(out, sizeof out, "ABCDEFGHIJK", 90, nine, NULL);
    CHECK_STR(out, "ABCDEFG...");
    deck_ellipsis(out, sizeof out, "\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9", 30, nine, NULL); /* never half a character */
    CHECK_STR(out, "...");
    deck_ellipsis(out, sizeof out, "\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9", 44, nine, NULL);
    CHECK_STR(out, "\xc3\xa9...");
    deck_ellipsis(out, sizeof out, "\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9", 45, nine, NULL);
    CHECK_STR(out, "\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9");
    deck_ellipsis(out, sizeof out, "ABC", 5, nine, NULL);
    CHECK_STR(out, "...");
}

TT_SUITE(run_deck_text_tests, 1000)
{
    RUN(test_utf8_cut);
    RUN(test_first_chars_and_upper);
    RUN(test_toast_texts);
    RUN(test_ellipsis);
}
