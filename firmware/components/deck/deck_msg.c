/*
 * Channel 5 payloads (docs/contracts/deck/channel.md): STATE_SET, ACK and PAGE from the host decoded with the
 * channel's rules (a missing required key or an id outside the rule drops the message; unknown keys are ignored),
 * INPUT and PAGE to the host encoded as canonical CBOR, and the dbg.deck_act request. Portable C (host-tested:
 * test_host/test_deck_msg.c, against the golden frames of docs/contracts/deck/fixtures/vectors.json).
 */
#include <string.h>
#include "deck_internal.h"

const char *deck_ev_name(deck_ev_t ev)
{
    static const char *const N[] = {"down", "up", "long", "cancel"};
    return (unsigned)ev < 4 ? N[ev] : "cancel";
}

static bool is_null(m80_cbor_item_t it) { return it.n == 1 && it.p[0] == 0xF6; }

static bool get_id(m80_cbor_item_t map, const char *key, char out[DECK_ID_MAX + 1])
{
    m80_cbor_item_t it;
    const char *s;
    size_t n;
    if (!m80_cbor_map_get(map, key, &it) || !m80_cbor_get_text(it, &s, &n) || !deck_id_ok(s, n)) return false;
    memcpy(out, s, n);
    out[n] = '\0';
    return true;
}

bool deck_msg_state_set(m80_cbor_item_t body, deck_state_msg_t *o)
{
    memset(o, 0, sizeof *o);
    if (!body.p || m80_cbor_type(body) != M80_CBOR_MAP || !get_id(body, "button", o->button)) return false;
    m80_cbor_item_t it;
    const char *s;
    const uint8_t *b;
    size_t n;
    uint64_t v;
    bool f;
    if (m80_cbor_map_get(body, "on", &it)) {
        if (is_null(it)) o->keys |= DECK_LIVE_ON, o->nulls |= DECK_LIVE_ON;
        else if (m80_cbor_get_bool(it, &f)) o->keys |= DECK_LIVE_ON, o->on = f;
    }
    if (m80_cbor_map_get(body, "label", &it)) {
        if (is_null(it)) o->keys |= DECK_LIVE_LABEL, o->nulls |= DECK_LIVE_LABEL;
        else if (m80_cbor_get_text(it, &s, &n)) o->keys |= DECK_LIVE_LABEL, deck_copy_cut(o->label, s, n, DECK_LABEL_MAX);
    }
    if (m80_cbor_map_get(body, "icon", &it)) {
        if (is_null(it)) o->keys |= DECK_LIVE_ICON, o->nulls |= DECK_LIVE_ICON;
        else if (m80_cbor_get_bytes(it, &b, &n) && n == DECK_SHA_LEN) o->keys |= DECK_LIVE_ICON, memcpy(o->icon, b, n);
    }
    if (m80_cbor_map_get(body, "hue", &it)) {
        if (is_null(it)) o->keys |= DECK_LIVE_HUE, o->nulls |= DECK_LIVE_HUE;
        else if (m80_cbor_get_uint(it, &v)) o->keys |= DECK_LIVE_HUE, o->hue = v <= 8 ? (uint8_t)v : 0;
    }
    if (m80_cbor_map_get(body, "badge", &it)) {
        if (is_null(it)) o->keys |= DECK_LIVE_BADGE, o->nulls |= DECK_LIVE_BADGE;
        else if (m80_cbor_get_text(it, &s, &n)) o->keys |= DECK_LIVE_BADGE, deck_copy_cut(o->badge, s, n, DECK_BADGE_MAX);
    }
    if (m80_cbor_map_get(body, "progress", &it)) {
        if (is_null(it)) o->keys |= DECK_LIVE_PROGRESS, o->nulls |= DECK_LIVE_PROGRESS;
        else if (m80_cbor_get_uint(it, &v)) o->keys |= DECK_LIVE_PROGRESS, o->progress = v <= 100 ? (uint8_t)v : 100;
    }
    return true;
}

bool deck_msg_ack(m80_cbor_item_t body, deck_ack_msg_t *o)
{
    memset(o, 0, sizeof *o);
    if (!body.p || m80_cbor_type(body) != M80_CBOR_MAP || !get_id(body, "button", o->button)) return false;
    m80_cbor_item_t it;
    if (!m80_cbor_map_get(body, "press", &it) || !m80_cbor_get_uint(it, &o->press)) return false;
    if (!m80_cbor_map_get(body, "ok", &it) || !m80_cbor_get_bool(it, &o->ok)) return false;
    const char *s;
    size_t n;
    bool f;
    if (m80_cbor_map_get(body, "running", &it) && m80_cbor_get_bool(it, &f)) o->running = f;
    if (m80_cbor_map_get(body, "reason", &it) && m80_cbor_get_text(it, &s, &n) && n > 0) {
        deck_copy_cut(o->reason, s, n, DECK_REASON_MAX);
        o->has_reason = o->reason[0] != '\0';
    }
    return true;
}

bool deck_msg_page(m80_cbor_item_t body, char page[DECK_ID_MAX + 1])
{
    page[0] = '\0';
    return body.p && m80_cbor_type(body) == M80_CBOR_MAP && get_id(body, "page", page);
}

int deck_msg_input(uint8_t *buf, size_t cap, const char *page, const char *button, deck_ev_t ev, uint32_t t_ms,
                   uint32_t press)
{
    m80_cbor_writer_t w;
    m80_cbor_writer_init(&w, buf, cap);
    m80_cbor_map_begin(&w);
    m80_cbor_kv_text(&w, "page", page);
    m80_cbor_kv_text(&w, "button", button);
    m80_cbor_kv_text(&w, "ev", deck_ev_name(ev));
    m80_cbor_kv_uint(&w, "t_ms", t_ms);
    m80_cbor_kv_uint(&w, "press", press);
    m80_cbor_map_end(&w); /* the writer sorts the keys: canonical CBOR */
    return m80_cbor_writer_finish(&w);
}

int deck_msg_page_encode(uint8_t *buf, size_t cap, const char *page)
{
    m80_cbor_writer_t w;
    m80_cbor_writer_init(&w, buf, cap);
    m80_cbor_map_begin(&w);
    m80_cbor_kv_text(&w, "page", page);
    m80_cbor_map_end(&w);
    return m80_cbor_writer_finish(&w);
}

int deck_chan_handler(void *ctx, const m80_msg_t *m, m80_reply_t *r)
{
    (void)r;
    const deck_chan_ctx_t *c = ctx;
    if (m->kind == M80_KIND_REQ) return M80_ERR_UNKNOWN_METHOD; /* channel 5 has no requests (method 1 retired) */
    const uint32_t now = c && c->now_ms ? c->now_ms() : 0;
    switch (m->method) {
    case DECK_M_STATE_SET: {
        deck_state_msg_t s;
        if (deck_msg_state_set(m->body, &s)) deck_core_state_set(&s);
        break;
    }
    case DECK_M_ACK: {
        deck_ack_msg_t a;
        if (deck_msg_ack(m->body, &a)) deck_core_ack(&a, now);
        break;
    }
    case DECK_M_PAGE: {
        char page[DECK_ID_MAX + 1];
        if (deck_msg_page(m->body, page)) deck_core_host_page(page, now);
        break;
    }
    default: /* INPUT from a host, unknown methods: dropped (no reply to an EVT) */
        break;
    }
    return 0;
}

int deck_act_parse(m80_cbor_item_t value, bool *gc, profile_source_t *src, char *path, size_t path_n, bool *has_path,
                   const char **bad)
{
    static const char *const NAMES[] = {"neutral", "cache", "sync"};
    m80_cbor_item_t v;
    char s[8];
    path[0] = '\0';
    *has_path = false;
    *gc = false;
    *src = PROFILE_SOURCE_NEUTRAL;
    if (m80_cbor_type(value) != M80_CBOR_MAP) {
        *bad = "source";
        return M80_ERR_BAD_PAYLOAD;
    }
    if (m80_cbor_map_get(value, "gc", &v)) {
        bool f;
        if (!m80_cbor_get_bool(v, &f) || !f) {
            *bad = "gc";
            return M80_ERR_BAD_PAYLOAD;
        }
        *gc = true;
        return 0;
    }
    if (!m80_cbor_map_get(value, "source", &v) || !m80_cbor_get_text_buf(v, s, sizeof s)) {
        *bad = "source";
        return M80_ERR_BAD_PAYLOAD;
    }
    int k = 0;
    while (k < 3 && strcmp(s, NAMES[k]) != 0) k++;
    if (k == 3) {
        *bad = "source";
        return M80_ERR_BAD_PAYLOAD;
    }
    *src = (profile_source_t)k; /* PROFILE_SOURCE_NEUTRAL, _CACHE, _SYNC */
    if (m80_cbor_map_get(value, "path", &v) && !is_null(v)) { /* absent or null: no file */
        if (!m80_cbor_get_text_buf(v, path, path_n) || path[0] != '/' || strstr(path, "..") != NULL) {
            path[0] = '\0';
            *bad = "path";
            return M80_ERR_BAD_PAYLOAD;
        }
        *has_path = true;
    }
    return 0;
}
