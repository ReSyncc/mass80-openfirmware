/*
 * Channel 7 (profile): the device side of docs/contracts/profiles/channel.md -- STATE, BEGIN, COMMIT, FORGET, LIST and
 * the ACTIVE EVT (sent by the activation, profile.c) -- plus the link-task hooks (the tick runs pending activations,
 * the HELLO hook starts a session) and the dbg.profile diagnostics key.
 *
 * Every request refers to the session's host (the host_id of the HELLO that started the session). Before a request
 * is handled, a pending activation runs (so the handshake activation precedes any reply of the session but the HELLO
 * response, and LIST after a COMMIT shows the installed profile as just used). Error precedence: unknown method, no SD
 * card, the payload, then a missing host_id -- the same order as the service's simulator (m80-sim).
 *
 * Portable C, runs on the link task (host-tested through the registry and against the golden vectors).
 */
#include <string.h>
#include "hello_codec.h"
#include "m80_reg.h"
#include "profile_internal.h"

static int bad(const char **err_msg, const char *key)
{
    *err_msg = key;
    return M80_ERR_BAD_PAYLOAD;
}

static int io_err(int e, const char **err_msg)
{
    switch (e) {
    case FILES_E_NOMEDIA: *err_msg = "no sd card"; return M80_ERR_NOT_FOUND;
    case FILES_E_NOSPC: *err_msg = "no space"; return M80_ERR_NO_SPACE;
    default: *err_msg = "i/o error"; return M80_ERR_INTERNAL;
    }
}

static bool get_bytes(m80_cbor_item_t body, const char *key, uint8_t *out, size_t n)
{
    m80_cbor_item_t v;
    const uint8_t *b;
    size_t bn;
    if (m80_cbor_type(body) != M80_CBOR_MAP || !m80_cbor_map_get(body, key, &v) || !m80_cbor_get_bytes(v, &b, &bn) ||
        bn != n)
        return false;
    memcpy(out, b, n);
    return true;
}

static void empty_map(m80_cbor_writer_t *w)
{
    m80_cbor_map_begin(w);
    m80_cbor_map_end(w);
}

/* STATE: what the card holds for the session's host. */
static int on_state(profile_core_t *c, m80_cbor_writer_t *w, const char **err_msg)
{
    int e = FILES_E_NOENT;
    if (c->session_host) e = profile_store_load(&c->store, c->host_id, &c->req, NULL, NULL);
    if (e && e != FILES_E_NOENT) return io_err(e, err_msg);
    m80_cbor_map_begin(w);
    m80_cbor_put_text(w, "host_id");
    if (c->session_host) m80_cbor_put_bytes(w, c->host_id, PROFILE_HOST_ID_LEN);
    else m80_cbor_put_null(w);
    m80_cbor_put_text(w, "rev");
    if (e == FILES_OK) {
        m80_cbor_put_bytes(w, c->req.rev, PROFILE_REV_LEN);
        m80_cbor_kv_text(w, "name", c->req.name);
        m80_cbor_put_text(w, "files");
        profile_files_write(w, &c->req);
    } else {
        m80_cbor_put_null(w);
    }
    m80_cbor_map_end(w);
    return 0;
}

/* BEGIN {rev, name}: eviction if the card is full of other hosts' profiles, then empty staging. */
static int on_begin(profile_core_t *c, m80_cbor_item_t body, m80_cbor_writer_t *w, const char **err_msg)
{
    uint8_t rev[PROFILE_REV_LEN];
    m80_cbor_item_t v;
    const char *s;
    size_t sn;
    if (!get_bytes(body, "rev", rev, sizeof rev)) return bad(err_msg, "rev");
    if (!m80_cbor_map_get(body, "name", &v) || !m80_cbor_get_text(v, &s, &sn) || !profile_name_ok(s, sn))
        return bad(err_msg, "name");
    if (!c->session_host) {
        *err_msg = "no host id";
        return M80_ERR_DENIED;
    }
    const int evicted = profile_store_evict(&c->store, c->scan, PROFILE_SCAN_MAX, c->host_id,
                                            c->active.has_host ? c->active.host_id : NULL);
    if (evicted > 0) c->store_changed = true; /* on_store_changed in the next tick */
    if (evicted < 0) return io_err(evicted, err_msg);
    if (profile_store_begin(&c->store, c->host_id, &c->res)) {
        *err_msg = c->res.msg;
        return c->res.code;
    }
    c->begun = true;
    memset(&c->want, 0, sizeof c->want);
    memcpy(c->want.host_id, c->host_id, PROFILE_HOST_ID_LEN);
    memcpy(c->want.rev, rev, PROFILE_REV_LEN);
    memcpy(c->want.name, s, sn);
    c->want.name[sn] = 0;
    empty_map(w);
    return 0;
}

/* COMMIT {rev, manifest}: install the profile begun with that rev; its activation follows the response. */
static int on_commit(profile_core_t *c, m80_cbor_item_t body, m80_cbor_writer_t *w, const char **err_msg)
{
    uint8_t rev[PROFILE_REV_LEN];
    m80_cbor_item_t v;
    if (!get_bytes(body, "rev", rev, sizeof rev)) return bad(err_msg, "rev");
    if (!m80_cbor_map_get(body, "manifest", &v) || !profile_files_parse(v, &c->req)) return bad(err_msg, "manifest");
    if (!c->session_host) {
        *err_msg = "no host id";
        return M80_ERR_DENIED;
    }
    if (!c->begun || memcmp(c->want.rev, rev, PROFILE_REV_LEN) != 0) return bad(err_msg, "rev");
    c->want.nfiles = c->req.nfiles;
    memcpy(c->want.files, c->req.files, sizeof c->want.files);
    uint64_t t = 0;
    if (c->env.clock_valid && c->env.now_s && c->env.clock_valid(c->env.ctx)) t = c->env.now_s(c->env.ctx);
    const int code = profile_store_commit(&c->store, &c->want, t, &c->res);
    c->halt_at = 0; /* the test hook is one-shot */
    if (code) {
        *err_msg = c->res.msg; /* nothing changed; the staging and the BEGIN stay valid */
        return code;
    }
    c->begun = false;
    c->pending = PROFILE_PEND_SYNC;
    c->store_changed = true;
    empty_map(w);
    return 0;
}

/* FORGET {host_id}: any host's profile, the session's own included; neutral if it was the active one. */
static int on_forget(profile_core_t *c, m80_cbor_item_t body, m80_cbor_writer_t *w, const char **err_msg)
{
    uint8_t id[PROFILE_HOST_ID_LEN];
    if (!get_bytes(body, "host_id", id, sizeof id)) return bad(err_msg, "host_id");
    const int e = profile_store_forget(&c->store, id);
    if (e == FILES_E_NOENT) {
        *err_msg = "not cached";
        return M80_ERR_NOT_FOUND;
    }
    if (e) return io_err(e, err_msg);
    c->store_changed = true;
    if (c->active.has_host && memcmp(c->active.host_id, id, sizeof id) == 0) c->pending = PROFILE_PEND_NEUTRAL;
    empty_map(w);
    return 0;
}

static void write_list(m80_cbor_writer_t *w, const profile_info_t *p, int n, bool more)
{
    m80_cbor_map_begin(w);
    m80_cbor_put_text(w, "profiles");
    m80_cbor_array_begin(w);
    for (int i = 0; i < n; i++) {
        m80_cbor_map_begin(w);
        m80_cbor_kv_bytes(w, "host_id", p[i].host_id, PROFILE_HOST_ID_LEN);
        m80_cbor_kv_text(w, "name", p[i].name);
        m80_cbor_kv_bytes(w, "rev", p[i].rev, PROFILE_REV_LEN);
        m80_cbor_kv_uint(w, "bytes", p[i].bytes);
        m80_cbor_kv_uint(w, "last_used", p[i].last_used);
        m80_cbor_map_end(w);
    }
    m80_cbor_array_end(w);
    m80_cbor_kv_bool(w, "more", more);
    m80_cbor_map_end(w);
}

/* LIST: every cached profile, most recently used first (ties by host id), cut to the negotiated frame. */
static int on_list(profile_core_t *c, size_t max_payload, m80_cbor_writer_t *w, const char **err_msg)
{
    const int n = profile_store_scan(&c->store, c->scan, PROFILE_SCAN_MAX);
    if (n < 0) return io_err(n, err_msg);
    profile_info_t *p = c->scan;
    for (int i = 1; i < n; i++) { /* stable: the scan is by host id */
        profile_info_t x = p[i];
        int j = i;
        while (j > 0 && p[j - 1].last_used < x.last_used) {
            p[j] = p[j - 1];
            j--;
        }
        p[j] = x;
    }
    uint8_t *buf = w->buf;
    const size_t cap = w->cap < max_payload ? w->cap : max_payload;
    for (int k = n; k >= 0; k--) {
        m80_cbor_writer_init(w, buf, cap);
        write_list(w, p, k, k < n);
        if (m80_cbor_writer_finish(w) >= 0) return 0;
    }
    *err_msg = "reply too large";
    return M80_ERR_INTERNAL;
}

int profile_core_request(profile_core_t *c, uint16_t method, m80_cbor_item_t body, size_t max_payload,
                         m80_cbor_writer_t *w, const char **err_msg)
{
    *err_msg = NULL;
    switch (method) {
    case PROFILE_STATE:
    case PROFILE_BEGIN:
    case PROFILE_COMMIT:
    case PROFILE_FORGET:
    case PROFILE_LIST:
        break;
    default:
        return M80_ERR_UNKNOWN_METHOD; /* ACTIVE (4) is an EVT the device sends */
    }
    profile_core_tick(c); /* a pending activation first: the session's ACTIVE precedes any of its replies */
    if (!profile_store_present(&c->store)) {
        *err_msg = "no sd card";
        return M80_ERR_NOT_FOUND;
    }
    switch (method) {
    case PROFILE_STATE: return on_state(c, w, err_msg);
    case PROFILE_BEGIN: return on_begin(c, body, w, err_msg);
    case PROFILE_COMMIT: return on_commit(c, body, w, err_msg);
    case PROFILE_FORGET: return on_forget(c, body, w, err_msg);
    default: return on_list(c, max_payload, w, err_msg);
    }
}

/* ------------------------------------------------------------------------------------------------ dbg.profile */

static const char *status_name(profile_section_status_t s)
{
    switch (s) {
    case PROFILE_SECTION_NONE: return "none";
    case PROFILE_SECTION_ABSENT: return "absent";
    case PROFILE_SECTION_PRESENT: return "present";
    case PROFILE_SECTION_TOO_LARGE: return "too_large";
    default: return "unreadable";
    }
}

void profile_core_dbg(profile_core_t *c, m80_cbor_writer_t *w)
{
    static const char *const src[] = { "neutral", "cache", "sync" };
    profile_activation_t a;
    profile_core_active(c, &a);
    const int cached = profile_store_scan(&c->store, c->scan, PROFILE_SCAN_MAX);
    m80_cbor_map_begin(w);
    m80_cbor_put_text(w, "active");
    m80_cbor_map_begin(w);
    m80_cbor_put_text(w, "host_id");
    if (a.has_host) m80_cbor_put_bytes(w, a.host_id, PROFILE_HOST_ID_LEN);
    else m80_cbor_put_null(w);
    m80_cbor_put_text(w, "rev");
    if (a.has_host) m80_cbor_put_bytes(w, a.rev, PROFILE_REV_LEN);
    else m80_cbor_put_null(w);
    m80_cbor_kv_text(w, "source", src[a.source]);
    m80_cbor_kv_text(w, "name", a.name);
    m80_cbor_map_end(w);
    m80_cbor_kv_uint(w, "activations", c->activations);
    m80_cbor_put_text(w, "sections");
    m80_cbor_array_begin(w);
    for (int i = 0; i < c->ndbg; i++) {
        m80_cbor_map_begin(w);
        m80_cbor_kv_text(w, "name", c->dbg[i].name);
        m80_cbor_kv_text(w, "status", status_name(c->dbg[i].status));
        m80_cbor_kv_uint(w, "bytes", c->dbg[i].bytes);
        m80_cbor_map_end(w);
    }
    m80_cbor_array_end(w);
    m80_cbor_kv_uint(w, "cached", cached > 0 ? (uint64_t)cached : 0);
    m80_cbor_kv_bool(w, "incoming", profile_store_has_staging(&c->store));
    /* beyond the contract's keys (diagnostics of this implementation) */
    m80_cbor_kv_uint(w, "store_changes", c->store_changes);
    m80_cbor_kv_uint(w, "commit_steps", c->store.steps);
    m80_cbor_kv_uint(w, "commit_point", c->store.commit_point);
    if (c->env.stack_free) m80_cbor_kv_uint(w, "link_stack_free", c->env.stack_free(c->env.ctx)); /* GET: link task */
    m80_cbor_map_end(w);
}

int profile_core_dbg_set(profile_core_t *c, m80_cbor_item_t value, const char **err_msg)
{
    m80_cbor_item_t v;
    uint64_t k;
    if (m80_cbor_type(value) != M80_CBOR_MAP || !m80_cbor_map_get(value, "halt_at", &v) || !m80_cbor_get_uint(v, &k) ||
        k > 100000) {
        *err_msg = "halt_at";
        return M80_ERR_BAD_PAYLOAD;
    }
    if (!c->env.halt) {
        *err_msg = "not in this build";
        return M80_ERR_UNSUPPORTED;
    }
    c->halt_at = (uint32_t)k;
    return 0;
}

/* ------------------------------------------------------------------------------------------------ registrations */

static int profile_handler(void *ctx, const m80_msg_t *m, m80_reply_t *r)
{
    (void)ctx;
    if (m->kind != M80_KIND_REQ) return 0; /* no host EVTs on this channel */
    size_t max = M80_MAX_PAYLOAD;
    if (m->link && m->link->peer_max_frame > M80_MIN_FRAME) max = (size_t)m->link->peer_max_frame - M80_MIN_FRAME;
    return profile_core_request(profile_global(), m->method, m->body, max, &r->w, &r->err_msg);
}
M80_CHANNEL(profile, .chan = PROFILE_CHAN, .name = "profile", .handler = profile_handler, .cap = "profile");

static void profile_tick(m80_link_t *link, uint32_t now_ms)
{
    (void)link;
    (void)now_ms;
    profile_core_tick(profile_global());
}
M80_TICK(profile_tick, 1000, profile_tick);

static void profile_hello(m80_link_t *link, const struct m80_hello_req *req)
{
    (void)link;
    profile_core_hello(profile_global(), req->has_host_id, req->host_id);
}
M80_ON_HELLO(profile_hello, 1000, profile_hello);

static int get_dbg(void *ctx, const m80_msg_t *m, m80_reply_t *r)
{
    (void)ctx;
    (void)m;
    profile_core_dbg(profile_global(), &r->w);
    return 0;
}

static int set_dbg(void *ctx, const m80_msg_t *m, m80_cbor_item_t value, m80_reply_t *r)
{
    (void)ctx;
    (void)m;
    return profile_core_dbg_set(profile_global(), value, &r->err_msg);
}
M80_SETTING(profile_dbg, .key = "dbg.profile", .get = get_dbg, .set = set_dbg);
