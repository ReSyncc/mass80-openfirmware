/* Registries behind the M80_* registration macros (m80_reg.h). Portable C; host-tested. */
#include "m80_reg.h"
#include <stdio.h>
#include <string.h>

static m80_reg_state_t S;

static int cmp_id(const char *a, const char *b) { return strcmp(a ? a : "", b ? b : ""); }

/* --------------------------------------------------------------------------------------------- channels */

/* Sorted by channel ascending, then priority descending, then id: the first entry of each channel is active. */
static bool chan_before(const m80_reg_channel_t *a, const m80_reg_channel_t *b)
{
    if (a->chan != b->chan) return a->chan < b->chan;
    if (a->prio != b->prio) return a->prio > b->prio;
    return cmp_id(a->id, b->id) < 0;
}

void m80_reg_add_channel(m80_reg_channel_t *c)
{
    m80_reg_channel_t **p = &S.channels;
    while (*p && !chan_before(c, *p)) p = &(*p)->next;
    c->next = *p;
    *p = c;
}

const m80_reg_channel_t *m80_reg_channels(void) { return S.channels; }

const m80_reg_channel_t *m80_reg_channel_next(const m80_reg_channel_t *c)
{
    const m80_reg_channel_t *n = c->next;
    while (n && n->chan == c->chan) n = n->next; /* skip the shadowed registrations of the same channel */
    return n;
}

const m80_reg_channel_t *m80_reg_channel(uint8_t chan)
{
    for (const m80_reg_channel_t *c = m80_reg_channels(); c; c = m80_reg_channel_next(c))
        if (c->chan == chan) return c;
    return NULL;
}

size_t m80_reg_attach(m80_link_t *link)
{
    size_t n = 0;
    for (const m80_reg_channel_t *c = m80_reg_channels(); c; c = m80_reg_channel_next(c), n++)
        m80_link_register(link, c->chan, c->handler, c->ctx);
    return n;
}

size_t m80_reg_caps(const char **out, size_t max)
{
    size_t n = 0;
    for (const m80_reg_channel_t *c = m80_reg_channels(); c && n < max; c = m80_reg_channel_next(c))
        if (c->cap && c->cap[0]) out[n++] = c->cap;
    return n;
}

size_t m80_reg_channel_names(char *buf, size_t n)
{
    size_t len = 0;
    if (!n) return 0;
    buf[0] = 0;
    for (const m80_reg_channel_t *c = m80_reg_channels(); c; c = m80_reg_channel_next(c)) {
        int w = snprintf(buf + len, n - len, "%s%s", len ? ", " : "", c->name ? c->name : c->id);
        if (w < 0) break;
        if ((size_t)w >= n - len) return n - 1; /* truncated */
        len += (size_t)w;
    }
    return len;
}

/* --------------------------------------------------------------------------------------------- settings */

static bool setting_before(const m80_reg_setting_t *a, const m80_reg_setting_t *b)
{
    int k = cmp_id(a->key, b->key);
    return k != 0 ? k < 0 : cmp_id(a->id, b->id) < 0;
}

void m80_reg_add_setting(m80_reg_setting_t *s)
{
    m80_reg_setting_t **p = &S.settings;
    while (*p && !setting_before(s, *p)) p = &(*p)->next;
    s->next = *p;
    *p = s;
}

const m80_reg_setting_t *m80_reg_setting(const char *key)
{
    for (const m80_reg_setting_t *s = S.settings; s; s = s->next)
        if (s->key && strcmp(s->key, key) == 0) return s;
    return NULL;
}

/* The request body must be a map with a text "key" shorter than M80_SETTING_KEY_MAX. */
static bool read_key(const m80_msg_t *m, char key[M80_SETTING_KEY_MAX])
{
    m80_cbor_item_t k;
    return m80_cbor_type(m->body) == M80_CBOR_MAP && m80_cbor_map_get(m->body, "key", &k) &&
           m80_cbor_get_text_buf(k, key, M80_SETTING_KEY_MAX);
}

int m80_reg_get(const m80_msg_t *m, m80_reply_t *r)
{
    char key[M80_SETTING_KEY_MAX];
    if (!read_key(m, key)) return M80_ERR_BAD_PAYLOAD;
    const m80_reg_setting_t *s = m80_reg_setting(key);
    if (!s || !s->get) {
        r->err_msg = "unknown key";
        return M80_ERR_NOT_FOUND;
    }
    m80_cbor_map_begin(&r->w);
    m80_cbor_put_text(&r->w, "value");
    int code = s->get(s->ctx, m, r);
    if (code) return code;
    m80_cbor_map_end(&r->w);
    return 0;
}

int m80_reg_set(const m80_msg_t *m, m80_reply_t *r)
{
    char key[M80_SETTING_KEY_MAX];
    m80_cbor_item_t v;
    if (!read_key(m, key) || !m80_cbor_map_get(m->body, "value", &v)) return M80_ERR_BAD_PAYLOAD;
    const m80_reg_setting_t *s = m80_reg_setting(key);
    if (!s || !s->set) {
        r->err_msg = "unknown key";
        return M80_ERR_NOT_FOUND;
    }
    int code = s->set(s->ctx, m, v, r);
    if (code) return code;
    m80_cbor_map_begin(&r->w);
    m80_cbor_map_end(&r->w);
    return 0;
}

/* --------------------------------------------------------------------------------------------- hooks */

static bool hook_before(const m80_reg_hook_t *a, const m80_reg_hook_t *b)
{
    if (a->kind != b->kind) return a->kind < b->kind;
    if (a->order != b->order) return a->order < b->order;
    return cmp_id(a->id, b->id) < 0;
}

void m80_reg_add_hook(m80_reg_hook_t *h)
{
    m80_reg_hook_t **p = &S.hooks;
    while (*p && !hook_before(h, *p)) p = &(*p)->next;
    h->next = *p;
    *p = h;
}

void m80_reg_run_init(m80_phase_t phase, m80_link_t *link)
{
    if (link) S.link = link;
    for (const m80_reg_hook_t *h = S.hooks; h; h = h->next)
        if (h->kind == (uint8_t)phase && h->init) h->init(link);
}

void m80_reg_tick(m80_link_t *link, uint32_t now_ms)
{
    if (S.ticked && (uint32_t)(now_ms - S.last_tick_ms) < M80_TICK_MS) return;
    S.ticked = true;
    S.last_tick_ms = now_ms;
    for (const m80_reg_hook_t *h = S.hooks; h; h = h->next)
        if (h->kind == M80_REG_HOOK_TICK && h->tick) h->tick(link, now_ms);
}

void m80_reg_run_hello(m80_link_t *link, const struct m80_hello_req *req)
{
    for (const m80_reg_hook_t *h = S.hooks; h; h = h->next)
        if (h->kind == M80_REG_HOOK_HELLO && h->hello) h->hello(link, req);
}

m80_link_t *m80_reg_link(void) { return S.link; }

const m80_reg_hook_t *m80_reg_hook(const char *id)
{
    for (const m80_reg_hook_t *h = S.hooks; h; h = h->next)
        if (cmp_id(h->id, id) == 0) return h;
    return NULL;
}

/* --------------------------------------------------------------------------------------------- checks */

size_t m80_reg_conflicts(void (*fn)(void *ctx, const char *msg), void *ctx)
{
    char msg[160];
    size_t n = 0;
    /* in each list, a registration tying with its predecessor on the sort key (minus the id) lost to it */
    for (const m80_reg_channel_t *c = S.channels; c && c->next; c = c->next) {
        const m80_reg_channel_t *d = c->next;
        if (d->chan != c->chan || d->prio != c->prio) continue;
        const m80_reg_channel_t *w = m80_reg_channel(c->chan);
        snprintf(msg, sizeof msg, "channel %u: %s and %s are both %sregistered; %s is ignored%s", (unsigned)c->chan,
                 c->id, d->id, c->prio == M80_REG_PRIO_DEFAULT ? "default-" : "", d->id,
                 w == c ? "" : " (a higher-priority registration is active anyway)");
        if (fn) fn(ctx, msg);
        n++;
    }
    for (const m80_reg_setting_t *s = S.settings; s && s->next; s = s->next) {
        const m80_reg_setting_t *d = s->next;
        if (cmp_id(s->key, d->key) != 0) continue;
        snprintf(msg, sizeof msg, "setting \"%s\": %s and %s are both registered; %s is ignored", s->key ? s->key : "",
                 s->id, d->id, d->id);
        if (fn) fn(ctx, msg);
        n++;
    }
    return n;
}

/* --------------------------------------------------------------------------------------------- tests */

void m80_reg_swap_state(m80_reg_state_t *st)
{
    m80_reg_state_t t = S;
    S = *st;
    *st = t;
}
