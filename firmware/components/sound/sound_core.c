/*
 * sound on the device, the portable part: see sound_core.h. The request logic follows the reference model `Keyboard`
 * of docs/contracts/sound/fixtures/gen_fixtures.py step by step (Ctl.known / shown / held / inflight / waiting), so
 * fixtures/reconcile.json runs against it unchanged (test_host/test_sound.c).
 */
#include "sound_core.h"
#include <stdio.h>
#include <string.h>
#include "m80_frame.h"
#include "sound_icons.h"

/* ------------------------------------------------------------------------------------------------ text */

bool sound_utf8_valid(const char *s, size_t n)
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

size_t sound_utf8_cut(const char *s, size_t n, size_t max)
{
    if (n <= max) return n;
    size_t k = max; /* s[k] is the first byte left out: back to the lead byte of the character it belongs to */
    while (k > 0 && ((uint8_t)s[k] & 0xC0) == 0x80) k--;
    return k;
}

/* ------------------------------------------------------------------------------------------------ STATE */

void sound_state_off(sound_state_t *s)
{
    memset(s, 0, sizeof *s);
    s->vol = -1;
    s->muted = s->mic_muted = s->mic_use = -1;
}

/* A bool key: absent -> -1 (true), a bool -> 0/1 (true), anything else -> false (ERR 2). */
static bool get_bool(m80_cbor_item_t map, const char *key, int8_t *out)
{
    m80_cbor_item_t v;
    *out = -1;
    if (!m80_cbor_map_get(map, key, &v)) return true;
    bool b;
    if (!m80_cbor_get_bool(v, &b)) return false;
    *out = b ? 1 : 0;
    return true;
}

int sound_state_parse(m80_cbor_item_t body, sound_state_t *out, const char **bad)
{
    sound_state_t s;
    sound_state_off(&s);
    *bad = "on";
    if (m80_cbor_type(body) != M80_CBOR_MAP) return M80_ERR_BAD_PAYLOAD;
    int8_t on;
    if (!get_bool(body, "on", &on) || on < 0) return M80_ERR_BAD_PAYLOAD;   /* required */
    if (!on) {                                       /* channel.md: false -> every other key is ignored */
        *out = s;
        *bad = NULL;
        return 0;
    }
    s.on = true;
    /* the other keys in the order of channel.md "Errors": the first ill-typed one is named */
    int8_t hud;
    *bad = "hud";
    if (!get_bool(body, "hud", &hud)) return M80_ERR_BAD_PAYLOAD;
    s.hud = hud == 1;
    m80_cbor_item_t v;
    *bad = "name";
    if (m80_cbor_map_get(body, "name", &v)) {
        const char *t;
        size_t n;
        if (!m80_cbor_get_text(v, &t, &n) || !sound_utf8_valid(t, n) || memchr(t, 0, n)) return M80_ERR_BAD_PAYLOAD;
        n = sound_utf8_cut(t, n, SOUND_NAME_MAX);   /* longer than 64 bytes: cut at a character boundary */
        memcpy(s.name, t, n);
        s.name[n] = '\0';
        s.has_name = true;
    }
    *bad = "vol";
    if (m80_cbor_map_get(body, "vol", &v)) {
        uint64_t u;
        if (!m80_cbor_get_uint(v, &u)) return M80_ERR_BAD_PAYLOAD;
        s.vol = (int16_t)(u > 100 ? 100 : u);         /* above 100 is 100 */
    }
    *bad = "muted";
    if (!get_bool(body, "muted", &s.muted)) return M80_ERR_BAD_PAYLOAD;
    int8_t mic;
    *bad = "mic";
    if (!get_bool(body, "mic", &mic)) return M80_ERR_BAD_PAYLOAD;
    s.mic = mic == 1;
    *bad = "mic_muted";
    if (!get_bool(body, "mic_muted", &s.mic_muted)) return M80_ERR_BAD_PAYLOAD;
    *bad = "mic_use";
    if (!get_bool(body, "mic_use", &s.mic_use)) return M80_ERR_BAD_PAYLOAD;
    if (!s.mic) s.mic_muted = s.mic_use = -1;        /* no microphone: both ignored */
    *bad = NULL;
    *out = s;
    return 0;
}

/* ------------------------------------------------------------------------------------------------ the look */

static void value_text(int vol, int muted, char *out, size_t n, bool *mono)
{
    *mono = false;
    if (vol < 0) {
        snprintf(out, n, "\xE2\x80\x94"); /* U+2014 */
    } else if (muted == 1) {
        snprintf(out, n, "MUTED");
        *mono = true;
    } else {
        snprintf(out, n, "%d%%", vol);
    }
}

void sound_look(bool on, const char *name, int vol, int muted, bool mic, int mic_muted, int mic_use, sound_look_t *o)
{
    memset(o, 0, sizeof *o);
    o->speaker = "volu";
    o->mute_glyph = "volu";
    o->mic_glyph = "micoff";
    o->mic_title = "No microphone";
    o->level = vol < 0 ? 0 : vol;
    if (!on) return;
    if (!mic) mic_muted = mic_use = -1;
    o->visible = true;
    /* the entry point: the speaker follows the output's mute; the microphone glyph only while it is in use */
    o->speaker = muted == 1 ? "volx" : "volu";
    o->speaker_ink = muted == 1 ? SOUND_INK_MUTED : SOUND_INK_TEXT_2;
    if (mic_use == 1) {
        o->mic = mic_muted == 1 ? "micoff" : "mic";
        o->mic_ink = mic_muted == 1 ? SOUND_INK_MUTED : SOUND_INK_WARN;
    }
    /* the output block */
    o->name = name;
    value_text(vol, muted, o->value, sizeof o->value, &o->value_mono);
    o->value_ink = vol < 0 || muted == 1 ? SOUND_INK_MUTED : SOUND_INK_TEXT;
    o->slider = vol >= 0;
    o->lit_off = muted == 1;
    o->mute_enabled = muted >= 0;
    o->mute_glyph = muted == 1 ? "volx" : "volu";
    /* the microphone row */
    o->mic_status_ink = SOUND_INK_MUTED;
    o->mic_glyph_ink = SOUND_INK_MUTED;
    if (!mic) {
        o->mic_status = "NOT FOUND";
        return;
    }
    o->mic_title = "Microphone";
    o->mic_in_use = mic_use == 1;
    o->mic_glyph = mic_muted == 1 ? "micoff" : "mic";
    if (mic_muted != 1) o->mic_glyph_ink = mic_use == 1 ? SOUND_INK_WARN : SOUND_INK_TEXT_2;
    if (mic_use == 1) {
        o->mic_status = mic_muted == 1 ? "IN USE, MUTED" : "IN USE";
        if (mic_muted != 1) o->mic_status_ink = SOUND_INK_WARN;
    } else if (mic_use == 0) {
        o->mic_status = mic_muted == 1 ? "MUTED" : "NOT IN USE";
    } else {
        o->mic_status = mic_muted == 1 ? "MUTED" : NULL;   /* cannot tell: no status line unless muted (D-S6) */
    }
    o->mic_button = mic_muted < 0 ? NULL : mic_muted ? "UNMUTE" : "MUTE";
}

/* ------------------------------------------------------------------------------------------------ the level bar */

bool sound_level_bar(const sound_state_t *prev, const sound_state_t *now, const sound_lb_ctx_t *ctx, sound_lb_t *out)
{
    if (!prev || !now->on || !prev->on || !now->hud) return false;
    if (ctx->panel_open || ctx->display == SOUND_DISPLAY_OFF || ctx->display == SOUND_DISPLAY_AMBIENT ||
        !ctx->pager_started)
        return false;
    /* a level or a mute the output had before and still has, changed (a control appearing or going is not) */
    const bool vol = prev->vol >= 0 && now->vol >= 0 && prev->vol != now->vol;
    const bool muted = prev->muted >= 0 && now->muted >= 0 && prev->muted != now->muted;
    if (!vol && !muted) return false;
    memset(out, 0, sizeof *out);
    out->glyph = now->muted == 1 ? "volx" : "volu";
    out->bar = now->vol >= 0;
    out->level = now->vol < 0 ? 0 : now->vol;
    out->lit_off = now->muted == 1;
    if (now->vol < 0) snprintf(out->value, sizeof out->value, "%s", now->muted == 1 ? "MUTED" : "\xE2\x80\x94");
    else {
        bool mono;
        value_text(now->vol, now->muted, out->value, sizeof out->value, &mono);
    }
    return true;
}

/* ------------------------------------------------------------------------------------------------ slider and bar */

int sound_slider_value(int x, int w)
{
    if (w <= 0 || x <= 0) return 0;
    if (x >= w) return 100;
    return (x * 200 + w) / (2 * w); /* round(x / w x 100), halves up */
}

int sound_bar_lit(int v, int n)
{
    if (v <= 0 || n <= 0) return 0;
    if (v >= 100) return n;
    int lit = (2 * v * n + 100) / 200; /* round(v / 100 x n), halves up */
    if (lit < 1) lit = 1;
    if (lit > n - 1) lit = n - 1;
    return lit;
}

void sound_bar_segment(int k, int n, int w, int *x0, int *x1)
{
    *x0 = k * (w + 4) / n;
    *x1 = (k + 1) * (w + 4) / n - 4;
}

int sound_bar_fill(int v, int w, int h)
{
    if (v <= 0) return 0;
    if (v >= 100) return w;
    int f = (2 * v * w + 100) / 200;
    return f < h ? h : f;
}

int sound_thumb_x(int v, int w, bool solid)
{
    int x;
    if (solid) {
        x = v <= 0 ? 0 : v >= 100 ? w : (2 * v * w + 100) / 200;
    } else {
        const int lit = sound_bar_lit(v, SOUND_SEGMENTS);
        int x0, x1;
        if (lit <= 0) {
            x = 0;
        } else {
            sound_bar_segment(lit - 1, SOUND_SEGMENTS, w, &x0, &x1);
            x = x1 + 2; /* the middle of the 4 px gap after the last lit segment */
        }
    }
    if (x < 6) x = 6;
    if (x > w - 6) x = w - 6;
    return x;
}

/* ------------------------------------------------------------------------------------------------ the device */

typedef struct {
    int16_t known;              /* the computer's last word: STATE, or an ok answer; -1 none */
    int16_t shown;              /* the volume only: what the slider shows */
    bool held;                  /* the volume only: a finger is on the band */
    int16_t inflight;           /* the value of the request in flight, -1 none */
    int16_t waiting;            /* the value waiting to be sent, -1 none */
    uint32_t token;             /* the request in flight */
    uint32_t sent_ms;
} ctl_t;

static struct {
    const sound_ops_t *ops;
    sound_state_t st;           /* the last STATE applied (off when discarded) */
    bool applied;               /* a STATE of this session was applied: st is the session's previous STATE */
    bool mic;
    ctl_t c[SOUND_CTL_COUNT];
    uint32_t token;
    uint32_t gen, session;
    uint32_t states, requests;
    bool lb_on;
    uint32_t lb_until, lb_gen;
    sound_lb_t lb;
    sound_ui_diag_t ui;
} S;

static const uint16_t METHOD[SOUND_CTL_COUNT] = {SOUND_M_SET_VOLUME, SOUND_M_SET_MUTE, SOUND_M_SET_MIC_MUTE};
static const char *const PENDING_NAME[SOUND_CTL_COUNT] = {"volume", "mute", "mic_mute"};

static void lock(void)
{
    if (S.ops && S.ops->lock) S.ops->lock();
}

static void unlock(void)
{
    if (S.ops && S.ops->unlock) S.ops->unlock();
}

static uint32_t now_ms(void) { return S.ops && S.ops->now_ms ? S.ops->now_ms() : 0; }

static void ctl_reset(ctl_t *c)
{
    memset(c, 0, sizeof *c);
    c->known = c->shown = c->inflight = c->waiting = -1;
}

static bool ctl_idle(const ctl_t *c) { return !c->held && c->inflight < 0 && c->waiting < 0; }

/* Ctl.queue: a value equal to the one in flight -- or, with nothing in flight, to the computer's -- is not sent. */
static void ctl_queue(ctl_t *c, int v)
{
    const int ref = c->inflight >= 0 ? c->inflight : c->known;
    c->waiting = (int16_t)(v == ref ? -1 : v);
}

/* Keyboard._sync: an idle slider shows the computer's value. */
static void sync_shown(void)
{
    ctl_t *v = &S.c[SOUND_CTL_VOL];
    if (ctl_idle(v)) v->shown = v->known;
}

/* The state goes: a HELLO, the link lost. Nothing waits, answers that follow are ignored, the level bar leaves. */
static void discard_locked(void)
{
    sound_state_off(&S.st);
    S.applied = false;
    S.mic = false;
    for (int k = 0; k < SOUND_CTL_COUNT; k++) ctl_reset(&S.c[k]);
    S.lb_on = false;
    S.session++;
    S.gen++;
}

void sound_core_init(const sound_ops_t *ops)
{
    memset(&S, 0, sizeof S);
    S.ops = ops;
    sound_state_off(&S.st);
    for (int k = 0; k < SOUND_CTL_COUNT; k++) ctl_reset(&S.c[k]);
    S.token = 1;
}

int sound_core_state(m80_cbor_item_t body, const char **bad)
{
    sound_state_t s;
    const int e = sound_state_parse(body, &s, bad);
    if (e) return e;                                       /* the previous state stays */
    sound_lb_ctx_t ctx = {.panel_open = false, .display = SOUND_DISPLAY_ON, .pager_started = true};
    if (S.ops && S.ops->lb_ctx) S.ops->lb_ctx(&ctx);       /* (other components' locks: before ours) */
    const uint32_t now = now_ms();
    lock();
    sound_lb_t lb;
    if (sound_level_bar(S.applied ? &S.st : NULL, &s, &ctx, &lb)) {
        S.lb = lb;
        S.lb_on = true;
        S.lb_until = now + SOUND_HUD_MS;                   /* held 2 s after the last change; updated in place */
        S.lb_gen++;
    }
    if (!s.on) S.lb_on = false;                            /* leaves at once when `on` turns false */
    S.st = s;
    S.applied = true;
    S.states++;
    /* Keyboard.state: the computer's word for every control (none while `on` is false: nothing is a target) */
    S.mic = s.on && s.mic;
    S.c[SOUND_CTL_VOL].known = s.on ? s.vol : -1;
    S.c[SOUND_CTL_MUTED].known = s.on ? s.muted : -1;
    S.c[SOUND_CTL_MIC_MUTED].known = S.mic ? s.mic_muted : -1;
    if (!s.on)                                             /* no request is sent while `on` is false */
        for (int k = 0; k < SOUND_CTL_COUNT; k++) {
            S.c[k].waiting = -1;
            S.c[k].held = false;
        }
    sync_shown();
    S.gen++;
    unlock();
    return 0;
}

void sound_core_hello(void)
{
    lock();
    discard_locked();
    unlock();
}

void sound_core_down(int v)
{
    lock();
    ctl_t *c = &S.c[SOUND_CTL_VOL];
    if (S.st.on && c->known >= 0) {                        /* no volume control: no target */
        c->held = true;
        c->shown = (int16_t)v;
        ctl_queue(c, v);
        S.gen++;
    }
    unlock();
}

void sound_core_move(int v)
{
    lock();
    ctl_t *c = &S.c[SOUND_CTL_VOL];
    if (c->held && c->shown != v) {
        c->shown = (int16_t)v;
        ctl_queue(c, v);
        S.gen++;
    }
    unlock();
}

void sound_core_up(void)
{
    lock();
    ctl_t *c = &S.c[SOUND_CTL_VOL];
    if (c->held) {
        c->held = false;
        sync_shown();
        S.gen++;
    }
    unlock();
}

void sound_core_tap(int k)
{
    if (k != SOUND_CTL_MUTED && k != SOUND_CTL_MIC_MUTED) return;
    lock();
    ctl_t *c = &S.c[k];
    if (S.st.on && c->known >= 0) {                        /* no mute control, no microphone: no target */
        ctl_queue(c, !c->known);                           /* the opposite of what the computer reports */
        S.gen++;
    }
    unlock();
}

/* Keyboard.answer, under the lock: the toast's text into toast (or ""). */
static void answer_locked(int k, bool ok, const char *reason, int vol, int muted, int mic_muted, char *toast, size_t tn)
{
    ctl_t *c = &S.c[k];
    toast[0] = '\0';
    const int asked = c->inflight;
    c->inflight = -1;
    if (ok) {
        if (k == SOUND_CTL_VOL) {
            S.c[SOUND_CTL_VOL].known = (int16_t)vol;
            S.c[SOUND_CTL_MUTED].known = (int16_t)muted;
        } else if (k == SOUND_CTL_MUTED) {
            S.c[SOUND_CTL_MUTED].known = (int16_t)muted;
        } else {
            S.c[SOUND_CTL_MIC_MUTED].known = (int16_t)mic_muted;
        }
    } else if (ctl_idle(c)) {                              /* only the last request of a method shows one */
        static const char *const LABEL[SOUND_CTL_COUNT][2] = {
            {"Volume", "Volume"}, {"Unmute", "Mute"}, {"Mic unmute", "Mic mute"}};
        snprintf(toast, tn, "%s failed: %s", LABEL[k][asked == 1], reason);
    }
    sync_shown();
    S.gen++;
}

/* A bool member of an ok answer: present and a bool, else -1 (STATE's presence rules). */
static int member_bool(m80_cbor_item_t map, const char *key)
{
    m80_cbor_item_t v;
    bool b;
    return m80_cbor_map_get(map, key, &v) && m80_cbor_get_bool(v, &b) ? (b ? 1 : 0) : -1;
}

void sound_core_answer(uint32_t token, int kind, const uint8_t *payload, size_t plen)
{
    /* decode first (no lock needed) */
    bool ok = false;
    char reason[SOUND_REASON_MAX + 1] = "not accepted"; /* an ERR, or an answer that is not {"ok": bool, ...} */
    int vol = -1, muted = -1, mic_muted = -1;
    if (kind < 0) {
        snprintf(reason, sizeof reason, "no reply");
    } else if (kind == M80_KIND_RSP) {
        m80_cbor_item_t map, v;
        bool b;
        if (plen && m80_cbor_parse(payload, plen, &map) && m80_cbor_type(map) == M80_CBOR_MAP &&
            m80_cbor_map_get(map, "ok", &v) && m80_cbor_get_bool(v, &b)) {
            ok = b;
            if (ok) {
                uint64_t u;
                if (m80_cbor_map_get(map, "vol", &v) && m80_cbor_get_uint(v, &u)) vol = u > 100 ? 100 : (int)u;
                muted = member_bool(map, "muted");
                mic_muted = member_bool(map, "mic_muted");
            } else {
                const char *s;
                size_t len;
                if (m80_cbor_map_get(map, "reason", &v) && m80_cbor_get_text(v, &s, &len) && sound_utf8_valid(s, len)) {
                    const char *z = memchr(s, 0, len);
                    if (z) len = (size_t)(z - s);
                    len = sound_utf8_cut(s, len, SOUND_REASON_MAX);
                    if (len) {
                        memcpy(reason, s, len);
                        reason[len] = '\0';
                    }
                }
            }
        }
    }
    char toast[SOUND_TOAST_MAX] = "";
    lock();
    for (int k = 0; k < SOUND_CTL_COUNT; k++) {
        ctl_t *c = &S.c[k];
        if (c->inflight >= 0 && c->token == token) {       /* else nobody waits for it: ignored */
            answer_locked(k, ok, reason, vol, muted, mic_muted, toast, sizeof toast);
            break;
        }
    }
    unlock();
    if (toast[0] && S.ops && S.ops->toast) S.ops->toast(toast);
}

void sound_core_tick(void)
{
    if (!S.ops) return;
    const bool linked = S.ops->linked ? S.ops->linked() : true;
    const uint32_t now = now_ms();
    /* the link lost (15 s without a frame): the state is discarded */
    lock();
    if (!linked && S.applied) discard_locked();            /* (requests are only ever sent with a STATE applied) */
    unlock();
    /* a request unanswered for 1 s: "no reply" (an answer after it is ignored) */
    for (int k = 0; k < SOUND_CTL_COUNT; k++) {
        lock();
        const bool late = S.c[k].inflight >= 0 && now - S.c[k].sent_ms >= SOUND_TIMEOUT_MS;
        const uint32_t token = S.c[k].token;
        unlock();
        if (late) sound_core_answer(token, -1, NULL, 0);
    }
    /* per method at most one request per tick and one in flight; nothing while discarded, off or unlinked */
    for (int k = 0; k < SOUND_CTL_COUNT; k++) {
        uint8_t buf[16];
        m80_cbor_writer_t w;
        int n = 0, v = -1;
        uint32_t token = 0;
        lock();
        ctl_t *c = &S.c[k];
        if (linked && S.applied && S.st.on && c->inflight < 0 && c->waiting >= 0) {
            v = c->waiting;
            m80_cbor_writer_init(&w, buf, sizeof buf);
            m80_cbor_map_begin(&w);
            if (k == SOUND_CTL_VOL) m80_cbor_kv_uint(&w, "vol", (uint64_t)v);
            else m80_cbor_kv_bool(&w, "muted", v == 1);
            m80_cbor_map_end(&w);
            n = m80_cbor_writer_finish(&w);
            c->inflight = (int16_t)v;
            c->waiting = -1;
            c->token = token = S.token++;
            if (S.token == 0) S.token = 1;
            c->sent_ms = now;
            S.gen++;
        }
        unlock();
        if (v < 0 || n <= 0) continue;
        if (S.ops->request && S.ops->request(METHOD[k], buf, (size_t)n, SOUND_TIMEOUT_MS, token) >= 0) {
            lock();
            S.requests++;
            unlock();
        } else {                                           /* not sent: it waits again (unless a newer one does) */
            lock();
            if (c->inflight >= 0 && c->token == token) {
                c->inflight = -1;
                if (c->waiting < 0) ctl_queue(c, v);
            }
            unlock();
        }
    }
}

void sound_core_view(sound_view_t *v)
{
    lock();
    v->gen = S.gen;
    v->session = S.session;
    v->applied = S.applied;
    v->st = S.st;
    v->vol_shown = S.c[SOUND_CTL_VOL].shown;
    v->vol = S.c[SOUND_CTL_VOL].known;
    v->muted = S.c[SOUND_CTL_MUTED].known;
    v->mic_muted = S.c[SOUND_CTL_MIC_MUTED].known;
    v->held = S.c[SOUND_CTL_VOL].held;
    v->lb_on = S.lb_on;
    v->lb_until = S.lb_until;
    v->lb_gen = S.lb_gen;
    v->lb = S.lb;
    unlock();
}

void sound_core_lb_leave(void)
{
    lock();
    if (S.lb_on) {
        S.lb_on = false;
        S.gen++;
    }
    unlock();
}

void sound_view_look(const sound_view_t *v, sound_look_t *out)
{
    const bool on = v->applied && v->st.on;
    sound_look(on, v->st.has_name ? v->st.name : NULL, on && v->vol >= 0 ? v->vol_shown : -1, v->muted, v->st.mic,
               v->mic_muted, v->st.mic_use, out);
    if (on && v->vol >= 0 && v->vol_shown < 0) out->level = v->vol;
}

void sound_core_shown(int *vol, int *muted, int *mic_muted)
{
    lock();
    *vol = S.c[SOUND_CTL_VOL].shown;
    *muted = S.c[SOUND_CTL_MUTED].known;
    *mic_muted = S.c[SOUND_CTL_MIC_MUTED].known;
    unlock();
}

void sound_core_ui_diag_set(const sound_ui_diag_t *d)
{
    lock();
    S.ui = *d;
    unlock();
}

static void kv_opt_uint(m80_cbor_writer_t *w, const char *k, int v)
{
    m80_cbor_put_text(w, k);
    if (v < 0) m80_cbor_put_null(w);
    else m80_cbor_put_uint(w, (uint64_t)v);
}

static void kv_opt_bool(m80_cbor_writer_t *w, const char *k, int v)
{
    m80_cbor_put_text(w, k);
    if (v < 0) m80_cbor_put_null(w);
    else m80_cbor_put_bool(w, v == 1);
}

static void kv_opt_text(m80_cbor_writer_t *w, const char *k, const char *v)
{
    m80_cbor_put_text(w, k);
    if (!v || !v[0]) m80_cbor_put_null(w);
    else m80_cbor_put_text(w, v);
}

void sound_core_dbg(m80_cbor_writer_t *w)
{
    sound_view_t v;
    sound_core_view(&v);
    lock();
    const sound_ui_diag_t ui = S.ui;
    const uint32_t states = S.states, requests = S.requests;
    bool pending[SOUND_CTL_COUNT];
    for (int k = 0; k < SOUND_CTL_COUNT; k++) pending[k] = S.c[k].inflight >= 0 || S.c[k].waiting >= 0;
    unlock();
    sound_look_t L;
    sound_view_look(&v, &L);
    const bool on = v.applied && v.st.on;
    m80_cbor_map_begin(w);
    m80_cbor_kv_bool(w, "on", on);
    m80_cbor_kv_bool(w, "hud", on && v.st.hud);
    m80_cbor_put_text(w, "name");
    if (on && v.st.has_name) m80_cbor_put_text(w, v.st.name); /* (an empty name is still a name) */
    else m80_cbor_put_null(w);
    kv_opt_uint(w, "vol", on ? v.vol : -1);
    kv_opt_bool(w, "muted", on ? v.muted : -1);
    m80_cbor_kv_bool(w, "mic", on && v.st.mic);
    kv_opt_bool(w, "mic_muted", on ? v.mic_muted : -1);
    kv_opt_bool(w, "mic_use", on && v.st.mic ? v.st.mic_use : -1);
    kv_opt_uint(w, "thumb", on && v.vol >= 0 ? v.vol_shown : -1);
    m80_cbor_put_text(w, "pending");
    m80_cbor_array_begin(w);
    for (int k = 0; k < SOUND_CTL_COUNT; k++)
        if (pending[k]) m80_cbor_put_text(w, PENDING_NAME[k]);
    m80_cbor_array_end(w);
    m80_cbor_kv_text(w, "entry", L.visible ? L.speaker : "hidden");
    kv_opt_text(w, "mic_glyph", L.visible ? L.mic : NULL);
    m80_cbor_kv_bool(w, "panel", ui.panel);
    kv_opt_text(w, "row", ui.row);
    kv_opt_text(w, "level_bar", ui.level_bar);
    m80_cbor_kv_uint(w, "states", states);
    m80_cbor_kv_uint(w, "requests", requests);
    m80_cbor_map_end(w);
}

/* ------------------------------------------------------------------------------------------------ glyphs */

const sound_icon_t *sound_icon_find(const char *name, int size)
{
    for (size_t i = 0; i < SOUND_ICON_COUNT; i++)
        if (SOUND_ICONS[i].size == size && strcmp(SOUND_ICONS[i].name, name) == 0) return &SOUND_ICONS[i];
    return NULL;
}
