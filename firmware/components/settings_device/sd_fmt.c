/* Pure helpers of the Settings page (sd_fmt.h); portable C, host-tested. Also the glyph lookup of sd_icons.h. */
#include <stdio.h>
#include <string.h>
#include "sd_fmt.h"
#include "sd_icons.h"

int sd_bar_lit(int value, int full, int n)
{
    if (full <= 0 || value <= 0) return 0;
    if (value >= full) return n;
    int lit = (2 * value * n + full) / (2 * full); /* round(f x n), halves up */
    if (lit < 1) lit = 1;                          /* f > 0: at least one */
    if (lit > n - 1) lit = n - 1;                  /* f < 1: at most n - 1 */
    return lit;
}

void sd_bar_segment(int k, int n, int w, int *x0, int *x1)
{
    *x0 = k * (w + SD_BAR_GAP) / n;
    *x1 = (k + 1) * (w + SD_BAR_GAP) / n - SD_BAR_GAP;
}

int sd_bar_fill_w(int level, int w, int h)
{
    if (level <= 0) return 0;
    if (level > 100) level = 100;
    int fw = (level * w + 50) / 100;
    return fw < h ? h : fw;
}

static int clamp(int v, int lo, int hi) { return v < lo ? lo : v > hi ? hi : v; }

int sd_slider_thumb_x(int level, bool solid)
{
    int c;
    if (solid) {
        c = sd_bar_fill_w(level, SD_ROW_W, 20);
    } else {
        int lit = sd_bar_lit(level, 100, SD_BAR_SEGMENTS), x0, x1;
        if (lit == 0) return SD_THUMB_MIN;
        sd_bar_segment(lit - 1, SD_BAR_SEGMENTS, SD_ROW_W, &x0, &x1);
        c = x1 + SD_BAR_GAP / 2; /* the middle of the gap after the last lit segment */
    }
    return clamp(c, SD_THUMB_MIN, SD_THUMB_MAX);
}

int sd_slider_level_at(int x, int min)
{
    x = clamp(x, 0, SD_ROW_W);
    return clamp((x * 100 + SD_ROW_W / 2) / SD_ROW_W, min, 100);
}

void sd_fmt_storage(char *buf, size_t n, bool mounted, uint64_t total, uint64_t free_bytes)
{
    if (!mounted || total == 0) {
        snprintf(buf, n, "NO CARD");
        return;
    }
    const uint64_t gib = 1ull << 30;
    uint64_t used = free_bytes < total ? total - free_bytes : 0;
    unsigned long long u = (used * 10 + gib / 2) / gib, t = (total * 10 + gib / 2) / gib;
    snprintf(buf, n, "%llu.%llu\tOF %llu.%llu GB", u / 10, u % 10, t / 10, t % 10);
}

void sd_fmt_keyboard(char *buf, size_t n, const uint8_t *device_id, size_t len)
{
    if (device_id && len >= 2)
        snprintf(buf, n, "MASS 80 \xC2\xB7 %02X%02X", device_id[len - 2], device_id[len - 1]);
    else
        snprintf(buf, n, "MASS 80");
}

void sd_fmt_upper(char *dst, size_t n, const char *src)
{
    if (!n) return;
    size_t i = 0;
    for (; src && src[i] && i + 1 < n; i++) {
        char c = src[i];
        dst[i] = (c >= 'a' && c <= 'z') ? (char)(c - 'a' + 'A') : c;
    }
    dst[i] = 0;
}

void sd_fmt_computer(char *dst, size_t n, const char *profile_name, const char *host_name)
{
    const char *name = profile_name && profile_name[0] ? profile_name
                       : host_name && host_name[0]     ? host_name
                                                       : "Computer";
    snprintf(dst, n, "%s", name);
}

void sd_fmt_build(char *buf, size_t n, const char *build, bool with_profile)
{
    if (!n) return;
    buf[0] = 0;
    if (!build) return;
    const char *dash = strchr(build, '-');
    size_t head = dash ? (size_t)(dash - build) : strlen(build);
    snprintf(buf, n, "%.*s%s", (int)(head < 8 ? head : 8), build, with_profile && dash ? dash : "");
}

void sd_fmt_built(char *buf, size_t n, const char *date, const char *time)
{
    static const char MONTHS[] = "JanFebMarAprMayJunJulAugSepOctNovDec";
    if (!n) return;
    buf[0] = 0;
    if (!date || !date[0]) return;
    char mon[4] = "";
    unsigned day = 0, year = 0, hh = 0, mm = 0;
    int used = 0;
    const char *m = NULL;
    if (sscanf(date, "%3s %u %u%n", mon, &day, &year, &used) == 3 && date[used] == 0 && strlen(mon) == 3)
        m = strstr(MONTHS, mon);
    if (!m || (m - MONTHS) % 3 != 0 || day < 1 || day > 31 || year < 2000 || year > 9999) {
        sd_fmt_upper(buf, n, date);
        return;
    }
    char abbr[4] = {m[0], m[1], m[2], 0}, up[4];
    sd_fmt_upper(up, sizeof up, abbr); /* "NOV" */
    used = 0;
    if (time && sscanf(time, "%2u:%2u%n", &hh, &mm, &used) == 2 && used == 5 && hh < 24 && mm < 60)
        snprintf(buf, n, "%02u %s %04u %02u:%02u", day, up, year, hh, mm);
    else
        snprintf(buf, n, "%02u %s %04u", day, up, year);
}

/* The consequence lines are split by hand where a sentence or a phrase ends: each fits 448 px in type.mono-s
 * (Geist Mono 14, tracking 1: about 47 characters). */
static const sd_confirm_t CONFIRMS[SD_CONFIRM_COUNT] = {
    [SD_CONFIRM_RESTART] = {
        .glyph = "restart",
        .question = "Restart keyboard?",
        .consequence = "THE SCREEN GOES DARK FOR A FEW SECONDS.\nYOUR SETTINGS ARE KEPT.",
        .lines = 2,
        .nbtn = 3,
        .btn = {
            {SD_CONFIRM_BTN_PRIMARY, SD_CONFIRM_PRIMARY_Y, "Restart", SD_ACT_RESTART},
            {SD_CONFIRM_BTN_SECONDARY, SD_CONFIRM_SECONDARY_Y, "Restart in safe mode", SD_ACT_RESTART_SAFE},
            {SD_CONFIRM_BTN_PLAIN, SD_CONFIRM_CANCEL_Y, "Cancel", SD_ACT_CANCEL},
        },
    },
    /* Enter flash mode (the owner's request; design/screens/keyboard/settings.md, approved 2026-11-14): its own row
     * on About, so this page is its confirmation, with one action. */
    [SD_CONFIRM_FLASH] = {
        .glyph = SD_GLYPH_FLASH_MODE,
        .question = "Enter flash mode?",
        .consequence = "THE SCREEN STOPS SO FIRMWARE CAN BE INSTALLED.\nTO LEAVE, UNPLUG THE KEYBOARD AND PLUG IT IN.",
        .lines = 2,
        .nbtn = 2,
        .btn = {
            {SD_CONFIRM_BTN_PRIMARY, SD_CONFIRM_PRIMARY_Y, "Enter flash mode", SD_ACT_FLASH_MODE},
            {SD_CONFIRM_BTN_PLAIN, SD_CONFIRM_CANCEL_Y, "Cancel", SD_ACT_CANCEL},
        },
    },
};

const sd_confirm_t *sd_confirm(sd_confirm_id_t id)
{
    return (unsigned)id < SD_CONFIRM_COUNT ? &CONFIRMS[id] : NULL;
}

const sd_icon_t *sd_icon_find(const char *name, int size)
{
    for (size_t i = 0; name && i < SD_ICON_COUNT; i++)
        if (SD_ICONS[i].size == size && strcmp(SD_ICONS[i].name, name) == 0) return &SD_ICONS[i];
    return NULL;
}

/* ------------------------------------------------------------------------------------------------ toast */
/* The start of the UTF-8 character at or before byte i of s (a continuation byte is never a boundary). */
static size_t char_start(const char *s, size_t i)
{
    while (i > 0 && ((unsigned char)s[i] & 0xC0u) == 0x80u) i--;
    return i;
}

/* Copy len bytes of s and a NUL into out (n bytes; cut at a character boundary if it does not fit); the length. */
static size_t put(char *out, size_t n, size_t at, const char *s, size_t len)
{
    if (at >= n) return at;
    if (at + len > n - 1) len = char_start(s, n - 1 - at);
    memcpy(out + at, s, len);
    out[at + len] = '\0';
    return at + len;
}

/* The longest prefix of s[0..len) that, with "..." after it, is at most room px: its length (0 if none fits);
 * trailing spaces dropped when drop_spaces. */
static size_t fit_prefix(const char *s, size_t len, size_t room, bool drop_spaces, sd_text_width_t width, void *ctx,
                         char *tmp, size_t tn)
{
    size_t k = char_start(s, len);
    for (;;) {
        size_t p = k;
        if (drop_spaces) while (p > 0 && s[p - 1] == ' ') p--;
        if (p == 0) return 0;
        size_t m = put(tmp, tn, 0, s, p);
        m = put(tmp, tn, m, SD_TOAST_DOTS, sizeof SD_TOAST_DOTS - 1);
        if ((size_t)width(tmp, m, ctx) <= room) return p;
        k = char_start(s, p - 1);
    }
}

/* The whole line cut with "..." at its end to SD_TOAST_TEXT_W (as LVGL's LV_LABEL_LONG_DOT would). */
static size_t cut_line(const char *s, size_t len, sd_text_width_t width, void *ctx, char *out, size_t n)
{
    char tmp[160];
    const size_t p = fit_prefix(s, len, SD_TOAST_TEXT_W, false, width, ctx, tmp, sizeof tmp);
    size_t m = put(out, n, 0, s, p);
    return put(out, n, m, SD_TOAST_DOTS, sizeof SD_TOAST_DOTS - 1);
}

size_t sd_fmt_toast_fit(const char *text, sd_text_width_t width, void *ctx, char *out, size_t n)
{
    static const char *const FINAL[] = {" failed", " finished", " needs the computer"};
    if (!out || !n) return 0;
    out[0] = '\0';
    if (!text) return 0;
    const size_t len = strlen(text);
    if ((size_t)width(text, len, ctx) <= SD_TOAST_TEXT_W) return put(out, n, 0, text, len);
    /* the label: before the first " failed: ", else before a final " failed" / " finished" / " needs the computer" */
    const char *tail = strstr(text, " failed: ");
    for (size_t i = 0; !tail && i < sizeof FINAL / sizeof FINAL[0]; i++) {
        const size_t fl = strlen(FINAL[i]);
        if (len > fl && strcmp(text + len - fl, FINAL[i]) == 0) tail = text + len - fl;
    }
    if (!tail || tail == text) return cut_line(text, len, width, ctx, out, n);
    const size_t label = (size_t)(tail - text), tail_len = len - label;
    const int tail_w = width(tail, tail_len, ctx);
    const size_t room = tail_w < SD_TOAST_TEXT_W - SD_TOAST_LABEL_MIN_W ? (size_t)(SD_TOAST_TEXT_W - tail_w)
                                                                        : SD_TOAST_LABEL_MIN_W;
    char line[160];
    size_t m;
    if ((size_t)width(text, label, ctx) <= room) {
        m = put(line, sizeof line, 0, text, label);                     /* the label fits its room as it is */
    } else {
        char tmp[160];
        const size_t p = fit_prefix(text, label, room, true, width, ctx, tmp, sizeof tmp);
        m = put(line, sizeof line, 0, text, p);
        m = put(line, sizeof line, m, SD_TOAST_DOTS, sizeof SD_TOAST_DOTS - 1);
    }
    m = put(line, sizeof line, m, tail, tail_len);
    if ((size_t)width(line, m, ctx) <= SD_TOAST_TEXT_W) return put(out, n, 0, line, m);
    return cut_line(line, m, width, ctx, out, n);                         /* a long reason that is not ours */
}
