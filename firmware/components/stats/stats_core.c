/* stats core: the layout from stats.cbor, the SUBSCRIBE state and what each card shows (stats_core.h). Portable C. */
#include "stats_core.h"
#include <stdio.h>
#include <string.h>
#include "stats_layout.h"

/* ------------------------------------------------------------------------------------------------ stat ids */
static const char *const NAMES[STATS_ID_COUNT] = {"cpu", "gpu", "mem", "net", "cpu_temp", "gpu_mem", "gpu_temp"};

const char *stats_id_name(int id) { return id >= 0 && id < STATS_ID_COUNT ? NAMES[id] : NULL; }

int stats_id_parse(const char *s, size_t n)
{
    for (int i = 0; i < STATS_ID_COUNT; i++)
        if (strlen(NAMES[i]) == n && memcmp(NAMES[i], s, n) == 0) return i;
    return -1;
}

/* ------------------------------------------------------------------------------------------------ layout */
static const uint8_t DEFAULT_SHOWN[STATS_SHOWN_MAX] = {STATS_CPU, STATS_GPU, STATS_MEM, STATS_NET};

static void default_shown(stats_layout_t *l)
{
    l->n = STATS_SHOWN_MAX;
    memcpy(l->shown, DEFAULT_SHOWN, sizeof l->shown);
}

void stats_layout_default(stats_layout_t *l)
{
    memset(l, 0, sizeof *l);
    default_shown(l);
    l->interval_ms = STATS_INTERVAL_DEFAULT;
    l->from_section = false;
}

void stats_layout_read(const uint8_t *data, size_t len, stats_layout_t *out)
{
    stats_layout_default(out);
    m80_cbor_item_t root, v, shown, iv;
    uint64_t u;
    if (!data || !m80_cbor_parse(data, len, &root) || m80_cbor_type(root) != M80_CBOR_MAP) return;
    if (!m80_cbor_map_get(root, "v", &v) || !m80_cbor_get_uint(v, &u) || u != 1) return;
    if (!m80_cbor_map_get(root, "shown", &shown) || m80_cbor_type(shown) != M80_CBOR_ARRAY) return;

    out->from_section = true;
    out->n = 0;
    const int count = m80_cbor_count(shown);
    for (int i = 0; i < count && out->n < STATS_SHOWN_MAX; i++) {
        m80_cbor_item_t e;
        const char *s;
        size_t sn;
        if (!m80_cbor_array_at(shown, (size_t)i, &e) || !m80_cbor_get_text(e, &s, &sn)) continue; /* not text */
        const int id = stats_id_parse(s, sn);
        if (id < 0) continue; /* not a known id */
        bool repeat = false;
        for (uint8_t k = 0; k < out->n; k++) repeat |= out->shown[k] == id;
        if (!repeat) out->shown[out->n++] = (uint8_t)id;
    }
    if (out->n == 0) default_shown(out);
    if (m80_cbor_map_get(root, "interval_ms", &iv) && m80_cbor_get_uint(iv, &u) && u >= STATS_INTERVAL_MIN &&
        u <= STATS_INTERVAL_MAX)
        out->interval_ms = (uint32_t)u;
}

void stats_layout_of(const profile_section_data_t *d, stats_layout_t *out)
{
    if (d && d->status == PROFILE_SECTION_PRESENT) stats_layout_read(d->data, d->len, out);
    else stats_layout_default(out); /* neutral, absent, too large, unreadable */
}

bool stats_layout_equal(const stats_layout_t *a, const stats_layout_t *b)
{
    return a->n == b->n && memcmp(a->shown, b->shown, a->n) == 0 && a->interval_ms == b->interval_ms &&
           a->from_section == b->from_section;
}

uint32_t stats_stale_ms(uint32_t interval_ms)
{
    const uint64_t t = (uint64_t)interval_ms * 3;
    return t < STATS_STALE_MIN_MS ? STATS_STALE_MIN_MS : t > UINT32_MAX ? UINT32_MAX : (uint32_t)t;
}

/* ------------------------------------------------------------------------------------------------ the store */
static struct {
    void (*lock)(void);
    void (*unlock)(void);
    stats_layout_t layout;
    uint32_t gen;
} S = {.layout = {.n = STATS_SHOWN_MAX, .shown = {STATS_CPU, STATS_GPU, STATS_MEM, STATS_NET},
                  .interval_ms = STATS_INTERVAL_DEFAULT, .from_section = false}};

void stats_store_lock_ops(void (*lock)(void), void (*unlock)(void))
{
    S.lock = lock;
    S.unlock = unlock;
}

static void store_lock(void)
{
    if (S.lock) S.lock();
}

static void store_unlock(void)
{
    if (S.unlock) S.unlock();
}

bool stats_store_set(const stats_layout_t *l)
{
    store_lock();
    const bool changed = !stats_layout_equal(&S.layout, l);
    if (changed) {
        S.layout = *l;
        S.gen++;
    }
    store_unlock();
    return changed;
}

uint32_t stats_store_get(stats_layout_t *out)
{
    store_lock();
    *out = S.layout;
    const uint32_t gen = S.gen;
    store_unlock();
    return gen;
}

uint32_t stats_layout_interval_ms(void)
{
    store_lock();
    const uint32_t ms = S.layout.interval_ms;
    store_unlock();
    return ms;
}

/* ------------------------------------------------------------------------------------------------ subscribe */
void stats_sub_activated(stats_sub_t *s) { s->pending = true; }

void stats_sub_hello(stats_sub_t *s)
{
    s->session++;
    s->has_subscribed = false;
    s->subscribed = 0;
}

bool stats_sub_tick(stats_sub_t *s, bool linked)
{
    if (!s->pending) return false;
    s->pending = false;
    if (!linked) return false;
    s->sent++;
    return true;
}

void stats_sub_answer(stats_sub_t *s, uint32_t session, uint32_t interval_ms, int kind, const uint8_t *payload,
                      size_t plen)
{
    if (session != s->session || kind != 1) return; /* another session's, an ERR, no answer: nothing (not retried) */
    m80_cbor_item_t it;
    if (!payload || !m80_cbor_parse(payload, plen, &it) || m80_cbor_type(it) != M80_CBOR_MAP) return;
    s->has_subscribed = true;
    s->subscribed = interval_ms;
}

int stats_subscribe_payload(uint32_t interval_ms, uint8_t *buf, size_t cap)
{
    m80_cbor_writer_t w;
    m80_cbor_writer_init(&w, buf, cap);
    m80_cbor_map_begin(&w);
    m80_cbor_kv_uint(&w, "interval_ms", interval_ms);
    m80_cbor_map_end(&w);
    return m80_cbor_writer_finish(&w);
}

void stats_layout_dbg(const stats_layout_t *l, const stats_sub_t *s, m80_cbor_writer_t *w)
{
    m80_cbor_map_begin(w);
    m80_cbor_put_text(w, "shown");
    m80_cbor_array_begin(w);
    for (uint8_t i = 0; i < l->n; i++) m80_cbor_put_text(w, stats_id_name(l->shown[i]));
    m80_cbor_array_end(w);
    m80_cbor_kv_uint(w, "interval_ms", l->interval_ms);
    m80_cbor_kv_text(w, "source", l->from_section ? "section" : "default");
    m80_cbor_put_text(w, "subscribed");
    if (s && s->has_subscribed) m80_cbor_put_uint(w, s->subscribed);
    else m80_cbor_put_null(w);
    m80_cbor_map_end(w);
}

/* ------------------------------------------------------------------------------------------------ formats */
#define DASH "\xE2\x80\x94"  /* U+2014, in type.num-l and type.mono-s */
#define DOT " \xC2\xB7 "     /* " · " */
#define DEG "\xC2\xB0"       /* ° */

/* round(value * 10 / div), halves up, without overflow for any uint64 */
static uint64_t x10_div(uint64_t value, uint64_t div) { return (value / div) * 10 + ((value % div) * 10 + div / 2) / div; }
/* round(value / div), halves up */
static uint64_t round_div(uint64_t value, uint64_t div) { return value / div + ((value % div) >= div - value % div ? 1 : 0); }

void stats_fmt_pct(char *b, size_t n, uint32_t x10)
{
    if (x10 > 1000) x10 = 1000;
    snprintf(b, n, "%u", (unsigned)((x10 + 5) / 10));
}

void stats_fmt_temp(char *b, size_t n, int32_t x10)
{
    const int64_t v = x10;
    const int64_t w = v >= 0 ? (v + 5) / 10 : -((-v + 5) / 10);
    snprintf(b, n, "%lld", (long long)w);
}

void stats_fmt_ghz(char *b, size_t n, uint32_t mhz)
{
    const uint32_t c = (uint32_t)(((uint64_t)mhz + 5) / 10); /* GHz x 100 */
    snprintf(b, n, "%u.%02u", (unsigned)(c / 100), (unsigned)(c % 100));
}

void stats_fmt_gb(char *b, size_t n, uint32_t mib)
{
    const uint64_t t = x10_div(mib, 1024);
    if (t < 1000) snprintf(b, n, "%u.%u", (unsigned)(t / 10), (unsigned)(t % 10));
    else snprintf(b, n, "%llu", (unsigned long long)round_div(mib, 1024));
}

void stats_fmt_gb_total(char *b, size_t n, uint32_t mib)
{
    const uint64_t t = x10_div(mib, 1024);
    if (t % 10 == 0) snprintf(b, n, "%llu", (unsigned long long)(t / 10));
    else if (t < 100) snprintf(b, n, "%u.%u", (unsigned)(t / 10), (unsigned)(t % 10));
    else snprintf(b, n, "%llu", (unsigned long long)round_div(mib, 1024));
}

void stats_fmt_rate(char *b, size_t n, char *unit, size_t un, uint64_t v)
{
    static const char *const UNITS[] = {"KB/s", "MB/s", "GB/s", "TB/s"};
    if (v < 1024) {
        snprintf(b, n, "%u", (unsigned)v);
        snprintf(unit, un, "B/s");
        return;
    }
    uint64_t div = 1024;
    for (int u = 0;; u++, div *= 1024) {
        const uint64_t t = x10_div(v, div);
        if (t < 1000) {
            snprintf(b, n, "%u.%u", (unsigned)(t / 10), (unsigned)(t % 10));
            snprintf(unit, un, "%s", UNITS[u]);
            return;
        }
        const uint64_t i = round_div(v, div);
        if (i < 1024 || u == 3) {
            snprintf(b, n, "%llu", (unsigned long long)(i > 9999 ? 9999 : i));
            snprintf(unit, un, "%s", UNITS[u]);
            return;
        }
    }
}

/* ------------------------------------------------------------------------------------------------ cards */
/* hue indices (ui_hue_t; ui_tokens.h is LVGL-free but this file stays independent of the ui component) */
enum { HUE_RED = 1, HUE_ORANGE = 2, HUE_GREEN = 4, HUE_BLUE = 6, HUE_PURPLE = 7 };

static const struct {
    const char *label;
    uint8_t hue;
} CARD[STATS_ID_COUNT] = {
    [STATS_CPU] = {"CPU", HUE_BLUE},           [STATS_GPU] = {"GPU ACTIVE", HUE_PURPLE},
    [STATS_MEM] = {"MEMORY", HUE_GREEN},       [STATS_NET] = {"NETWORK", HUE_ORANGE},
    [STATS_CPU_TEMP] = {"CPU TEMP", HUE_RED},  [STATS_GPU_MEM] = {"GPU MEMORY", HUE_PURPLE},
    [STATS_GPU_TEMP] = {"GPU TEMP", HUE_RED},
};

static bool has(const m80_stats_t *s, uint32_t bits) { return (s->present & bits) == bits; }

static void absent(stats_card_t *c)
{
    c->look = STATS_LOOK_ABSENT;
    snprintf(c->value, sizeof c->value, DASH);
    c->unit[0] = 0;
    snprintf(c->note, sizeof c->note, "NOT AVAILABLE");
    c->num = c->den = 0;
}

static void temp_frac(stats_card_t *c, int32_t x10)
{
    c->num = x10 <= 0 ? 0 : x10 >= 1000 ? 1000 : (uint64_t)x10; /* held between 0 °C and 100 °C */
    c->den = 1000;
}

/* memory and GPU memory: "7.9" "GB", note "OF 32 GB" ("OF — GB" without the total: track only) */
static void memory(stats_card_t *c, const m80_stats_t *s, uint32_t used_bit, uint32_t used, uint32_t total_bit,
                   uint32_t total)
{
    if (!has(s, used_bit)) {
        absent(c);
        return;
    }
    stats_fmt_gb(c->value, sizeof c->value, used);
    snprintf(c->unit, sizeof c->unit, "GB");
    if (has(s, total_bit) && total > 0) {
        char t[STATS_TEXT_LEN + 4];
        stats_fmt_gb_total(t, sizeof t, total);
        snprintf(c->note, sizeof c->note, "OF %s GB", t);
        c->num = used > total ? total : used;
        c->den = total;
    } else {
        snprintf(c->note, sizeof c->note, "OF " DASH " GB");
    }
}

static void net_value(stats_net_t *nv, bool present, uint64_t v)
{
    nv->absent = !present;
    if (present) {
        stats_fmt_rate(nv->value, sizeof nv->value, nv->unit, sizeof nv->unit, v);
    } else {
        snprintf(nv->value, sizeof nv->value, DASH);
        nv->unit[0] = 0;
    }
}

void stats_card_make(int id, const m80_stats_t *s, uint32_t gen, uint32_t age_ms, uint32_t stale_ms,
                     stats_card_t *c)
{
    memset(c, 0, sizeof *c);
    if (id < 0 || id >= STATS_ID_COUNT) id = STATS_CPU;
    c->id = (uint8_t)id;
    c->hue = CARD[id].hue;
    c->label = CARD[id].label;
    c->has_bar = id != STATS_NET;
    c->look = STATS_LOOK_LIVE;
    static const m80_stats_t NONE;
    if (gen == 0 || !s) s = &NONE; /* nothing received yet: every value is missing */
    char a[STATS_TEXT_LEN + 8], b[STATS_TEXT_LEN + 8];

    switch (id) {
    case STATS_CPU:
        if (!has(s, M80_STAT_CPU)) {
            absent(c);
            break;
        }
        stats_fmt_pct(c->value, sizeof c->value, s->cpu);
        snprintf(c->unit, sizeof c->unit, "%%");
        if (has(s, M80_STAT_CPU_MHZ)) {
            stats_fmt_ghz(a, sizeof a, s->cpu_mhz);
            strcat(a, " GHZ");
        } else {
            snprintf(a, sizeof a, DASH);
        }
        if (has(s, M80_STAT_CPU_TEMP)) {
            stats_fmt_temp(b, sizeof b, s->cpu_temp);
            strcat(b, DEG "C");
        } else {
            snprintf(b, sizeof b, DASH);
        }
        snprintf(c->note, sizeof c->note, "%s" DOT "%s", a, b);
        c->num = s->cpu > 1000 ? 1000 : s->cpu;
        c->den = 1000;
        break;
    case STATS_GPU:
        if (!has(s, M80_STAT_GPU)) {
            absent(c);
            break;
        }
        stats_fmt_pct(c->value, sizeof c->value, s->gpu);
        snprintf(c->unit, sizeof c->unit, "%%");
        if (has(s, M80_STAT_GPU_TEMP)) {
            stats_fmt_temp(b, sizeof b, s->gpu_temp);
            snprintf(c->note, sizeof c->note, "TEMP %s" DEG "C", b);
        } else {
            snprintf(c->note, sizeof c->note, "TEMP " DASH);
        }
        c->num = s->gpu > 1000 ? 1000 : s->gpu;
        c->den = 1000;
        break;
    case STATS_MEM:
        memory(c, s, M80_STAT_MEM_USED, s->mem_used, M80_STAT_MEM_TOTAL, s->mem_total);
        break;
    case STATS_GPU_MEM:
        memory(c, s, M80_STAT_GPU_MEM_USED, s->gpu_mem_used, M80_STAT_GPU_MEM_TOTAL, s->gpu_mem_total);
        break;
    case STATS_CPU_TEMP:
    case STATS_GPU_TEMP: {
        const uint32_t bit = id == STATS_CPU_TEMP ? M80_STAT_CPU_TEMP : M80_STAT_GPU_TEMP;
        const int32_t t = id == STATS_CPU_TEMP ? s->cpu_temp : s->gpu_temp;
        if (!has(s, bit)) {
            absent(c);
            break;
        }
        stats_fmt_temp(c->value, sizeof c->value, t);
        snprintf(c->unit, sizeof c->unit, DEG "C");
        temp_frac(c, t);
        break;
    }
    default: /* STATS_NET */
        net_value(&c->up, has(s, M80_STAT_NET_UP), s->net_up);
        net_value(&c->down, has(s, M80_STAT_NET_DOWN), s->net_down);
        if (c->up.absent && c->down.absent) {
            c->look = STATS_LOOK_ABSENT;
            snprintf(c->note, sizeof c->note, "NOT AVAILABLE");
        }
        break;
    }

    if (c->look != STATS_LOOK_ABSENT && gen != 0 && age_ms >= stale_ms) {
        c->look = STATS_LOOK_STALE; /* the last values, muted; the note counts the seconds without an update */
        c->warn = true;
        snprintf(c->note, sizeof c->note, "NO DATA %u S", (unsigned)(age_ms / 1000));
    }
}

/* ------------------------------------------------------------------------------------------------ bars */
int stats_bar_lit(uint64_t num, uint64_t den, int n)
{
    if (den == 0 || num == 0 || n <= 0) return 0;
    if (num >= den) return n;
    uint64_t lit = (2 * num * (uint64_t)n + den) / (2 * den); /* round(f x n), halves up */
    if (lit < 1) lit = 1;
    if (lit > (uint64_t)(n - 1)) lit = (uint64_t)(n - 1);
    return (int)lit;
}

void stats_bar_segment(int k, int n, int w, int *x0, int *x1)
{
    *x0 = k * (w + 4) / n;
    *x1 = (k + 1) * (w + 4) / n - 4;
}

int stats_bar_fill(uint64_t num, uint64_t den, int w, int h)
{
    if (den == 0 || num == 0 || w <= 0) return 0;
    if (num >= den) return w;
    int f = (int)((2 * num * (uint64_t)w + den) / (2 * den));
    return f < h ? h : f;
}
