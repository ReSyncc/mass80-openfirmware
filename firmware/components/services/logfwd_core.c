/* Device log over the M80 Link: parsing, the ring, payloads and the forwarder (logfwd_core.h). Portable C99. */
#include "logfwd_core.h"
#include <stdio.h>
#include <string.h>
#include "m80_cbor.h"
#include "m80_frame.h"

_Static_assert(LOGFWD_SEND_RETRY == M80_E_IO, "LOGFWD_SEND_RETRY must be what m80_link_send_evt() returns on IO");
_Static_assert(LOGFWD_SCRATCH_SLOTS <= 32, "scratch_busy is a 32-bit mask");
/* the largest LINE payload: map(1) "lvl"(4)+1 "tag"(4)+2+TAG "msg"(4)+2+MSG "ms"(3)+5 "trunc"(6)+1 */
_Static_assert(1 + 5 + 6 + LOGFWD_TAG_MAX + 6 + LOGFWD_MSG_MAX + 8 + 7 <= LOGFWD_PAYLOAD_MAX,
               "a LINE payload must fit a frame at the smallest negotiable max_frame");

static inline void inc(uint32_t *c) { __atomic_fetch_add(c, 1, __ATOMIC_RELAXED); }
static inline uint32_t ld(const uint32_t *c) { return __atomic_load_n(c, __ATOMIC_RELAXED); }
static void lock(logfwd_t *f) { if (f->lock) f->lock(f->lock_ctx); }
static void unlock(logfwd_t *f) { if (f->unlock) f->unlock(f->lock_ctx); }

/* ------------------------------------------------------------------------------------------------- parsing */

static int level_of_letter(char c)
{
    switch (c) {
    case 'E': return 1;
    case 'W': return 2;
    case 'I': return 3;
    case 'D': return 4;
    case 'V': return 5;
    default: return 0;
    }
}

/* Length of an ANSI colour sequence ("\033[0;32m", "\033[0m") at s, 0 if there is none. */
static size_t ansi_len(const char *s, size_t n)
{
    if (n < 3 || s[0] != '\033' || s[1] != '[') return 0;
    for (size_t i = 2; i < n && i < 16; i++) {
        if (s[i] == 'm') return i + 1;
        if (!((s[i] >= '0' && s[i] <= '9') || s[i] == ';')) return 0;
    }
    return 0;
}

int logfwd_format_level(const char *fmt)
{
    if (!fmt) return 0;
    size_t n = 0;
    while (n < 20 && fmt[n]) n++;
    size_t i = ansi_len(fmt, n);
    if (i + 2 > n || fmt[i + 1] != ' ' || fmt[i + 2] != '(') return 0;
    return level_of_letter(fmt[i]);
}

/* Length of the valid UTF-8 sequence at s (1..4), 0 if the bytes there are not one. */
static size_t utf8_seq(const unsigned char *s, size_t n)
{
    const unsigned char c = s[0];
    if (c < 0x80) return 1;
    size_t len;
    unsigned char lo = 0x80, hi = 0xBF;
    if (c >= 0xC2 && c <= 0xDF) len = 2;
    else if (c == 0xE0) { len = 3; lo = 0xA0; }
    else if (c >= 0xE1 && c <= 0xEC) len = 3;
    else if (c == 0xED) { len = 3; hi = 0x9F; }                  /* no UTF-16 surrogates */
    else if (c >= 0xEE && c <= 0xEF) len = 3;
    else if (c == 0xF0) { len = 4; lo = 0x90; }
    else if (c >= 0xF1 && c <= 0xF3) len = 4;
    else if (c == 0xF4) { len = 4; hi = 0x8F; }                  /* nothing above U+10FFFF */
    else return 0;
    if (n < len || s[1] < lo || s[1] > hi) return 0;
    for (size_t i = 2; i < len; i++)
        if (s[i] < 0x80 || s[i] > 0xBF) return 0;
    return len;
}

/* In place: valid UTF-8, no control characters (line breaks become spaces, the rest '?'). Length unchanged. */
static void sanitize(char *s, size_t n)
{
    unsigned char *p = (unsigned char *)s;
    for (size_t i = 0; i < n;) {
        size_t k = utf8_seq(p + i, n - i);
        if (k == 0) {
            p[i++] = '?';
            continue;
        }
        if (k == 1) {
            if (p[i] == '\n' || p[i] == '\r') p[i] = ' ';
            else if ((p[i] < 0x20 && p[i] != '\t') || p[i] == 0x7F) p[i] = '?';
        }
        i += k;
    }
}

/* The largest length <= want that does not split a UTF-8 sequence (the text is valid UTF-8 already). */
static size_t utf8_cut(const char *s, size_t len, size_t want)
{
    if (want >= len) return len;
    while (want > 0 && ((unsigned char)s[want] & 0xC0) == 0x80) want--;
    return want;
}

bool logfwd_parse(char *s, size_t n, bool cut, int fallback_lvl, logfwd_line_t *out)
{
    memset(out, 0, sizeof *out);
    /* strip the end: newline, carriage return, colour reset -- in any order */
    for (bool again = true; again && n;) {
        again = false;
        if (s[n - 1] == '\n' || s[n - 1] == '\r') {
            n--;
            again = true;
        } else if (n >= 4 && memcmp(s + n - 4, "\033[0m", 4) == 0) {
            n -= 4;
            again = true;
        }
    }
    size_t i = ansi_len(s, n);
    size_t tag_at = 0, tag_len = 0, msg_at = i;
    int lvl = 0;
    uint32_t ms = 0;
    bool has_ms = false;
    /* "L (digits) tag: " */
    if (i + 4 < n && level_of_letter(s[i]) && s[i + 1] == ' ' && s[i + 2] == '(') {
        size_t j = i + 3;
        uint64_t v = 0;
        size_t digits = 0;
        while (j < n && s[j] >= '0' && s[j] <= '9') {
            if (v <= UINT32_MAX) v = v * 10 + (uint64_t)(s[j] - '0');
            j++;
            digits++;
        }
        if (digits && j + 1 < n && s[j] == ')' && s[j + 1] == ' ') {
            size_t t = j + 2, k = t;
            while (k + 1 < n && !(s[k] == ':' && s[k + 1] == ' ')) k++;
            if (k + 1 < n) {
                lvl = level_of_letter(s[i]);
                ms = v > UINT32_MAX ? UINT32_MAX : (uint32_t)v;
                has_ms = true;
                tag_at = t;
                tag_len = k - t;
                msg_at = k + 2;
            }
        }
    }
    if (!lvl) {
        if (msg_at >= n) return false;                /* nothing but colour / an empty line */
        lvl = fallback_lvl >= 1 && fallback_lvl <= 5 ? fallback_lvl : 3;
    }
    size_t msg_len = n - msg_at;
    char *tag = s + tag_at, *msg = s + msg_at;
    sanitize(tag, tag_len);
    sanitize(msg, msg_len);
    tag_len = utf8_cut(tag, tag_len, LOGFWD_TAG_MAX);
    bool trunc = cut;
    if (msg_len > LOGFWD_MSG_MAX) trunc = true;
    if (trunc) {
        size_t limit = msg_len < LOGFWD_MSG_MAX ? msg_len : LOGFWD_MSG_MAX;
        size_t keep = utf8_cut(msg, msg_len, limit >= 3 ? limit - 3 : 0);
        memcpy(msg + keep, "...", limit - keep >= 3 ? 3 : limit - keep);   /* limit - keep >= 3 unless limit < 3 */
        msg_len = keep + (limit - keep >= 3 ? 3 : limit - keep);
    }
    out->lvl = (uint8_t)lvl;
    out->has_ms = has_ms;
    out->ms = ms;
    out->trunc = trunc;
    out->tag = tag;
    out->tag_len = (uint8_t)tag_len;
    out->msg = msg;
    out->msg_len = (uint16_t)msg_len;
    return true;
}

/* ------------------------------------------------------------------------------------------------------- ring */

void logfwd_ring_init(logfwd_ring_t *r, uint8_t *buf, uint32_t cap)
{
    memset(r, 0, sizeof *r);
    r->buf = buf;
    r->cap = cap;
}

static void put(logfwd_ring_t *r, const void *src, uint32_t n)
{
    const uint32_t first = n < r->cap - r->head ? n : r->cap - r->head;
    memcpy(r->buf + r->head, src, first);
    memcpy(r->buf, (const uint8_t *)src + first, n - first);
    r->head = (r->head + n) % r->cap;
}

static void get(logfwd_ring_t *r, void *dst, uint32_t n)
{
    const uint32_t first = n < r->cap - r->tail ? n : r->cap - r->tail;
    memcpy(dst, r->buf + r->tail, first);
    memcpy((uint8_t *)dst + first, r->buf, n - first);
    r->tail = (r->tail + n) % r->cap;
}

static void wr16(uint8_t *p, uint32_t v) { p[0] = (uint8_t)v; p[1] = (uint8_t)(v >> 8); }
static void wr32(uint8_t *p, uint32_t v) { wr16(p, v); wr16(p + 2, v >> 16); }
static uint32_t rd16(const uint8_t *p) { return (uint32_t)p[0] | (uint32_t)p[1] << 8; }
static uint32_t rd32(const uint8_t *p) { return rd16(p) | rd16(p + 2) << 16; }

bool logfwd_ring_push(logfwd_ring_t *r, const logfwd_line_t *l)
{
    const uint32_t tl = l->tag_len < LOGFWD_TAG_MAX ? l->tag_len : LOGFWD_TAG_MAX;
    const uint32_t ml = l->msg_len < LOGFWD_MSG_MAX ? l->msg_len : LOGFWD_MSG_MAX;
    const uint32_t need = LOGFWD_ENTRY_HDR + tl + ml;
    if (need > r->cap - r->used) {
        r->pending_drop++;
        return false;
    }
    /* header: u16 total, lvl, flags (1 has_ms, 2 trunc), tag_len, 0, u16 msg_len, u32 ms, u32 dropped_before */
    uint8_t h[LOGFWD_ENTRY_HDR];
    wr16(h, need);
    h[2] = l->lvl;
    h[3] = (uint8_t)((l->has_ms ? 1 : 0) | (l->trunc ? 2 : 0));
    h[4] = (uint8_t)tl;
    h[5] = 0;
    wr16(h + 6, ml);
    wr32(h + 8, l->ms);
    wr32(h + 12, r->pending_drop);
    put(r, h, sizeof h);
    put(r, l->tag, tl);
    put(r, l->msg, ml);
    r->pending_drop = 0;
    r->used += need;
    r->lines++;
    if (r->used > r->high_water) r->high_water = r->used;
    return true;
}

void logfwd_ring_drop(logfwd_ring_t *r) { r->pending_drop++; }

bool logfwd_ring_pop(logfwd_ring_t *r, logfwd_entry_t *e)
{
    if (r->used < LOGFWD_ENTRY_HDR) return false;
    uint8_t h[LOGFWD_ENTRY_HDR];
    get(r, h, sizeof h);
    const uint32_t total = rd16(h), tl = h[4], ml = rd16(h + 6);
    if (total != LOGFWD_ENTRY_HDR + tl + ml || tl > LOGFWD_TAG_MAX || ml > LOGFWD_MSG_MAX || total > r->used) {
        /* cannot happen (only push writes, under the lock); if it ever did, start over rather than read garbage */
        r->pending_drop += r->lines;
        r->head = r->tail = r->used = r->lines = 0;
        return false;
    }
    get(r, e->text, tl + ml);
    r->used -= total;
    r->lines--;
    e->line.lvl = h[2];
    e->line.has_ms = (h[3] & 1) != 0;
    e->line.trunc = (h[3] & 2) != 0;
    e->line.ms = rd32(h + 8);
    e->dropped_before = rd32(h + 12);
    e->line.tag = e->text;
    e->line.tag_len = (uint8_t)tl;
    e->line.msg = e->text + tl;
    e->line.msg_len = (uint16_t)ml;
    return true;
}

uint32_t logfwd_ring_take_drops(logfwd_ring_t *r)
{
    if (r->used) return 0;                             /* the next stored line carries them */
    const uint32_t n = r->pending_drop;
    r->pending_drop = 0;
    return n;
}

/* ------------------------------------------------------------------------------------------------- payloads */

int logfwd_encode_line(const logfwd_line_t *l, uint8_t *buf, size_t cap)
{
    m80_cbor_writer_t w;
    m80_cbor_writer_init(&w, buf, cap);
    m80_cbor_map_begin(&w);
    m80_cbor_kv_uint(&w, "lvl", l->lvl);
    m80_cbor_put_text(&w, "tag");
    m80_cbor_put_textn(&w, l->tag, l->tag_len);
    m80_cbor_put_text(&w, "msg");
    m80_cbor_put_textn(&w, l->msg, l->msg_len);
    if (l->has_ms) m80_cbor_kv_uint(&w, "ms", l->ms);
    if (l->trunc) m80_cbor_kv_bool(&w, "trunc", true);
    m80_cbor_map_end(&w);
    return m80_cbor_writer_finish(&w);
}

int logfwd_encode_dropped(uint32_t n, uint8_t *buf, size_t cap)
{
    char msg[48];
    snprintf(msg, sizeof msg, "%lu log line%s dropped here", (unsigned long)n, n == 1 ? "" : "s");
    m80_cbor_writer_t w;
    m80_cbor_writer_init(&w, buf, cap);
    m80_cbor_map_begin(&w);
    m80_cbor_kv_uint(&w, "lvl", 2);
    m80_cbor_kv_text(&w, "tag", "logfwd");
    m80_cbor_kv_text(&w, "msg", msg);
    m80_cbor_kv_uint(&w, "dropped", n);
    m80_cbor_map_end(&w);
    return m80_cbor_writer_finish(&w);
}

/* ------------------------------------------------------------------------------------------------ forwarder */

void logfwd_init(logfwd_t *f, uint8_t *ring_buf, uint32_t ring_cap, logfwd_lock_t lock_fn, logfwd_lock_t unlock_fn,
                 void *lock_ctx)
{
    memset(f, 0, sizeof *f);
    logfwd_ring_init(&f->ring, ring_buf, ring_cap);
    f->lock = lock_fn;
    f->unlock = unlock_fn;
    f->lock_ctx = lock_ctx;
    f->level = LOGFWD_LEVEL_DEFAULT;
}

void logfwd_set_level(logfwd_t *f, unsigned level)
{
    __atomic_store_n(&f->level, (uint8_t)(level > 5 ? 5 : level), __ATOMIC_RELAXED);
}

unsigned logfwd_level(const logfwd_t *f) { return __atomic_load_n(&f->level, __ATOMIC_RELAXED); }

static int claim(logfwd_t *f)
{
    uint32_t cur = __atomic_load_n(&f->scratch_busy, __ATOMIC_RELAXED);
    for (;;) {
        int i = 0;
        while (i < LOGFWD_SCRATCH_SLOTS && (cur & (1u << i))) i++;
        if (i == LOGFWD_SCRATCH_SLOTS) return -1;
        if (__atomic_compare_exchange_n(&f->scratch_busy, &cur, cur | (1u << i), false, __ATOMIC_ACQUIRE,
                                        __ATOMIC_RELAXED))
            return i;
    }
}

static void release(logfwd_t *f, int i) { __atomic_fetch_and(&f->scratch_busy, ~(1u << i), __ATOMIC_RELEASE); }

static void lost(logfwd_t *f)
{
    lock(f);
    logfwd_ring_drop(&f->ring);
    unlock(f);
    inc(&f->c.dropped);
}

void logfwd_capture(logfwd_t *f, const char *fmt, va_list ap)
{
    const unsigned level = logfwd_level(f);
    if (!level || !fmt) return;
    const int fl = logfwd_format_level(fmt);
    if ((unsigned)(fl ? fl : 3) > level) {
        inc(&f->c.filtered);
        return;
    }
    const int slot = claim(f);
    if (slot < 0) {
        inc(&f->c.busy);
        lost(f);
        return;
    }
    char *s = f->scratch[slot];
    const int n = vsnprintf(s, LOGFWD_LINE_MAX, fmt, ap);
    logfwd_line_t l;
    if (n > 0 && logfwd_parse(s, n >= LOGFWD_LINE_MAX ? LOGFWD_LINE_MAX - 1 : (size_t)n, n >= LOGFWD_LINE_MAX, fl,
                              &l)) {
        if (l.lvl > level) {
            inc(&f->c.filtered);
        } else {
            lock(f);
            const bool ok = logfwd_ring_push(&f->ring, &l);
            unlock(f);
            inc(ok ? &f->c.captured : &f->c.dropped);
        }
    }
    release(f, slot);
}

void logfwd_note_isr(logfwd_t *f)
{
    inc(&f->c.isr);
    inc(&f->c.dropped);
    inc(&f->unplaced);
}

void logfwd_note_suppressed(logfwd_t *f) { inc(&f->c.suppressed); }

static void refill(logfwd_t *f, uint32_t now)
{
    const uint32_t full = LOGFWD_BURST_BYTES * 1000u;
    if (!f->budget_started) {
        f->budget_started = true;
        f->tokens = full;
    } else {
        uint32_t dt = now - f->last_ms;
        if (dt > full / LOGFWD_RATE_BPS) dt = full / LOGFWD_RATE_BPS;   /* enough to fill it; no overflow */
        f->tokens += dt * LOGFWD_RATE_BPS;
        if (f->tokens > full) f->tokens = full;
    }
    f->last_ms = now;
}

/* Send one payload within the budget: 1 sent (or rejected: lost), 0 no budget, -1 the transport did not take it. */
static int offer(logfwd_t *f, const uint8_t *p, int n, logfwd_send_t send, void *ctx, uint32_t *counter)
{
    if (n < 0) {                                       /* cannot happen: the limits are checked at compile time */
        inc(&f->c.dropped);
        return 1;
    }
    if (f->tokens < (uint32_t)n * 1000u) return 0;
    const int r = send(ctx, p, (size_t)n);
    if (r == LOGFWD_SEND_RETRY) {
        inc(&f->c.retries);
        return -1;
    }
    f->tokens -= (uint32_t)n * 1000u;
    inc(r == 0 ? counter : &f->c.dropped);
    return 1;
}

logfwd_pump_t logfwd_pump(logfwd_t *f, uint32_t now, logfwd_send_t send, void *ctx)
{
    const unsigned level = logfwd_level(f);
    if (!level) return LOGFWD_PUMP_IDLE;               /* off: whatever is stored waits */
    refill(f, now);
    uint8_t buf[LOGFWD_PAYLOAD_MAX];
    unsigned frames = 0, skipped = 0;
    for (;;) {
        if (!f->have_held && !f->marker)
            f->marker = __atomic_exchange_n(&f->unplaced, 0, __ATOMIC_RELAXED);   /* interrupt-context losses */
        if (!f->have_held && !f->marker) {
            lock(f);
            const bool got = logfwd_ring_pop(&f->ring, &f->held);
            const uint32_t drops = got ? f->held.dropped_before : logfwd_ring_take_drops(&f->ring);
            unlock(f);
            f->have_held = got;
            f->marker += drops;
            if (!got && !drops) return LOGFWD_PUMP_IDLE;
        }
        if (frames >= LOGFWD_LINES_PER_PUMP || skipped >= 4 * LOGFWD_LINES_PER_PUMP) return LOGFWD_PUMP_MORE;
        if (f->marker) {
            const int r = offer(f, buf, logfwd_encode_dropped(f->marker, buf, sizeof buf), send, ctx, &f->c.markers);
            if (r < 0) return LOGFWD_PUMP_BLOCKED;
            if (r == 0) return LOGFWD_PUMP_MORE;
            f->marker = 0;
            frames++;
            continue;
        }
        if (f->held.line.lvl > level) {                /* the filter was raised after the line was stored */
            inc(&f->c.filtered);
            f->have_held = false;
            skipped++;
            continue;
        }
        const int r = offer(f, buf, logfwd_encode_line(&f->held.line, buf, sizeof buf), send, ctx, &f->c.sent);
        if (r < 0) return LOGFWD_PUMP_BLOCKED;
        if (r == 0) return LOGFWD_PUMP_MORE;
        f->have_held = false;
        frames++;
    }
}

void logfwd_stats(logfwd_t *f, logfwd_stats_t *out)
{
    memset(out, 0, sizeof *out);
    out->c.captured = ld(&f->c.captured);
    out->c.sent = ld(&f->c.sent);
    out->c.markers = ld(&f->c.markers);
    out->c.dropped = ld(&f->c.dropped);
    out->c.filtered = ld(&f->c.filtered);
    out->c.suppressed = ld(&f->c.suppressed);
    out->c.isr = ld(&f->c.isr);
    out->c.busy = ld(&f->c.busy);
    out->c.retries = ld(&f->c.retries);
    out->level = logfwd_level(f);
    lock(f);
    out->pending = f->ring.lines;
    out->used = f->ring.used;
    out->size = f->ring.cap;
    out->high_water = f->ring.high_water;
    unlock(f);
    out->pending += f->have_held ? 1 : 0;              /* racy read of consumer state: diagnostics only */
}
