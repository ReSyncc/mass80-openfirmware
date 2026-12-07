/*
 * A fake device under sound_core for the host tests: a settable clock and link state, the level bar's context,
 * captured SET_* requests (method, payload, token) and toasts. Each test file includes it (static: one instance per
 * file) and calls fake_setup().
 */
#pragma once
#include <stdio.h>
#include <string.h>
#include "m80_cbor.h"
#include "sound_core.h"

#define FAKE_REQS 64
#define FAKE_TOASTS 16

static __attribute__((unused)) struct {
    uint32_t now;
    bool linked;
    sound_lb_ctx_t lb;
    bool refuse_requests;
    int n_reqs;
    struct { uint16_t method; uint8_t payload[16]; size_t n; uint32_t token, timeout; uint32_t t; } req[FAKE_REQS];
    int n_toasts;
    char toast[FAKE_TOASTS][SOUND_TOAST_MAX];
} F;

static inline void fake_lock(void) {}
static inline void fake_unlock(void) {}
static inline uint32_t fake_now(void) { return F.now; }
static inline bool fake_linked(void) { return F.linked; }
static inline void fake_lb_ctx(sound_lb_ctx_t *c) { *c = F.lb; }

static inline int fake_request(uint16_t method, const uint8_t *payload, size_t n, uint32_t timeout_ms, uint32_t token)
{
    if (F.refuse_requests || F.n_reqs >= FAKE_REQS || n > sizeof F.req[0].payload) return -1;
    F.req[F.n_reqs].method = method;
    memcpy(F.req[F.n_reqs].payload, payload, n);
    F.req[F.n_reqs].n = n;
    F.req[F.n_reqs].token = token;
    F.req[F.n_reqs].timeout = timeout_ms;
    F.req[F.n_reqs].t = F.now;
    return 0x100 + F.n_reqs++;
}

static inline void fake_toast(const char *text)
{
    if (F.n_toasts < FAKE_TOASTS) snprintf(F.toast[F.n_toasts++], sizeof F.toast[0], "%s", text);
}

static __attribute__((unused)) const sound_ops_t FAKE_OPS = {
    .lock = fake_lock, .unlock = fake_unlock, .now_ms = fake_now, .linked = fake_linked, .request = fake_request,
    .toast = fake_toast, .lb_ctx = fake_lb_ctx,
};

static inline void fake_setup(void)
{
    memset(&F, 0, sizeof F);
    F.linked = true;
    F.now = 100000;
    F.lb = (sound_lb_ctx_t){.panel_open = false, .display = SOUND_DISPLAY_ON, .pager_started = true};
    sound_core_init(&FAKE_OPS);
}

/* The token of the last request of a method (0: none sent). */
static inline uint32_t fake_token_of(uint16_t method)
{
    for (int i = F.n_reqs - 1; i >= 0; i--)
        if (F.req[i].method == method) return F.req[i].token;
    return 0;
}

static inline m80_cbor_item_t item_of(const uint8_t *b, size_t n)
{
    m80_cbor_item_t it = {0};
    m80_cbor_parse(b, n, &it);
    return it;
}

/* ---- payloads: a map written key by key ---- */
typedef struct {
    uint8_t buf[512];
    m80_cbor_writer_t w;
} pl_t;

static inline void pl_begin(pl_t *p)
{
    m80_cbor_writer_init(&p->w, p->buf, sizeof p->buf);
    m80_cbor_map_begin(&p->w);
}

static inline m80_cbor_item_t pl_end(pl_t *p)
{
    m80_cbor_map_end(&p->w);
    m80_cbor_item_t it = {0};
    const int n = m80_cbor_writer_finish(&p->w);
    if (n > 0) m80_cbor_parse(p->buf, (size_t)n, &it);
    return it;
}

static inline size_t pl_len(pl_t *p)
{
    const int n = m80_cbor_writer_finish(&p->w);
    return n > 0 ? (size_t)n : 0;
}

/* The full state of the fixtures' story (vectors.py FULL) as a payload, plus overrides by the caller. */
static inline void pl_full(pl_t *p)
{
    pl_begin(p);
    m80_cbor_kv_bool(&p->w, "on", true);
    m80_cbor_kv_bool(&p->w, "hud", true);
    m80_cbor_kv_text(&p->w, "name", "MacBook Pro Speakers");
    m80_cbor_kv_uint(&p->w, "vol", 50);
    m80_cbor_kv_bool(&p->w, "muted", false);
    m80_cbor_kv_bool(&p->w, "mic", true);
    m80_cbor_kv_bool(&p->w, "mic_muted", false);
    m80_cbor_kv_bool(&p->w, "mic_use", false);
}

static inline int apply_state(m80_cbor_item_t it)
{
    const char *bad = NULL;
    return sound_core_state(it, &bad);
}
