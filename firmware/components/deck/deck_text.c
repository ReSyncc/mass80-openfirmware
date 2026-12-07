/*
 * Text: UTF-8 cuts at character boundaries, ASCII upper case, the toast texts (the words are deck_strings.h's) and the
 * label's "..." cut. Portable C (host-tested: test_host/test_deck_text.c).
 */
#include <string.h>
#include "deck_internal.h"
#include "deck_strings.h"

size_t deck_utf8_cut(const char *s, size_t n, size_t max)
{
    if (n <= max) return n;
    size_t k = max;
    while (k > 0 && ((uint8_t)s[k] & 0xC0) == 0x80) k--; /* s[k] is the first byte left out: never half a character */
    return k;
}

void deck_copy_cut(char *dst, const char *src, size_t n, size_t max)
{
    size_t k = src ? deck_utf8_cut(src, n, max) : 0;
    if (k) memcpy(dst, src, k);
    dst[k] = '\0';
}

void deck_first_chars(char *dst, size_t dst_n, const char *s, unsigned chars)
{
    size_t k = 0;
    unsigned c = 0;
    if (!dst_n) return;
    while (s && s[k]) {
        size_t start = k++;
        while (s[k] && ((uint8_t)s[k] & 0xC0) == 0x80) k++;
        if (++c > chars || k + 1 > dst_n) {
            k = start;
            break;
        }
    }
    if (k) memcpy(dst, s, k);
    dst[k] = '\0';
}

void deck_upper(char *dst, size_t dst_n, const char *s)
{
    size_t k = 0;
    if (!dst_n) return;
    for (; s && s[k] && k + 1 < dst_n; k++) dst[k] = (s[k] >= 'a' && s[k] <= 'z') ? (char)(s[k] - 'a' + 'A') : s[k];
    dst[k] = '\0';
}

/* append src to out (cap bytes with the NUL) at a character boundary */
static void append(char *out, size_t cap, const char *src)
{
    size_t have = strlen(out), n = strlen(src);
    if (have + 1 >= cap) return;
    size_t k = deck_utf8_cut(src, n, cap - 1 - have);
    memcpy(out + have, src, k);
    out[have + k] = '\0';
}

void deck_toast_text(char out[DECK_TOAST_MAX], deck_text_t t, const char *label, const char *reason)
{
    out[0] = '\0';
    append(out, DECK_TOAST_MAX, label && label[0] ? label : DECK_STR_NO_LABEL);
    switch (t) {
    case DECK_TEXT_FINISHED:
        append(out, DECK_TOAST_MAX, DECK_STR_FINISHED);
        break;
    case DECK_TEXT_NEEDS_COMPUTER:
        append(out, DECK_TOAST_MAX, DECK_STR_NEEDS_COMPUTER);
        break;
    case DECK_TEXT_FAILED:
    default:
        append(out, DECK_TOAST_MAX, DECK_STR_FAILED);
        if (reason) {
            append(out, DECK_TOAST_MAX, DECK_STR_REASON_SEP);
            append(out, DECK_TOAST_MAX, reason);
        }
        break;
    }
}

void deck_ellipsis(char *out, size_t out_n, const char *text, int max_w, deck_width_fn width, void *ctx)
{
    size_t n = strlen(text);
    if (!out_n) return;
    if (!width || width(ctx, text, n) <= max_w || n + 1 > out_n || out_n < 4) {
        deck_copy_cut(out, text, n, out_n - 1);
        return;
    }
    /* the longest prefix that fits with "..." after it */
    size_t k = n;
    while (k > 0) {
        k = deck_utf8_cut(text, n, k - 1);
        char tmp[DECK_LABEL_MAX + 8];
        if (k + 4 > sizeof tmp) continue;
        memcpy(tmp, text, k);
        memcpy(tmp + k, "...", 4);
        if (width(ctx, tmp, k + 3) <= max_w) break;
    }
    size_t m = k + 3 + 1 <= out_n ? k : 0;
    memcpy(out, text, m);
    memcpy(out + m, "...", 3);
    out[m + 3] = '\0';
}
