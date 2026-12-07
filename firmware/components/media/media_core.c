/*
 * media on the device, the portable part (media_core.h; docs/contracts/media/README.md "On the device: the media
 * widget", channel.md "STATE", "COMMAND"). No ESP-IDF, no LVGL: host-tested (test_host/test_media_*.c).
 */
#include "media_core.h"
#include <stdio.h>
#include <string.h>
#include "m80_frame.h"
#include "media_icons.h"

/* ------------------------------------------------------------------------------------------------ names */

static const char *const FORMS[] = {"absent", "full", "no_artwork", "transport"};
static const char *const CMDS[] = {"previous", "play_pause", "next"};

const char *media_form_name(int form) { return form >= 0 && form < 4 ? FORMS[form] : FORMS[0]; }
const char *media_cmd_name(int cmd) { return cmd >= 0 && cmd < MEDIA_CMD_COUNT ? CMDS[cmd] : CMDS[0]; }

const char *media_cmd_label(int cmd, bool pause_glyph)
{
    if (cmd == MEDIA_CMD_PREVIOUS) return "Previous";
    if (cmd == MEDIA_CMD_NEXT) return "Next";
    return pause_glyph ? "Pause" : "Play";
}

/* ------------------------------------------------------------------------------------------------ text rules */

bool media_utf8_valid(const char *s, size_t n)
{
    const uint8_t *p = (const uint8_t *)s;
    size_t i = 0;
    while (i < n) {
        const uint8_t c = p[i];
        if (c < 0x80) {
            i++;
            continue;
        }
        size_t len;
        uint32_t cp, min;
        if ((c & 0xE0) == 0xC0) {
            len = 2, cp = c & 0x1Fu, min = 0x80;
        } else if ((c & 0xF0) == 0xE0) {
            len = 3, cp = c & 0x0Fu, min = 0x800;
        } else if ((c & 0xF8) == 0xF0) {
            len = 4, cp = c & 0x07u, min = 0x10000;
        } else {
            return false;
        }
        if (len > n - i) return false;
        for (size_t k = 1; k < len; k++) {
            if ((p[i + k] & 0xC0) != 0x80) return false;
            cp = cp << 6 | (p[i + k] & 0x3Fu);
        }
        if (cp < min || cp > 0x10FFFF || (cp >= 0xD800 && cp <= 0xDFFF)) return false;
        i += len;
    }
    return true;
}

size_t media_utf8_cut(const char *s, size_t n, size_t max)
{
    if (n <= max) return n;
    size_t k = max; /* s[k] is the first byte left out: back to the lead byte of the character it belongs to */
    while (k > 0 && ((uint8_t)s[k] & 0xC0) == 0x80) k--;
    return k;
}

/* A text key: absent (0, *has unchanged), or valid UTF-8 cut to max bytes at a character boundary (an embedded NUL
 * ends it), or ERR 2 naming the key. With source, characters outside A-Z, 0-9 and space are dropped first. */
static int get_text(m80_cbor_item_t map, const char *key, char *dst, size_t max, bool source, bool *has,
                    const char **bad)
{
    m80_cbor_item_t v;
    if (!m80_cbor_map_get(map, key, &v)) return 0;
    const char *s;
    size_t n;
    if (!m80_cbor_get_text(v, &s, &n) || !media_utf8_valid(s, n)) {
        *bad = key;
        return M80_ERR_BAD_PAYLOAD;
    }
    const char *z = memchr(s, 0, n);
    if (z) n = (size_t)(z - s);
    size_t len = 0;
    if (source) {
        for (size_t i = 0; i < n && len < max; i++) {
            const char c = s[i];
            if ((c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9') || c == ' ') dst[len++] = c;
        }
    } else {
        len = media_utf8_cut(s, n, max);
        memcpy(dst, s, len);
    }
    dst[len] = '\0';
    *has = true;
    return 0;
}

static int get_uint(m80_cbor_item_t map, const char *key, uint64_t *out, bool *has, const char **bad)
{
    m80_cbor_item_t v;
    if (!m80_cbor_map_get(map, key, &v)) return 0;
    if (!m80_cbor_get_uint(v, out)) {
        *bad = key;
        return M80_ERR_BAD_PAYLOAD;
    }
    if (has) *has = true;
    return 0;
}

static int get_hash(m80_cbor_item_t map, const char *key, uint8_t out[MEDIA_HASH], bool *has, const char **bad)
{
    m80_cbor_item_t v;
    if (!m80_cbor_map_get(map, key, &v)) return 0;
    const uint8_t *b;
    size_t n;
    if (!m80_cbor_get_bytes(v, &b, &n) || n != MEDIA_HASH) {
        *bad = key;
        return M80_ERR_BAD_PAYLOAD;
    }
    memcpy(out, b, MEDIA_HASH);
    *has = true;
    return 0;
}

/* ------------------------------------------------------------------------------------------------ STATE */

void media_state_absent(media_state_t *s)
{
    memset(s, 0, sizeof *s);
    s->playing = -1;
    s->can = MEDIA_CAN_ALL;
    s->cover_buf = -1;
}

#define TRY(x)                                                                                                     \
    do {                                                                                                           \
        int e_ = (x);                                                                                              \
        if (e_) return e_;                                                                                         \
    } while (0)

int media_state_parse(m80_cbor_item_t body, media_state_t *out, const char **bad)
{
    *bad = NULL;
    media_state_t s;
    media_state_absent(&s);
    m80_cbor_item_t v;
    const char *f;
    size_t fn;
    if (!body.p || m80_cbor_type(body) != M80_CBOR_MAP || !m80_cbor_map_get(body, "form", &v) ||
        !m80_cbor_get_text(v, &f, &fn)) {
        *bad = "form";
        return M80_ERR_BAD_PAYLOAD;
    }
    for (int k = 1; k < 4; k++) /* an unknown form text (a newer service) is absent */
        if (fn == strlen(FORMS[k]) && memcmp(f, FORMS[k], fn) == 0) s.form = (uint8_t)k;

    /* every key known to this version is checked for its type, in the table's order, whatever the form */
    uint64_t track = 0;
    bool has_track = false;
    TRY(get_uint(body, "track", &track, &has_track, bad));
    if ((s.form != MEDIA_FORM_ABSENT && !has_track) || track > UINT32_MAX) {
        *bad = "track";
        return M80_ERR_BAD_PAYLOAD;
    }
    bool playing = false;
    if (m80_cbor_map_get(body, "playing", &v)) {
        if (!m80_cbor_get_bool(v, &playing)) {
            *bad = "playing";
            return M80_ERR_BAD_PAYLOAD;
        }
        s.playing = playing ? 1 : 0;
    }
    uint8_t can = 0;
    bool has_can = false;
    if (m80_cbor_map_get(body, "can", &v)) {
        const int n = m80_cbor_type(v) == M80_CBOR_ARRAY ? m80_cbor_count(v) : -1;
        if (n < 0) {
            *bad = "can";
            return M80_ERR_BAD_PAYLOAD;
        }
        for (int i = 0; i < n; i++) {
            m80_cbor_item_t e;
            const char *t;
            size_t tn;
            if (!m80_cbor_array_at(v, (size_t)i, &e) || !m80_cbor_get_text(e, &t, &tn)) {
                *bad = "can";
                return M80_ERR_BAD_PAYLOAD;
            }
            for (int c = 0; c < MEDIA_CMD_COUNT; c++) /* other names: a newer service's commands, ignored */
                if (tn == strlen(CMDS[c]) && memcmp(t, CMDS[c], tn) == 0) can |= (uint8_t)(1u << c);
        }
        has_can = true;
    }
    TRY(get_text(body, "title", s.title, MEDIA_TITLE_MAX, false, &s.has_title, bad));
    TRY(get_text(body, "artist", s.artist, MEDIA_ARTIST_MAX, false, &s.has_artist, bad));
    TRY(get_text(body, "source", s.source, MEDIA_SOURCE_MAX, true, &s.has_source, bad));
    TRY(get_text(body, "app", s.app, MEDIA_APP_MAX, false, &s.has_app, bad));
    uint64_t dur = 0, pos = 0, ts = 0, rate = 0;
    bool has_dur = false, has_ts = false, has_rate = false;
    TRY(get_uint(body, "dur_ms", &dur, &has_dur, bad));
    TRY(get_uint(body, "pos_ms", &pos, NULL, bad));
    TRY(get_uint(body, "ts_ms", &ts, &has_ts, bad));
    TRY(get_uint(body, "rate", &rate, &has_rate, bad));
    TRY(get_hash(body, "cover", s.cover, &s.has_cover, bad));
    TRY(get_hash(body, "bg", s.bg, &s.has_bg, bad));

    /* keep only what the form uses (channel.md "STATE": the "in forms" column) */
    const bool head = s.form == MEDIA_FORM_FULL || s.form == MEDIA_FORM_NO_ARTWORK;
    if (s.form != MEDIA_FORM_ABSENT) {
        s.track = (uint32_t)track;
        s.has_can = has_can;
        s.can = has_can ? can : MEDIA_CAN_ALL;
    } else {
        s.playing = -1;
    }
    if (!head) s.has_title = s.has_artist = s.has_source = false, s.title[0] = s.artist[0] = s.source[0] = '\0';
    if (s.form != MEDIA_FORM_TRANSPORT) s.has_app = false, s.app[0] = '\0';
    if (head) {
        s.has_dur = has_dur;
        s.dur_ms = dur;
        s.pos_ms = pos;
        s.has_ts = has_ts;
        s.ts_ms = ts;
        s.rate = has_rate ? (uint32_t)(rate > MEDIA_RATE_MAX ? MEDIA_RATE_MAX : rate) : (s.playing == 1 ? 1000u : 0u);
    }
    if (s.form != MEDIA_FORM_FULL) s.has_cover = s.has_bg = false;
    s.shown = s.form;
    *out = s;
    return 0;
}

/* ------------------------------------------------------------------------------------------------ elapsed */

bool media_has_position(const media_state_t *s)
{
    return (s->form == MEDIA_FORM_FULL || s->form == MEDIA_FORM_NO_ARTWORK) && s->dur_ms > 0;
}

uint64_t media_elapsed_ms(const media_state_t *s, const media_clock_t *now)
{
    if (!media_has_position(s)) return 0;
    if (s->pos_ms >= s->dur_ms) return s->dur_ms;
    const uint64_t since_rx = now->mono_ms > s->rx_ms ? now->mono_ms - s->rx_ms : 0;
    uint64_t delta = since_rx;
    if (s->has_ts && now->wall_valid) {
        if (now->wall_ms < s->ts_ms) delta = 0;                                   /* ts_ms in the future */
        else if (now->wall_ms - s->ts_ms <= MEDIA_TS_WINDOW_MS) delta = now->wall_ms - s->ts_ms;
    }
    if (delta > UINT64_MAX / MEDIA_RATE_MAX) return s->dur_ms;
    const uint64_t add = delta * s->rate / 1000;
    return add >= s->dur_ms - s->pos_ms ? s->dur_ms : s->pos_ms + add;
}

bool media_ticker_step(media_ticker_t *t, const media_state_t *s, const media_clock_t *now, bool force)
{
    const uint64_t e = media_elapsed_ms(s, now);
    const uint64_t sec = e / 1000;
    if (!force && t->valid) {
        if (sec == t->shown_s) return false;
        if (s->rate > 1000 && now->mono_ms - t->at_ms < 1000) return false;   /* faster than 1x: once a second */
    }
    t->valid = true;
    t->shown_s = sec;
    t->shown_ms = e;
    t->at_ms = now->mono_ms;
    return true;
}

/* ------------------------------------------------------------------------------------------------ times, bar */

media_time_pattern_t media_time_pattern(uint64_t dur_ms)
{
    return dur_ms < 600000u ? MEDIA_TIME_M_SS : dur_ms < 3600000u ? MEDIA_TIME_MM_SS : MEDIA_TIME_H_MM_SS;
}

void media_time_format(uint64_t ms, media_time_pattern_t p, char *out, size_t n)
{
    const uint64_t s = ms / 1000;
    const unsigned ss = (unsigned)(s % 60);
    switch (p) {
    case MEDIA_TIME_M_SS: snprintf(out, n, "%llu:%02u", (unsigned long long)(s / 60), ss); break;
    case MEDIA_TIME_MM_SS: snprintf(out, n, "%02llu:%02u", (unsigned long long)(s / 60), ss); break;
    default: snprintf(out, n, "%llu:%02u:%02u", (unsigned long long)(s / 3600), (unsigned)(s / 60 % 60), ss); break;
    }
}

int media_bar_width(int tw)
{
    const int w = 416 - 2 * tw - 24;
    return w > 0 ? w : 0;
}

int media_bar_lit(uint64_t num, uint64_t den, int n)
{
    if (den == 0 || num == 0 || n <= 0) return 0;
    if (num >= den) return n;
    while (den > (1ull << 52)) num >>= 1, den >>= 1; /* (no overflow below; any real duration is far smaller) */
    uint64_t lit = (2 * num * (uint64_t)n + den) / (2 * den);           /* round(f x n), halves up */
    if (lit < 1) lit = 1;
    if (lit > (uint64_t)(n - 1)) lit = (uint64_t)(n - 1);
    return (int)lit;
}

void media_bar_segment(int k, int n, int w, int *x0, int *x1)
{
    *x0 = k * (w + 4) / n;
    *x1 = (k + 1) * (w + 4) / n - 4;
}

int media_bar_fill(uint64_t num, uint64_t den, int w, int h)
{
    if (den == 0 || num == 0 || w <= 0) return 0;
    if (num >= den) return w;
    while (den > (1ull << 52)) num >>= 1, den >>= 1;
    const int f = (int)((2 * num * (uint64_t)w + den) / (2 * den));
    return f < h ? h : f;
}

/* ------------------------------------------------------------------------------------------------ COMMAND */

const char *media_answer_toast(const char *label, int kind, const uint8_t *payload, size_t plen, char *out, size_t n)
{
    const char *why = "not accepted"; /* an ERR answer, or an answer that is not {"ok": bool, "reason"?} */
    char reason[MEDIA_REASON_MAX + 1];
    if (kind < 0) {
        why = "no reply";
    } else if (kind == M80_KIND_RSP) {
        m80_cbor_item_t map, v;
        bool ok;
        if (plen && m80_cbor_parse(payload, plen, &map) && m80_cbor_type(map) == M80_CBOR_MAP &&
            m80_cbor_map_get(map, "ok", &v) && m80_cbor_get_bool(v, &ok)) {
            if (ok) return NULL;
            const char *s;
            size_t len;
            if (m80_cbor_map_get(map, "reason", &v) && m80_cbor_get_text(v, &s, &len) && media_utf8_valid(s, len)) {
                const char *z = memchr(s, 0, len);
                if (z) len = (size_t)(z - s);
                len = media_utf8_cut(s, len, MEDIA_REASON_MAX);
                if (len == 13 && memcmp(s, "not supported", 13) == 0) return NULL; /* crossed a STATE: no toast */
                if (len) {
                    memcpy(reason, s, len);
                    reason[len] = '\0';
                    why = reason;
                }
            }
        }
    }
    snprintf(out, n, "%s failed: %s", label, why);
    return out;
}

/* ------------------------------------------------------------------------------------------------ the device */

static void nop(void) {}
static void no_clock(media_clock_t *c) { memset(c, 0, sizeof *c); }
static bool no_link(void) { return false; }
static bool no_cover(const uint8_t sha[MEDIA_HASH], int buf) { (void)sha, (void)buf; return false; }
static bool no_bg(const uint8_t sha[MEDIA_HASH]) { (void)sha; return false; }
static int no_request(const uint8_t *p, size_t n, uint32_t t, int slot) { (void)p, (void)n, (void)t, (void)slot; return -1; }
static void no_toast(const char *t) { (void)t; }
static int no_scan(bool (*fn)(void *ctx, const char *name), void *ctx) { (void)fn, (void)ctx; return -1; }
static bool no_remove(const char *name) { (void)name; return false; }
static const media_ops_t NULL_OPS = {nop, nop, no_clock, no_link, no_cover, no_bg, no_request, no_toast, no_scan,
                                     no_remove};

typedef struct {
    bool used, queued;      /* a slot: in flight (queued: not sent yet) */
    uint8_t cmd;
    uint32_t order;
    char label[12];
} cmd_slot_t;

typedef struct {
    uint8_t n;              /* hashes the state referred to (0 to 2) */
    uint8_t sha[2][MEDIA_HASH];
} keep_t;

static struct {
    const media_ops_t *o;
    /* link task */
    media_state_t cur;
    bool buf_valid[2];
    uint8_t buf_sha[2][MEDIA_HASH];
    uint32_t states, commands;
    keep_t keep[MEDIA_KEEP_STATES];
    uint8_t keep_next;
    bool trim_due;
    /* ops->lock */
    media_state_t pub;
    uint32_t pub_gen;
    bool busy;
    int8_t pinned;
    cmd_slot_t cmd[MEDIA_CMD_INFLIGHT];
    uint32_t cmd_order;
    media_ui_diag_t ui;
} D = {.o = &NULL_OPS, .pinned = -1};

#define O (D.o)

void media_core_init(const media_ops_t *ops)
{
    memset(&D, 0, sizeof D);
    D.o = ops ? ops : &NULL_OPS;
    media_state_absent(&D.cur);
    media_state_absent(&D.pub);
    D.pub_gen = 1;
    D.pinned = -1;
}

const media_state_t *media_core_current(void) { return &D.cur; }

static void publish(const media_state_t *s)
{
    O->lock();
    D.pub = *s;
    D.pub_gen++;
    D.busy = false;
    O->unlock();
}

static void discard(void)
{
    media_state_absent(&D.cur);
    publish(&D.cur);
}

static void keep_note(const media_state_t *s)
{
    keep_t *k = &D.keep[D.keep_next];
    D.keep_next = (uint8_t)((D.keep_next + 1) % MEDIA_KEEP_STATES);
    k->n = 0;
    if (s->has_cover) memcpy(k->sha[k->n++], s->cover, MEDIA_HASH);
    if (s->has_bg) memcpy(k->sha[k->n++], s->bg, MEDIA_HASH);
}

int media_core_state(m80_cbor_item_t body, const char **bad)
{
    static media_state_t st; /* link task only */
    const int e = media_state_parse(body, &st, bad);
    if (e) return e;
    media_clock_t c;
    O->now(&c);
    st.rx_ms = c.mono_ms;
    const bool new_track = st.form != MEDIA_FORM_ABSENT && st.track != D.cur.track;
    O->lock();
    D.busy = true; /* the LVGL task takes nothing until this state is published */
    const int pinned = D.pinned;
    O->unlock();
    if (st.form == MEDIA_FORM_FULL) {
        st.bg_ok = st.has_bg && O->bg_check(st.bg);
        int b = -1;
        for (int k = 0; st.has_cover && k < 2; k++)
            if (D.buf_valid[k] && memcmp(D.buf_sha[k], st.cover, MEDIA_HASH) == 0) b = k;
        if (b < 0 && st.has_cover) {
            const int t = pinned == 0 ? 1 : 0; /* never the buffer the widget may draw from */
            D.buf_valid[t] = false;
            if (O->cover_load(st.cover, t)) {
                D.buf_valid[t] = true;
                memcpy(D.buf_sha[t], st.cover, MEDIA_HASH);
                b = t;
            }
        }
        st.cover_ok = b >= 0;
        st.shown = st.cover_ok && st.bg_ok ? MEDIA_FORM_FULL : MEDIA_FORM_NO_ARTWORK;
        st.cover_buf = (int8_t)(st.shown == MEDIA_FORM_FULL ? b : -1);
    }
    D.cur = st;
    D.states++;
    keep_note(&st);
    if (new_track) D.trim_due = true; /* on the next tick, after the answer */
    publish(&st);
    return 0;
}

void media_core_hello(void) { discard(); }

/* The queued COMMAND sent first (arrival order), or -1. */
static int next_queued(void)
{
    int best = -1;
    for (int i = 0; i < MEDIA_CMD_INFLIGHT; i++)
        if (D.cmd[i].used && D.cmd[i].queued && (best < 0 || (int32_t)(D.cmd[i].order - D.cmd[best].order) < 0))
            best = i;
    return best;
}

void media_core_tick(void)
{
    if (D.cur.form != MEDIA_FORM_ABSENT && !O->linked()) discard(); /* 15 s without a frame */
    if (D.trim_due) {
        D.trim_due = false;
        (void)media_core_cache_trim();
    }
    for (;;) {
        O->lock();
        const int i = next_queued();
        uint8_t cmd = 0;
        char label[12] = "";
        if (i >= 0) {
            D.cmd[i].queued = false;
            cmd = D.cmd[i].cmd;
            memcpy(label, D.cmd[i].label, sizeof label);
        }
        O->unlock();
        if (i < 0) break;
        uint8_t buf[32];
        m80_cbor_writer_t w;
        m80_cbor_writer_init(&w, buf, sizeof buf);
        m80_cbor_map_begin(&w);
        m80_cbor_kv_text(&w, "cmd", media_cmd_name(cmd));
        m80_cbor_map_end(&w);
        const int n = m80_cbor_writer_finish(&w);
        if (n > 0 && O->request(buf, (size_t)n, MEDIA_CMD_TIMEOUT_MS, i) >= 0) {
            D.commands++;
        } else { /* not sent (no link, no free request slot): nothing will answer */
            O->lock();
            D.cmd[i].used = false;
            O->unlock();
            char t[96];
            O->toast(media_answer_toast(label, -1, NULL, 0, t, sizeof t));
        }
    }
}

void media_core_answer(int slot, int kind, const uint8_t *payload, size_t plen)
{
    if (slot < 0 || slot >= MEDIA_CMD_INFLIGHT) return;
    char label[12];
    O->lock();
    const bool used = D.cmd[slot].used && !D.cmd[slot].queued;
    if (used) {
        memcpy(label, D.cmd[slot].label, sizeof label);
        D.cmd[slot].used = false;
    }
    O->unlock();
    if (!used) return;
    char t[96];
    const char *text = media_answer_toast(label, kind, payload, plen, t, sizeof t);
    if (text) O->toast(text);
}

bool media_core_take(media_state_t *dst, uint32_t *gen)
{
    O->lock();
    const bool take = !D.busy && D.pub_gen != *gen;
    if (take) {
        *dst = D.pub;
        *gen = D.pub_gen;
        if (dst->cover_buf >= 0) D.pinned = dst->cover_buf;
    }
    O->unlock();
    return take;
}

int media_core_pinned(void)
{
    O->lock();
    const int p = D.pinned;
    O->unlock();
    return p;
}

bool media_core_press(media_cmd_t cmd, bool pause_glyph)
{
    if ((unsigned)cmd >= MEDIA_CMD_COUNT) return false;
    O->lock();
    int free_slot = -1;
    for (int i = 0; i < MEDIA_CMD_INFLIGHT && free_slot < 0; i++)
        if (!D.cmd[i].used) free_slot = i;
    if (free_slot >= 0) {
        cmd_slot_t *c = &D.cmd[free_slot];
        c->used = c->queued = true;
        c->cmd = (uint8_t)cmd;
        c->order = ++D.cmd_order;
        snprintf(c->label, sizeof c->label, "%s", media_cmd_label(cmd, pause_glyph));
    }
    O->unlock();
    return free_slot >= 0;
}

/* ------------------------------------------------------------------------------------------------ the cache */

static int hexval(char c)
{
    if (c >= '0' && c <= '9') return c - '0';
    if (c >= 'a' && c <= 'f') return c - 'a' + 10;
    if (c >= 'A' && c <= 'F') return c - 'A' + 10;
    return -1;
}

/* A file the clean-up keeps: named by a hash one of the last 16 states (the current one among them) refers to. */
static bool kept(const char *name)
{
    if (strlen(name) != 2 * MEDIA_HASH) return false;
    uint8_t sha[MEDIA_HASH];
    for (int i = 0; i < MEDIA_HASH; i++) {
        const int hi = hexval(name[2 * i]), lo = hexval(name[2 * i + 1]);
        if (hi < 0 || lo < 0) return false;
        sha[i] = (uint8_t)(hi << 4 | lo);
    }
    for (int k = 0; k < MEDIA_KEEP_STATES; k++)
        for (int j = 0; j < D.keep[k].n; j++)
            if (memcmp(D.keep[k].sha[j], sha, MEDIA_HASH) == 0) return true;
    return false;
}

#define BATCH 8
#define NAME_MAX_LEN 255
static struct {
    char name[BATCH][NAME_MAX_LEN + 1];
    int n;
    bool all; /* collect every name (the boot clean-up), else only those not kept */
} B;

static bool count_fn(void *ctx, const char *name)
{
    (void)ctx, (void)name;
    return true;
}

static bool collect_fn(void *ctx, const char *name)
{
    (void)ctx;
    if (strlen(name) > NAME_MAX_LEN || (!B.all && kept(name))) return true;
    snprintf(B.name[B.n++], sizeof B.name[0], "%s", name);
    return B.n < BATCH;
}

/* Delete collected files in batches (directory order: each batch scans from the start again) while `more` says so;
 * stops when a batch finds nothing or deletes nothing. */
static int sweep(bool all, int *count, int floor)
{
    int deleted = 0;
    for (;;) {
        B.n = 0;
        B.all = all;
        if (O->cache_scan(collect_fn, NULL) < 0 || B.n == 0) break;
        const int before = deleted;
        for (int i = 0; i < B.n && (!count || *count > floor); i++) {
            if (O->cache_remove(B.name[i])) {
                deleted++;
                if (count) (*count)--;
            }
        }
        if (deleted == before || (count && *count <= floor)) break;
    }
    return deleted;
}

int media_core_cache_clear(void) { return sweep(true, NULL, 0); }

int media_core_cache_trim(void)
{
    int count = O->cache_scan(count_fn, NULL);
    if (count <= MEDIA_CACHE_HIGH) return 0;
    return sweep(false, &count, MEDIA_CACHE_LOW);
}

/* ------------------------------------------------------------------------------------------------ dbg */

static void put_hex(m80_cbor_writer_t *w, const uint8_t *b, size_t n)
{
    static const char HEX[] = "0123456789abcdef";
    char s[2 * MEDIA_HASH + 1];
    for (size_t i = 0; i < n; i++) s[2 * i] = HEX[b[i] >> 4], s[2 * i + 1] = HEX[b[i] & 15];
    s[2 * n] = '\0';
    m80_cbor_put_text(w, s);
}

static void put_text_or_null(m80_cbor_writer_t *w, const char *k, bool has, const char *v)
{
    m80_cbor_put_text(w, k);
    if (has) m80_cbor_put_text(w, v);
    else m80_cbor_put_null(w);
}

static void put_can(m80_cbor_writer_t *w, const char *key, bool has, uint8_t can)
{
    m80_cbor_put_text(w, key);
    if (!has) {
        m80_cbor_put_null(w);
        return;
    }
    m80_cbor_array_begin(w);
    for (int c = 0; c < MEDIA_CMD_COUNT; c++)
        if (can & (1u << c)) m80_cbor_put_text(w, CMDS[c]);
    m80_cbor_array_end(w);
}

void media_core_dbg(m80_cbor_writer_t *w)
{
    const media_state_t *s = &D.cur;
    media_clock_t c;
    O->now(&c);
    const int files = O->cache_scan(count_fn, NULL);
    m80_cbor_map_begin(w);
    m80_cbor_kv_text(w, "form", media_form_name(s->form));
    m80_cbor_kv_text(w, "shown", media_form_name(s->shown));
    m80_cbor_kv_uint(w, "track", s->track);
    m80_cbor_put_text(w, "playing");
    if (s->playing < 0) m80_cbor_put_null(w);
    else m80_cbor_put_bool(w, s->playing == 1);
    put_can(w, "can", s->has_can, s->can);
    put_text_or_null(w, "title", s->has_title, s->title);
    put_text_or_null(w, "artist", s->has_artist, s->artist);
    put_text_or_null(w, "source", s->has_source, s->source);
    put_text_or_null(w, "app", s->has_app, s->app);
    m80_cbor_put_text(w, "dur_ms");
    if (s->has_dur) m80_cbor_put_uint(w, s->dur_ms);
    else m80_cbor_put_null(w);
    m80_cbor_put_text(w, "elapsed_ms");
    if (media_has_position(s)) m80_cbor_put_uint(w, media_elapsed_ms(s, &c));
    else m80_cbor_put_null(w);
    m80_cbor_kv_uint(w, "rate", s->rate);
    m80_cbor_put_text(w, "cover");
    if (s->has_cover) put_hex(w, s->cover, MEDIA_HASH);
    else m80_cbor_put_null(w);
    m80_cbor_put_text(w, "bg");
    if (s->has_bg) put_hex(w, s->bg, MEDIA_HASH);
    else m80_cbor_put_null(w);
    m80_cbor_kv_bool(w, "cover_ok", s->cover_ok);
    m80_cbor_kv_bool(w, "bg_ok", s->bg_ok);
    m80_cbor_kv_uint(w, "states", D.states);
    m80_cbor_kv_uint(w, "commands", D.commands);
    m80_cbor_kv_uint(w, "cache_files", files > 0 ? (uint64_t)files : 0);
    m80_cbor_map_end(w);
}

void media_core_ui_diag_set(const media_ui_diag_t *d)
{
    O->lock();
    D.ui = *d;
    O->unlock();
}

void media_core_ui_dbg(m80_cbor_writer_t *w)
{
    static media_ui_diag_t u; /* link task */
    O->lock();
    u = D.ui;
    int inflight = 0;
    for (int i = 0; i < MEDIA_CMD_INFLIGHT; i++) inflight += D.cmd[i].used;
    const int pinned = D.pinned;
    O->unlock();
    m80_cbor_map_begin(w);
    m80_cbor_kv_bool(w, "built", u.built);
    m80_cbor_kv_text(w, "shown", media_form_name(u.shown));
    m80_cbor_kv_uint(w, "track", u.track);
    m80_cbor_kv_bool(w, "on_image", u.on_image);
    m80_cbor_kv_bool(w, "cover_image", u.cover_image);
    m80_cbor_put_text(w, "background");
    if (u.background) put_hex(w, u.bg, MEDIA_HASH);
    else m80_cbor_put_null(w);
    m80_cbor_kv_text(w, "title", u.title);
    m80_cbor_kv_text(w, "artist", u.artist);
    m80_cbor_kv_text(w, "source", u.source);
    m80_cbor_kv_text(w, "app", u.app);
    m80_cbor_kv_bool(w, "has_pos", u.has_pos);
    m80_cbor_kv_text(w, "elapsed", u.elapsed);
    m80_cbor_kv_text(w, "total", u.total);
    m80_cbor_kv_int(w, "tw", u.tw);
    m80_cbor_kv_int(w, "bar_w", u.bar_w);
    m80_cbor_kv_int(w, "lit", u.lit);
    m80_cbor_kv_int(w, "fill", u.fill);
    m80_cbor_kv_text(w, "pp", u.pause_glyph ? "pause" : "play");
    put_can(w, "enabled", true, u.enabled);
    m80_cbor_kv_int(w, "pressed", u.pressed);
    m80_cbor_kv_int(w, "inflight", inflight);
    m80_cbor_kv_int(w, "pinned", pinned);
    m80_cbor_kv_uint(w, "builds", u.builds);
    m80_cbor_kv_uint(w, "releases", u.releases);
    m80_cbor_kv_uint(w, "refreshes", u.refreshes);
    m80_cbor_kv_uint(w, "gen", u.gen);
    m80_cbor_map_end(w);
}

/* ------------------------------------------------------------------------------------------------ glyphs */

const media_icon_t *media_icon_find(const char *name, int size)
{
    for (size_t i = 0; i < MEDIA_ICON_COUNT; i++)
        if (MEDIA_ICONS[i].size == size && strcmp(MEDIA_ICONS[i].name, name) == 0) return &MEDIA_ICONS[i];
    return NULL;
}
