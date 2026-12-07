/*
 * home core (home_core.h): the section reader, the stacking rule, the stats strip's columns and values, the chip's
 * name and cut, the dates. Portable C, host-tested (test_host/test_home.c) against the contract's fixtures.
 */
#include <stdio.h>
#include <string.h>
#include "home_core.h"
#include "m80_cbor.h"

/* ------------------------------------------------------------------------------------------------ section */
static const char *const SEC_NAME[] = {"none", "absent", "present", "unreadable", "malformed", "version"};

const char *home_sec_status_name(home_sec_status_t s)
{
    return (unsigned)s < sizeof SEC_NAME / sizeof SEC_NAME[0] ? SEC_NAME[s] : "none";
}

void home_section_default(home_section_t *s, home_sec_status_t status)
{
    memset(s, 0, sizeof *s);
    s->status = status;
    s->media = true;
}

void home_section_read(home_in_status_t in, const uint8_t *data, size_t len, home_section_t *out)
{
    switch (in) {
    case HOME_IN_NONE: home_section_default(out, HOME_SEC_NONE); return;
    case HOME_IN_ABSENT: home_section_default(out, HOME_SEC_ABSENT); return;
    case HOME_IN_PRESENT: break;
    default: home_section_default(out, HOME_SEC_UNREADABLE); return;   /* TOO_LARGE, UNREADABLE */
    }
    if (len > HOME_SECTION_MAX) {
        home_section_default(out, HOME_SEC_UNREADABLE);
        return;
    }
    m80_cbor_item_t top, v;
    uint64_t ver;
    if (!data || !m80_cbor_parse(data, len, &top) || m80_cbor_type(top) != M80_CBOR_MAP ||
        !m80_cbor_map_get(top, "v", &v) || !m80_cbor_get_uint(v, &ver)) {
        home_section_default(out, HOME_SEC_MALFORMED);
        return;
    }
    if (ver != 1) {
        home_section_default(out, HOME_SEC_VERSION);
        return;
    }
    home_section_default(out, HOME_SEC_PRESENT);
    memcpy(out->raw, data, len);
    out->len = (uint16_t)len;
    /* the views below point into our copy, so the entries' offsets are relative to raw */
    m80_cbor_parse(out->raw, len, &top);
    bool b;
    if (m80_cbor_map_get(top, "media", &v) && m80_cbor_get_bool(v, &b)) out->media = b;   /* else true */
    /* "h12": any value or absent, ignored (the format is the keyboard's clock.h12, docs/contracts/clock/) */
    m80_cbor_item_t ws, e, k;
    if (!m80_cbor_map_get(top, "widgets", &ws) || m80_cbor_type(ws) != M80_CBOR_ARRAY) return;   /* no strips */
    int count = m80_cbor_count(ws);
    if (count > HOME_ENTRIES_MAX) count = HOME_ENTRIES_MAX;                 /* the first 8 are considered */
    for (int i = 0; i < count; i++) {
        if (!m80_cbor_array_at(ws, (size_t)i, &e) || m80_cbor_type(e) != M80_CBOR_MAP) continue;
        const char *kind;
        size_t kn;
        if (!m80_cbor_map_get(e, "kind", &k) || !m80_cbor_get_text(k, &kind, &kn) || kn == 0 ||
            kn >= HOME_KIND_MAX)
            continue;                                                       /* skipped: takes no room */
        home_entry_t *x = &out->entry[out->n++];
        x->off = (uint16_t)(e.p - out->raw);
        x->len = (uint16_t)e.n;
        memcpy(x->kind, kind, kn);
        x->kind[kn] = '\0';
    }
}

bool home_section_equal(const home_section_t *a, const home_section_t *b)
{
    if (a->status != b->status || a->media != b->media || a->n != b->n) return false;
    for (int i = 0; i < a->n; i++) {
        if (a->entry[i].len != b->entry[i].len || strcmp(a->entry[i].kind, b->entry[i].kind) != 0 ||
            memcmp(home_entry_bytes(a, i), home_entry_bytes(b, i), a->entry[i].len) != 0)
            return false;
    }
    return true;
}

/* ------------------------------------------------------------------------------------------------ stacking */
int home_stack(const int *h, int n, int *y)
{
    int at = HOME_WIDGETS_Y, placed = 0;
    bool full = false;
    for (int i = 0; i < n; i++) {
        y[i] = -1;
        if (full || h[i] <= 0) continue;
        if (at + h[i] > HOME_WIDGETS_END) {
            full = true;                                                    /* this one and every one after it */
            continue;
        }
        y[i] = at;
        at += h[i] + HOME_WIDGET_GAP;
        placed++;
    }
    return placed;
}

/* ------------------------------------------------------------------------------------------------ strip */
/* hues: ui_hue_t (ui_tokens.h) 1 red, 4 green, 6 blue, 7 purple; the Stats page's hues of the same measures */
static const home_stat_info_t STATS[HOME_STAT_COUNT] = {
    [HOME_STAT_CPU] = {"cpu", "CPU", 6},
    [HOME_STAT_GPU] = {"gpu", "GPU", 7},
    [HOME_STAT_MEM] = {"mem", "MEM", 4},
    [HOME_STAT_GPU_MEM] = {"gpu_mem", "GPU MEM", 7},
    [HOME_STAT_CPU_TEMP] = {"cpu_temp", "TEMP", 1},
    [HOME_STAT_GPU_TEMP] = {"gpu_temp", "GPU TEMP", 1},
};

int home_stat_parse(const char *s, size_t n)
{
    if (!s) return -1;
    for (int i = 0; i < HOME_STAT_COUNT; i++)
        if (strlen(STATS[i].key) == n && memcmp(STATS[i].key, s, n) == 0) return i;
    return -1;
}

const home_stat_info_t *home_stat_info(int id) { return id >= 0 && id < HOME_STAT_COUNT ? &STATS[id] : NULL; }

bool home_strip_cols(const uint8_t *entry, size_t len, int cols[HOME_STRIP_COLS])
{
    for (int k = 0; k < HOME_STRIP_COLS; k++) cols[k] = -1;
    m80_cbor_item_t e, keys, it;
    if (!entry || !m80_cbor_parse(entry, len, &e) || m80_cbor_type(e) != M80_CBOR_MAP) return false;
    if (!m80_cbor_map_get(e, "keys", &keys) || m80_cbor_type(keys) != M80_CBOR_ARRAY) return false;
    const int count = m80_cbor_count(keys);
    for (int k = 0; k < HOME_STRIP_COLS && k < count; k++) {               /* extra keys ignored, missing ones empty */
        const char *s;
        size_t n;
        if (m80_cbor_array_at(keys, (size_t)k, &it) && m80_cbor_get_text(it, &s, &n)) cols[k] = home_stat_parse(s, n);
    }
    return true;
}

#define DASH "\xE2\x80\x94" /* U+2014 */
#define DEG "\xC2\xB0"      /* U+00B0 */

/* whole percent of a x10 value: min(100, (v + 5) div 10) */
static unsigned pct_x10(unsigned v)
{
    unsigned p = (v + 5) / 10;
    return p > 100 ? 100 : p;
}

/* used of total as a whole percent, halves up: min(100, (200 used + total) div (2 total)) */
static unsigned pct_of(uint32_t used, uint32_t total)
{
    uint64_t p = (200ull * used + total) / (2ull * total);
    return p > 100 ? 100 : (unsigned)p;
}

/* whole degrees of a x10 value: floor((v + 5) / 10), clamped to -99 .. 999 */
static int deg_x10(int32_t v)
{
    int64_t t = (int64_t)v + 5;
    int64_t d = t >= 0 ? t / 10 : -((-t + 9) / 10);
    return d < -99 ? -99 : d > 999 ? 999 : (int)d;
}

bool home_strip_value(int id, const m80_stats_t *s, char *buf, size_t n)
{
    const uint32_t p = s ? s->present : 0;
    switch (id) {
    case HOME_STAT_CPU:
        if (!(p & M80_STAT_CPU)) break;
        snprintf(buf, n, "%u%%", pct_x10(s->cpu));
        return true;
    case HOME_STAT_GPU:
        if (!(p & M80_STAT_GPU)) break;
        snprintf(buf, n, "%u%%", pct_x10(s->gpu));
        return true;
    case HOME_STAT_MEM:
        if (!(p & M80_STAT_MEM_USED) || !(p & M80_STAT_MEM_TOTAL) || s->mem_total == 0) break;
        snprintf(buf, n, "%u%%", pct_of(s->mem_used, s->mem_total));
        return true;
    case HOME_STAT_GPU_MEM:
        if (!(p & M80_STAT_GPU_MEM_USED) || !(p & M80_STAT_GPU_MEM_TOTAL) || s->gpu_mem_total == 0) break;
        snprintf(buf, n, "%u%%", pct_of(s->gpu_mem_used, s->gpu_mem_total));
        return true;
    case HOME_STAT_CPU_TEMP:
        if (!(p & M80_STAT_CPU_TEMP)) break;
        snprintf(buf, n, "%d" DEG, deg_x10(s->cpu_temp));
        return true;
    case HOME_STAT_GPU_TEMP:
        if (!(p & M80_STAT_GPU_TEMP)) break;
        snprintf(buf, n, "%d" DEG, deg_x10(s->gpu_temp));
        return true;
    default: break;
    }
    snprintf(buf, n, "%s", DASH);
    return false;
}

uint32_t home_strip_stale_ms(uint32_t interval_ms)
{
    const uint64_t t = 3ull * interval_ms;
    return t < 3000 ? 3000 : t > UINT32_MAX ? UINT32_MAX : (uint32_t)t;
}

/* ------------------------------------------------------------------------------------------------ chip */
static void upper_copy(const char *src, char *out, size_t n)
{
    size_t i = 0;
    for (; src[i] && i + 1 < n; i++) {
        char c = src[i];
        out[i] = (c >= 'a' && c <= 'z') ? (char)(c - 'a' + 'A') : c;
    }
    out[i] = '\0';
}

void home_chip_name(const char *profile_name, const char *host_name, char *out, size_t n)
{
    if (!n) return;
    const char *src = profile_name && profile_name[0] ? profile_name
                      : host_name && host_name[0]     ? host_name
                                                      : "COMPUTER";
    upper_copy(src, out, n);
}

int home_cut(const char *text, int max_w, home_width_fn width, void *ctx, char *out, size_t n)
{
    if (!n) return 0;
    const size_t len = strlen(text);
    int w = width(ctx, text, len);
    if (w <= max_w || len == 0) {
        snprintf(out, n, "%s", text);
        return w;
    }
    char tmp[HOME_CHIP_TEXT + 4];
    size_t keep = len < HOME_CHIP_TEXT ? len : HOME_CHIP_TEXT;
    for (;;) {
        /* drop the last character (a whole UTF-8 sequence), then trailing spaces */
        if (keep > 0) {
            keep--;
            while (keep > 0 && ((unsigned char)text[keep] & 0xC0) == 0x80) keep--;
        }
        size_t k = keep;
        while (k > 0 && text[k - 1] == ' ') k--;
        memcpy(tmp, text, k);
        memcpy(tmp + k, "...", 4);
        w = width(ctx, tmp, k + 3);
        if (w <= max_w || keep == 0) {
            snprintf(out, n, "%s", tmp);
            return w;
        }
    }
}

/* ------------------------------------------------------------------------------------------------ date */
static const char *const DAY[7] = {"SUNDAY", "MONDAY", "TUESDAY", "WEDNESDAY", "THURSDAY", "FRIDAY", "SATURDAY"};
static const char *const MONTH[12] = {"JANUARY", "FEBRUARY", "MARCH",     "APRIL",   "MAY",      "JUNE",
                                      "JULY",    "AUGUST",   "SEPTEMBER", "OCTOBER", "NOVEMBER", "DECEMBER"};

static int wrap(int v, int m) { return ((v % m) + m) % m; }

void home_date_long(const struct tm *t, char *buf, size_t n)
{
    snprintf(buf, n, "%s %d %s", DAY[wrap(t->tm_wday, 7)], t->tm_mday, MONTH[wrap(t->tm_mon, 12)]);
}

void home_date_short(const struct tm *t, char *buf, size_t n)
{
    snprintf(buf, n, "%.3s %d %.3s", DAY[wrap(t->tm_wday, 7)], t->tm_mday, MONTH[wrap(t->tm_mon, 12)]);
}
