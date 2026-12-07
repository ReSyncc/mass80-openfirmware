#include "m80_cbor.h"
#include <string.h>
#include <math.h>

/* ======================================================================= writer */

void m80_cbor_writer_init(m80_cbor_writer_t *w, uint8_t *buf, size_t cap)
{
    memset(w, 0, sizeof(*w));
    w->buf = buf;
    w->cap = cap;
}

static void count_item(m80_cbor_writer_t *w)
{
    if (w->depth > 0) w->stack[w->depth - 1].count++;
}

static void put_bytes(m80_cbor_writer_t *w, const void *data, size_t n)
{
    if (w->overflow) return;
    if (n > w->cap - w->len) {
        w->overflow = true;
        return;
    }
    if (n) memcpy(w->buf + w->len, data, n);
    w->len += n;
}

/* Shortest-form head for major type mt and argument v. Returns its length in out[9]. */
static size_t encode_head(uint8_t mt, uint64_t v, uint8_t out[9])
{
    mt <<= 5;
    if (v < 24) { out[0] = mt | (uint8_t)v; return 1; }
    if (v <= 0xFF) { out[0] = mt | 24; out[1] = (uint8_t)v; return 2; }
    if (v <= 0xFFFF) { out[0] = mt | 25; out[1] = (uint8_t)(v >> 8); out[2] = (uint8_t)v; return 3; }
    if (v <= 0xFFFFFFFFull) {
        out[0] = mt | 26;
        for (int i = 0; i < 4; i++) out[1 + i] = (uint8_t)(v >> (24 - 8 * i));
        return 5;
    }
    out[0] = mt | 27;
    for (int i = 0; i < 8; i++) out[1 + i] = (uint8_t)(v >> (56 - 8 * i));
    return 9;
}

static void put_head(m80_cbor_writer_t *w, uint8_t mt, uint64_t v)
{
    uint8_t h[9];
    put_bytes(w, h, encode_head(mt, v, h));
}

void m80_cbor_put_uint(m80_cbor_writer_t *w, uint64_t v) { count_item(w); put_head(w, 0, v); }

void m80_cbor_put_int(m80_cbor_writer_t *w, int64_t v)
{
    count_item(w);
    if (v >= 0) put_head(w, 0, (uint64_t)v);
    else put_head(w, 1, (uint64_t)(-(v + 1)));
}

void m80_cbor_put_bool(m80_cbor_writer_t *w, bool v) { count_item(w); uint8_t b = v ? 0xF5 : 0xF4; put_bytes(w, &b, 1); }
void m80_cbor_put_null(m80_cbor_writer_t *w) { count_item(w); uint8_t b = 0xF6; put_bytes(w, &b, 1); }
void m80_cbor_put_textn(m80_cbor_writer_t *w, const char *s, size_t n) { count_item(w); put_head(w, 3, n); put_bytes(w, s, n); }
void m80_cbor_put_text(m80_cbor_writer_t *w, const char *s) { m80_cbor_put_textn(w, s, strlen(s)); }
void m80_cbor_put_bytes(m80_cbor_writer_t *w, const uint8_t *b, size_t n) { count_item(w); put_head(w, 2, n); put_bytes(w, b, n); }
void m80_cbor_put_raw(m80_cbor_writer_t *w, const uint8_t *item, size_t n) { count_item(w); put_bytes(w, item, n); }

static void container_begin(m80_cbor_writer_t *w, bool is_map)
{
    count_item(w);
    if (w->depth >= M80_CBOR_MAX_DEPTH) {
        w->overflow = true;
        return;
    }
    w->stack[w->depth].start = w->len;
    w->stack[w->depth].count = 0;
    w->stack[w->depth].is_map = is_map;
    w->depth++;
}

void m80_cbor_map_begin(m80_cbor_writer_t *w) { container_begin(w, true); }
void m80_cbor_array_begin(m80_cbor_writer_t *w) { container_begin(w, false); }

/* Rotate buf[0..n) left by k bytes, in place (three reversals). */
static void reverse(uint8_t *p, size_t n)
{
    for (size_t i = 0, j = n; i < j--; i++) {
        uint8_t t = p[i]; p[i] = p[j]; p[j] = t;
    }
}

static void rotate_left(uint8_t *p, size_t n, size_t k)
{
    if (k == 0 || k >= n) return;
    reverse(p, k);
    reverse(p + k, n - k);
    reverse(p, n);
}

static int bytewise_cmp(const uint8_t *a, size_t an, const uint8_t *b, size_t bn)
{
    size_t m = an < bn ? an : bn;
    int c = memcmp(a, b, m);
    if (c) return c;
    return an < bn ? -1 : (an > bn ? 1 : 0);
}

/* Sort the key/value pairs in buf[0..n) by encoded key (insertion sort with in-place rotations;
 * maps in this protocol are small, so O(n^2) byte moves are fine and need no scratch memory). */
static bool sort_pairs(uint8_t *buf, size_t n, uint32_t pairs)
{
    size_t sorted_end = 0; /* buf[0..sorted_end) holds the first i pairs, sorted */
    for (uint32_t i = 0; i < pairs; i++) {
        /* the next pair starts at sorted_end */
        int kl = m80_cbor_check(buf + sorted_end, n - sorted_end, false);
        if (kl < 0) return false;
        int vl = m80_cbor_check(buf + sorted_end + kl, n - sorted_end - kl, false);
        if (vl < 0) return false;
        size_t pair_len = (size_t)kl + (size_t)vl;
        /* find insertion point among the sorted pairs */
        size_t pos = 0;
        while (pos < sorted_end) {
            int pk = m80_cbor_check(buf + pos, n - pos, false);
            int pv = m80_cbor_check(buf + pos + pk, n - pos - pk, false);
            if (bytewise_cmp(buf + sorted_end, (size_t)kl, buf + pos, (size_t)pk) < 0) break;
            pos += (size_t)pk + (size_t)pv;
        }
        /* move [pos, sorted_end + pair_len) so that the new pair comes first */
        rotate_left(buf + pos, sorted_end + pair_len - pos, sorted_end - pos);
        sorted_end += pair_len;
    }
    return true;
}

static void container_end(m80_cbor_writer_t *w, bool is_map)
{
    if (w->overflow) {
        if (w->depth > 0) w->depth--;
        return;
    }
    if (w->depth == 0 || w->stack[w->depth - 1].is_map != is_map) {
        w->overflow = true;
        return;
    }
    w->depth--;
    size_t start = w->stack[w->depth].start;
    uint32_t count = w->stack[w->depth].count;
    if (is_map && (count & 1)) {
        w->overflow = true; /* key without value */
        return;
    }
    uint32_t n_entries = is_map ? count / 2 : count;
    size_t content = w->len - start;
    if (is_map && !sort_pairs(w->buf + start, content, n_entries)) {
        w->overflow = true;
        return;
    }
    uint8_t h[9];
    size_t hl = encode_head(is_map ? 5 : 4, n_entries, h);
    if (hl > w->cap - w->len) {
        w->overflow = true;
        return;
    }
    memmove(w->buf + start + hl, w->buf + start, content);
    memcpy(w->buf + start, h, hl);
    w->len += hl;
}

void m80_cbor_map_end(m80_cbor_writer_t *w) { container_end(w, true); }
void m80_cbor_array_end(m80_cbor_writer_t *w) { container_end(w, false); }

int m80_cbor_writer_finish(const m80_cbor_writer_t *w)
{
    if (w->overflow || w->depth != 0) return -1;
    return (int)w->len;
}

/* ======================================================================= reader */

typedef struct {
    uint8_t mt;
    uint8_t ai;
    uint64_t arg;
    size_t head_len;
} head_t;

static bool read_head(const uint8_t *p, size_t n, head_t *h)
{
    if (n < 1) return false;
    h->mt = p[0] >> 5;
    h->ai = p[0] & 0x1F;
    if (h->ai < 24) {
        h->arg = h->ai;
        h->head_len = 1;
        return true;
    }
    size_t extra;
    switch (h->ai) {
    case 24: extra = 1; break;
    case 25: extra = 2; break;
    case 26: extra = 4; break;
    case 27: extra = 8; break;
    default: return false; /* 28-30 reserved, 31 indefinite length / break: unsupported */
    }
    if (n < 1 + extra) return false;
    uint64_t v = 0;
    for (size_t i = 0; i < extra; i++) v = (v << 8) | p[1 + i];
    h->arg = v;
    h->head_len = 1 + extra;
    return true;
}

/* Returns item length or -1. depth bounds recursion. */
static long check_item(const uint8_t *p, size_t n, int depth)
{
    if (depth > M80_CBOR_MAX_DEPTH) return -1;
    head_t h;
    if (!read_head(p, n, &h)) return -1;
    size_t off = h.head_len;
    switch (h.mt) {
    case 0: case 1:
        return (long)off;
    case 2: case 3:
        if (h.arg > n - off) return -1;
        return (long)(off + h.arg);
    case 4: case 5: {
        uint64_t items = h.arg;
        if (h.mt == 5) {
            if (items > (n - off) / 2) return -1; /* each entry needs at least 2 bytes */
            items *= 2;
        } else if (items > n - off) {
            return -1;
        }
        for (uint64_t i = 0; i < items; i++) {
            long l = check_item(p + off, n - off, depth + 1);
            if (l < 0) return -1;
            off += (size_t)l;
        }
        return (long)off;
    }
    case 6: {
        long l = check_item(p + off, n - off, depth + 1);
        if (l < 0) return -1;
        return (long)(off + (size_t)l);
    }
    case 7:
        if (h.ai == 24 && h.arg < 32) return -1; /* non-canonical simple value encoding is invalid */
        return (long)off;
    }
    return -1;
}

int m80_cbor_check(const uint8_t *buf, size_t n, bool require_exact)
{
    if (!buf || n == 0) return -1;
    long l = check_item(buf, n, 0);
    if (l < 0 || l > 0x7FFFFFFF) return -1;
    if (require_exact && (size_t)l != n) return -1;
    return (int)l;
}

bool m80_cbor_parse(const uint8_t *buf, size_t n, m80_cbor_item_t *out)
{
    int l = m80_cbor_check(buf, n, true);
    if (l < 0) return false;
    out->p = buf;
    out->n = (size_t)l;
    return true;
}

m80_cbor_type_t m80_cbor_type(m80_cbor_item_t it)
{
    if (!it.p || it.n == 0) return M80_CBOR_INVALID;
    return (m80_cbor_type_t)(it.p[0] >> 5);
}

bool m80_cbor_get_uint(m80_cbor_item_t it, uint64_t *v)
{
    head_t h;
    if (!read_head(it.p, it.n, &h) || h.mt != 0) return false;
    *v = h.arg;
    return true;
}

bool m80_cbor_get_int(m80_cbor_item_t it, int64_t *v)
{
    head_t h;
    if (!read_head(it.p, it.n, &h)) return false;
    if (h.arg > (uint64_t)INT64_MAX) return false;
    if (h.mt == 0) { *v = (int64_t)h.arg; return true; }
    if (h.mt == 1) { *v = -1 - (int64_t)h.arg; return true; }
    return false;
}

static double half_to_double(uint16_t hv)
{
    int e = (hv >> 10) & 0x1F;
    int m = hv & 0x3FF;
    double val;
    if (e == 0) val = m / 16777216.0;                       /* m * 2^-24 */
    else if (e != 31) {
        val = (m + 1024);
        int ex = e - 25;
        while (ex > 0) { val *= 2; ex--; }
        while (ex < 0) { val /= 2; ex++; }
    } else val = m == 0 ? (double)INFINITY : (double)NAN;
    return (hv & 0x8000) ? -val : val;
}

bool m80_cbor_get_double(m80_cbor_item_t it, double *v)
{
    head_t h;
    if (!read_head(it.p, it.n, &h)) return false;
    if (h.mt == 0) { *v = (double)h.arg; return true; }
    if (h.mt == 1) { *v = -1.0 - (double)h.arg; return true; }
    if (h.mt != 7) return false;
    if (h.ai == 25) { *v = half_to_double((uint16_t)h.arg); return true; }
    if (h.ai == 26) {
        uint32_t u = (uint32_t)h.arg;
        float f;
        memcpy(&f, &u, sizeof f);
        *v = f;
        return true;
    }
    if (h.ai == 27) {
        uint64_t u = h.arg;
        double d;
        memcpy(&d, &u, sizeof d);
        *v = d;
        return true;
    }
    return false;
}

bool m80_cbor_get_bool(m80_cbor_item_t it, bool *v)
{
    if (it.n < 1) return false;
    if (it.p[0] == 0xF5) { *v = true; return true; }
    if (it.p[0] == 0xF4) { *v = false; return true; }
    return false;
}

static bool get_string(m80_cbor_item_t it, uint8_t mt, const uint8_t **s, size_t *n)
{
    head_t h;
    if (!read_head(it.p, it.n, &h) || h.mt != mt || h.arg > it.n - h.head_len) return false;
    *s = it.p + h.head_len;
    *n = (size_t)h.arg;
    return true;
}

bool m80_cbor_get_text(m80_cbor_item_t it, const char **s, size_t *n)
{
    return get_string(it, 3, (const uint8_t **)s, n);
}

bool m80_cbor_get_bytes(m80_cbor_item_t it, const uint8_t **b, size_t *n)
{
    return get_string(it, 2, b, n);
}

bool m80_cbor_get_text_buf(m80_cbor_item_t it, char *dst, size_t cap)
{
    const char *s;
    size_t n;
    if (!cap || !m80_cbor_get_text(it, &s, &n) || n >= cap) return false;
    memcpy(dst, s, n);
    dst[n] = 0;
    return true;
}

int m80_cbor_count(m80_cbor_item_t it)
{
    head_t h;
    if (!read_head(it.p, it.n, &h) || (h.mt != 4 && h.mt != 5) || h.arg > 0x7FFFFFFF) return -1;
    return (int)h.arg;
}

/* Walk the children of a validated container. idx counts raw child items (keys and values for maps). */
static bool child_at(m80_cbor_item_t c, size_t idx, m80_cbor_item_t *out)
{
    head_t h;
    if (!read_head(c.p, c.n, &h)) return false;
    size_t off = h.head_len;
    for (size_t i = 0;; i++) {
        if (off >= c.n) return false;
        long l = check_item(c.p + off, c.n - off, 1);
        if (l < 0) return false;
        if (i == idx) {
            out->p = c.p + off;
            out->n = (size_t)l;
            return true;
        }
        off += (size_t)l;
    }
}

bool m80_cbor_array_at(m80_cbor_item_t arr, size_t idx, m80_cbor_item_t *out)
{
    if (m80_cbor_type(arr) != M80_CBOR_ARRAY) return false;
    int cnt = m80_cbor_count(arr);
    if (cnt < 0 || idx >= (size_t)cnt) return false;
    return child_at(arr, idx, out);
}

bool m80_cbor_map_entry(m80_cbor_item_t map, size_t idx, m80_cbor_item_t *key, m80_cbor_item_t *val)
{
    if (m80_cbor_type(map) != M80_CBOR_MAP) return false;
    int cnt = m80_cbor_count(map);
    if (cnt < 0 || idx >= (size_t)cnt) return false;
    if (!child_at(map, idx * 2, key)) return false;
    /* the value follows the key directly */
    long l = check_item(key->p + key->n, (size_t)(map.p + map.n - (key->p + key->n)), 1);
    if (l < 0) return false;
    val->p = key->p + key->n;
    val->n = (size_t)l;
    return true;
}

bool m80_cbor_map_get(m80_cbor_item_t map, const char *key, m80_cbor_item_t *out)
{
    if (m80_cbor_type(map) != M80_CBOR_MAP) return false;
    int cnt = m80_cbor_count(map);
    head_t h;
    if (cnt < 0 || !read_head(map.p, map.n, &h)) return false;
    size_t klen = strlen(key);
    size_t off = h.head_len;
    for (int i = 0; i < cnt; i++) {
        long kl = check_item(map.p + off, map.n - off, 1);
        if (kl < 0) return false;
        long vl = check_item(map.p + off + kl, map.n - off - (size_t)kl, 1);
        if (vl < 0) return false;
        m80_cbor_item_t k = { map.p + off, (size_t)kl };
        const char *s;
        size_t sn;
        if (m80_cbor_get_text(k, &s, &sn) && sn == klen && memcmp(s, key, klen) == 0) {
            out->p = map.p + off + kl;
            out->n = (size_t)vl;
            return true;
        }
        off += (size_t)kl + (size_t)vl;
    }
    return false;
}
