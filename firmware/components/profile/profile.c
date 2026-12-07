/*
 * profile -- the section-activation seam (include/profile.h) and the activation state of the profiles feature
 * (docs/contracts/profiles/README.md "Activation (device)", "Seams"): the PROFILE_SECTION registry, every activation
 * (neutral at boot, the session host's cached profile after a HELLO, the profile a COMMIT installed, neutral after a
 * FORGET of the active one), on_store_changed, the clock stamp of last_used, and the seam functions. The channel's
 * requests are in profile_chan.c, the card in profile_store.c.
 *
 * Portable C (host-tested). The firmware's single core is profile_global(); its environment (the card, SHA-256, the
 * clock, a lock) is installed by profile_esp.c before the boot activation. Activations other than the boot one run on
 * the link task: in the tick after the HELLO response, after the COMMIT / FORGET response -- or, if a channel 7 request
 * arrives first, before that request is handled.
 */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "m80_reg.h"
#include "profile_internal.h"

static profile_section_t *s_registry; /* sorted by (order, id); filled by constructors before app_main */
static profile_core_t s_core;
static bool s_core_ready;

/* ------------------------------------------------------------------------------------------------ registry */

static bool before(const profile_section_t *a, const profile_section_t *b)
{
    if (a->order != b->order) return a->order < b->order;
    return strcmp(a->id ? a->id : "", b->id ? b->id : "") < 0;
}

void profile_section_insert(profile_section_t **head, profile_section_t *s)
{
    profile_section_t **p = head;
    while (*p && !before(s, *p)) p = &(*p)->next;
    s->next = *p;
    *p = s;
}

void profile_section_register(profile_section_t *s) { profile_section_insert(&s_registry, s); }

/* ------------------------------------------------------------------------------------------------ core */

static void lock(profile_core_t *c)
{
    if (c->env.lock) c->env.lock(c->env.ctx);
}

static void unlock(profile_core_t *c)
{
    if (c->env.unlock) c->env.unlock(c->env.ctx);
}

static void core_step(void *ctx, unsigned step)
{
    profile_core_t *c = ctx;
    if (c->halt_at && step == c->halt_at && c->env.halt) c->env.halt(c->env.ctx, step);
}

static void neutral(profile_activation_t *a)
{
    memset(a, 0, sizeof *a); /* has_host false, name "" */
    a->source = PROFILE_SOURCE_NEUTRAL;
}

/* The firmware's ACTIVE EVTs go out on the registered link (any task may send); none before M80_PHASE_LINK. */
static void link_send_evt(void *ctx, uint16_t method, const uint8_t *payload, size_t n)
{
    (void)ctx;
    m80_link_t *l = m80_reg_link();
    if (l) m80_link_send_evt(l, PROFILE_CHAN, method, payload, n);
}

static void fill_defaults(profile_env_t *e)
{
    if (!e->alloc || !e->free) {
        e->alloc = malloc;
        e->free = free;
    }
}

static void attach_store(profile_core_t *c)
{
    profile_store_init(&c->store, c->env.fs, c->env.hash);
    c->store.step = core_step;
    c->store.step_ctx = c;
}

void profile_core_init(profile_core_t *c, const profile_env_t *env, profile_section_t *const *sections)
{
    memset(c, 0, sizeof *c);
    if (env) c->env = *env;
    fill_defaults(&c->env);
    c->sections = sections;
    attach_store(c);
    neutral(&c->active);
}

profile_core_t *profile_global(void)
{
    if (!s_core_ready) {
        const profile_env_t env = { .send_evt = link_send_evt };
        profile_core_init(&s_core, &env, &s_registry);
        s_core_ready = true;
    }
    return &s_core;
}

void profile_global_install(const profile_env_t *env)
{
    profile_core_t *c = profile_global();
    c->env = *env;
    if (!c->env.send_evt) c->env.send_evt = link_send_evt;
    fill_defaults(&c->env);
    attach_store(c);
}

static uint64_t clock_now(profile_core_t *c)
{
    if (!c->env.clock_valid || !c->env.now_s || !c->env.clock_valid(c->env.ctx)) return 0;
    return c->env.now_s(c->env.ctx);
}

static void announce(profile_core_t *c, const profile_activation_t *a)
{
    if (!c->env.send_evt) return;
    static const char *const src[] = { "neutral", "cache", "sync" };
    uint8_t buf[64];
    m80_cbor_writer_t w;
    m80_cbor_writer_init(&w, buf, sizeof buf);
    m80_cbor_map_begin(&w);
    m80_cbor_put_text(&w, "host_id");
    if (a->has_host) m80_cbor_put_bytes(&w, a->host_id, PROFILE_HOST_ID_LEN);
    else m80_cbor_put_null(&w);
    m80_cbor_put_text(&w, "rev");
    if (a->has_host) m80_cbor_put_bytes(&w, a->rev, PROFILE_REV_LEN);
    else m80_cbor_put_null(&w);
    m80_cbor_kv_text(&w, "source", src[a->source]);
    m80_cbor_map_end(&w);
    int n = m80_cbor_writer_finish(&w);
    if (n > 0) c->env.send_evt(c->env.ctx, PROFILE_ACTIVE, buf, (size_t)n);
}

/*
 * One activation: m = the activated host profile's manifest (NULL: neutral), recorded = its stored last_used. Every
 * registered section's on_activate runs exactly once, in order, with its file of that profile; then, while a session
 * is live (every activation but the boot one), ACTIVE goes to the host.
 */
static void activate(profile_core_t *c, profile_source_t src, const profile_manifest_t *m, uint64_t recorded,
                     bool send)
{
    profile_activation_t a;
    neutral(&a);
    a.source = m ? src : PROFILE_SOURCE_NEUTRAL;
    if (m) {
        a.has_host = true;
        memcpy(a.host_id, m->host_id, PROFILE_HOST_ID_LEN);
        memcpy(a.rev, m->rev, PROFILE_REV_LEN);
        memcpy(a.name, m->name, sizeof a.name);
    }
    lock(c);
    c->active = a;
    c->activations++;
    unlock(c);

    c->stamp_due = false;
    if (m) {
        /* last activation time; before the clock is valid it is 0 and stamped once it is (profile_core_tick) */
        const uint64_t t = clock_now(c);
        c->stamp_due = t == 0;
        if (t != recorded) profile_store_set_last_used(&c->store, m->host_id, t);
    }

    c->ndbg = 0;
    for (profile_section_t *s = c->sections ? *c->sections : NULL; s; s = s->next) {
        profile_section_data_t d = { .status = PROFILE_SECTION_NONE, .data = NULL, .len = 0 };
        uint8_t *buf = NULL;
        size_t len = 0;
        if (m) {
            const size_t nl = s->name ? strlen(s->name) : 0;
            d.status = PROFILE_SECTION_ABSENT; /* a name that is not a section name cannot be in a manifest */
            if (profile_section_name_ok(s->name, nl)) {
                char path[PROFILE_PATH_MAX];
                snprintf(path, sizeof path, "%s.cbor", s->name);
                d.status = profile_store_read(&c->store, m->host_id, m, path, s->max_bytes, c->env.alloc, &buf, &len);
                if (d.status == PROFILE_SECTION_PRESENT) {
                    d.data = buf;
                    d.len = len;
                }
            }
        }
        if (c->ndbg < PROFILE_DBG_SECTIONS) {
            profile_dbg_section_t *g = &c->dbg[c->ndbg++];
            snprintf(g->name, sizeof g->name, "%s", s->name ? s->name : "");
            g->status = d.status;
            g->bytes = (uint32_t)len;
        }
        if (s->on_activate) s->on_activate(s->ctx, &a, &d);
        if (buf) c->env.free(buf);
    }
    if (send) announce(c, &a);
}

static void store_changed(profile_core_t *c)
{
    c->store_changes++;
    for (profile_section_t *s = c->sections ? *c->sections : NULL; s; s = s->next)
        if (s->on_store_changed) s->on_store_changed(s->ctx);
}

/* The boot activation is the start-up stage "profile" (design/screens/keyboard/boot.md): signalled here, around the
 * work, so the start-up screen's ring shows it wherever the phase hook sits. */
void profile_core_boot(profile_core_t *c)
{
    if (c->env.boot_stage) c->env.boot_stage(c->env.ctx, false);
    activate(c, PROFILE_SOURCE_NEUTRAL, NULL, 0, false);
    if (c->env.boot_stage) c->env.boot_stage(c->env.ctx, true);
}

void profile_core_recover(profile_core_t *c) { profile_store_recover(&c->store); }

void profile_core_hello(profile_core_t *c, bool has_host_id, const uint8_t host_id[PROFILE_HOST_ID_LEN])
{
    c->session_host = has_host_id;
    if (has_host_id) memcpy(c->host_id, host_id, PROFILE_HOST_ID_LEN);
    else memset(c->host_id, 0, sizeof c->host_id);
    c->begun = false;                       /* a COMMIT of this session needs a BEGIN of this session */
    c->pending = PROFILE_PEND_HANDSHAKE;    /* replaces a pending one: this session's activation decides */
}

/* The handshake: staging of earlier sessions goes; the session host's cached profile, current or not, or neutral. */
static void handshake(profile_core_t *c)
{
    uint64_t recorded = 0;
    if (profile_store_present(&c->store)) {
        profile_store_clear_staging(&c->store);
        if (c->session_host && profile_store_load(&c->store, c->host_id, &c->act, NULL, &recorded) == FILES_OK) {
            activate(c, PROFILE_SOURCE_CACHE, &c->act, recorded, true);
            return;
        }
    }
    activate(c, PROFILE_SOURCE_NEUTRAL, NULL, 0, true);
}

void profile_core_tick(profile_core_t *c)
{
    const profile_pend_t p = c->pending;
    c->pending = PROFILE_PEND_NONE;
    uint64_t recorded = 0;
    switch (p) {
    case PROFILE_PEND_HANDSHAKE:
        handshake(c);
        break;
    case PROFILE_PEND_SYNC:
        if (profile_store_load(&c->store, c->want.host_id, &c->act, NULL, &recorded) == FILES_OK)
            activate(c, PROFILE_SOURCE_SYNC, &c->act, recorded, true);
        else
            activate(c, PROFILE_SOURCE_NEUTRAL, NULL, 0, true); /* the card lost it meanwhile */
        break;
    case PROFILE_PEND_NEUTRAL:
        activate(c, PROFILE_SOURCE_NEUTRAL, NULL, 0, true);
        break;
    case PROFILE_PEND_NONE:
        break;
    }
    if (c->store_changed) {
        c->store_changed = false;
        store_changed(c);
    }
    if (c->stamp_due && c->active.has_host) {
        const uint64_t t = clock_now(c);
        if (t) {
            c->stamp_due = false;
            profile_store_set_last_used(&c->store, c->active.host_id, t);
        }
    }
}

void profile_core_active(profile_core_t *c, profile_activation_t *out)
{
    lock(c);
    *out = c->active;
    unlock(c);
}

size_t profile_core_each_section(profile_core_t *c, const char *name,
                                 void (*fn)(void *ctx, const uint8_t host_id[16], const profile_section_data_t *d),
                                 void *ctx)
{
    const size_t nl = name ? strlen(name) : 0;
    if (!fn || !profile_section_name_ok(name, nl) || !profile_store_present(&c->store)) return 0;
    /* the size limit: the registered section of that name, else the largest registered one */
    uint32_t max = 0, largest = 0;
    for (profile_section_t *s = c->sections ? *c->sections : NULL; s; s = s->next) {
        if (s->max_bytes > largest) largest = s->max_bytes;
        if (s->name && strcmp(s->name, name) == 0 && s->max_bytes > max) max = s->max_bytes;
    }
    if (!max) max = largest;
    char path[PROFILE_PATH_MAX];
    snprintf(path, sizeof path, "%s.cbor", name);
    const int n = profile_store_scan(&c->store, c->scan, PROFILE_SCAN_MAX);
    size_t visited = 0;
    for (int i = 0; i < n; i++) {
        uint8_t id[PROFILE_HOST_ID_LEN];
        memcpy(id, c->scan[i].host_id, sizeof id);
        if (profile_store_load(&c->store, id, &c->each, NULL, NULL) != FILES_OK) continue;
        uint8_t *buf = NULL;
        size_t len = 0;
        profile_section_data_t d = { .data = NULL, .len = 0 };
        d.status = profile_store_read(&c->store, id, &c->each, path, max, c->env.alloc, &buf, &len);
        if (d.status == PROFILE_SECTION_PRESENT) {
            d.data = buf;
            d.len = len;
        }
        fn(ctx, id, &d);
        if (buf) c->env.free(buf);
        visited++;
    }
    return visited;
}

/* ------------------------------------------------------------------------------------------------ seam */

void profile_active(profile_activation_t *out) { profile_core_active(profile_global(), out); }

bool profile_active_name(char *buf, size_t n)
{
    profile_activation_t a;
    profile_core_active(profile_global(), &a);
    if (!buf || !n) return a.has_host;
    buf[0] = 0;
    if (!a.has_host) return false;
    size_t len = strlen(a.name);
    if (len > n - 1) {
        len = n - 1;
        while (len > 0 && ((uint8_t)a.name[len] & 0xC0) == 0x80) len--; /* never half a UTF-8 character */
    }
    memcpy(buf, a.name, len);
    buf[len] = 0;
    return true;
}

size_t profile_each_section(const char *name,
                            void (*fn)(void *ctx, const uint8_t host_id[16], const profile_section_data_t *d),
                            void *ctx)
{
    return profile_core_each_section(profile_global(), name, fn, ctx);
}

/* The boot activation: neutral, main task, before the UI is built (no card access). */
static void profile_boot(m80_link_t *link)
{
    (void)link;
    profile_core_boot(profile_global());
}
M80_INIT(profile_boot, M80_PHASE_SETTINGS, 900, profile_boot);
