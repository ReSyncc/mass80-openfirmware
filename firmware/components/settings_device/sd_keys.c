/*
 * The reports seam (include/settings_device.h) and its delivery core (sd_internal.h): the SD_KEY registry, one
 * pending slot per key, CHANGED requests (control method 8) with last-write-wins, the retry schedule, the answers'
 * effects, and the HELLO rules -- docs/contracts/settings-device/README.md "Reporting a change (device)" and
 * channel.md. Portable C (no ESP-IDF): the platform is sd_ops_t (sd_link.c on the device, fakes in the host tests).
 *
 * Threads: sd_changed / sd_pending / sd_attached from any task; tick, answers and HELLO on the link task. The slot
 * table is guarded by ops->lock in short sections that call nothing; encode and outcome callbacks, the platform's
 * linked / host_id / now_ms / send / toast run outside it. A slot holds no value: every send asks the key's encode
 * for the current one, and a change while a request is in flight bumps the slot's generation, so the answer to the
 * older value is ignored and the newer value goes out at once.
 */
#include <stdio.h>
#include <string.h>
#include "m80_cbor.h"
#include "m80_frame.h"
#include "sd_internal.h"
#include "settings_device.h"

/* ------------------------------------------------------------------------------------------------ conflicts */
#define SD_MAX_CONFLICTS 8
static struct {
    const char *what, *name, *kept, *ignored;
} s_conf[SD_MAX_CONFLICTS];
static size_t s_nconf, s_conf_lost;

void sd_conflict_note(const char *what, const char *name, const char *kept_id, const char *ignored_id)
{
    if (s_nconf < SD_MAX_CONFLICTS) {
        s_conf[s_nconf].what = what;
        s_conf[s_nconf].name = name;
        s_conf[s_nconf].kept = kept_id;
        s_conf[s_nconf].ignored = ignored_id;
        s_nconf++;
    } else {
        s_conf_lost++;
    }
}

size_t sd_conflicts(void (*fn)(void *ctx, const char *msg), void *ctx)
{
    char msg[160];
    for (size_t i = 0; i < s_nconf; i++) {
        const char *what = s_conf[i].what ? s_conf[i].what : "?";
        const char *name = s_conf[i].name ? s_conf[i].name : "";
        const char *ign = s_conf[i].ignored ? s_conf[i].ignored : "?";
        if (s_conf[i].kept)
            snprintf(msg, sizeof msg, "settings_device: %s \"%s\" registered by %s and %s; %s ignored", what, name,
                     s_conf[i].kept, ign, ign);
        else if (strcmp(what, "key") == 0 && !sd_key_valid(s_conf[i].name))
            snprintf(msg, sizeof msg, "settings_device: key \"%s\" of %s is not a valid wire key; ignored", name, ign);
        else
            snprintf(msg, sizeof msg, "settings_device: %s \"%s\" of %s ignored: registry full", what, name, ign);
        if (fn) fn(ctx, msg);
    }
    if (s_conf_lost && fn) {
        snprintf(msg, sizeof msg, "settings_device: %u more refused registrations", (unsigned)s_conf_lost);
        fn(ctx, msg);
    }
    return s_nconf + s_conf_lost;
}

/* ------------------------------------------------------------------------------------------------ ranking */
static int cmp_str(const char *a, const char *b) { return strcmp(a ? a : "", b ? b : ""); }

int sd_rank_cmp(int page_a, int order_a, const char *id_a, int page_b, int order_b, const char *id_b)
{
    if (page_a != page_b) return page_a < page_b ? -1 : 1;
    if (order_a != order_b) return order_a < order_b ? -1 : 1;
    return cmp_str(id_a, id_b);
}

bool sd_ranks_insert(sd_ranks_t *l, void *item, int page, int order, const char *id)
{
    for (size_t i = 0; i < l->n; i++)
        if (cmp_str(l->v[i].id, id) == 0) { /* a second registration of the id: reported and ignored */
            sd_conflict_note(l->what, id, l->v[i].id, id);
            return false;
        }
    if (l->n >= l->cap) {
        sd_conflict_note(l->what, id, NULL, id);
        return false;
    }
    size_t at = 0;
    while (at < l->n && sd_rank_cmp(l->v[at].page, l->v[at].order, l->v[at].id, page, order, id) < 0) at++;
    memmove(&l->v[at + 1], &l->v[at], (l->n - at) * sizeof l->v[0]);
    l->v[at] = (sd_rank_t){.item = item, .page = page, .order = order, .id = id};
    l->n++;
    return true;
}

/* ------------------------------------------------------------------------------------------------ key registry */
static sd_key_t *s_keys[SD_MAX_KEYS]; /* sorted by wire key; filled by constructors before app_main */
static size_t s_nkeys;

bool sd_key_valid(const char *key)
{
    if (!key || !(key[0] >= 'a' && key[0] <= 'z')) return false;
    size_t n = 1;
    for (; key[n]; n++) {
        char c = key[n];
        if (n >= SD_KEY_WIRE_MAX || !((c >= 'a' && c <= 'z') || (c >= '0' && c <= '9') || c == '_' || c == '.'))
            return false;
    }
    return true;
}

static int key_index(const char *key)
{
    if (!key) return -1;
    for (size_t i = 0; i < s_nkeys; i++)
        if (strcmp(s_keys[i]->key, key) == 0) return (int)i;
    return -1;
}

void sd_key_register(sd_key_t *k)
{
    if (!k) return;
    if (!sd_key_valid(k->key)) {
        sd_conflict_note("key", k->key, NULL, k->id);
        return;
    }
    int dup = key_index(k->key);
    if (dup >= 0) { /* a second registration of the key: reported and ignored */
        sd_conflict_note("key", k->key, s_keys[dup]->id, k->id);
        return;
    }
    if (s_nkeys >= SD_MAX_KEYS) {
        sd_conflict_note("key", k->key, NULL, k->id);
        return;
    }
    size_t at = 0;
    while (at < s_nkeys && strcmp(s_keys[at]->key, k->key) < 0) at++;
    memmove(&s_keys[at + 1], &s_keys[at], (s_nkeys - at) * sizeof s_keys[0]);
    s_keys[at] = k;
    s_nkeys++;
    for (size_t i = 0; i < s_nkeys; i++) s_keys[i]->next = i + 1 < s_nkeys ? s_keys[i + 1] : NULL;
}

const sd_key_t *sd_key_find(const char *key)
{
    int i = key_index(key);
    return i < 0 ? NULL : s_keys[i];
}

const sd_key_t *sd_key_at(size_t i) { return i < s_nkeys ? s_keys[i] : NULL; }
size_t sd_key_count(void) { return s_nkeys; }

/* ------------------------------------------------------------------------------------------------ slots */
typedef struct {
    bool pending;                 /* changed while attached; not answered yet (sent or not) */
    uint32_t gen;                 /* bumped by every sd_changed */
    bool has_host;                /* the session's host_id when the change was made */
    uint8_t host[SD_HOST_ID_LEN];
    bool inflight;                /* a CHANGED is waiting for its answer */
    uint32_t inflight_gen;        /* gen when that request's value was encoded */
    uint32_t token;               /* that request's token (sd_core_answer) */
    uint32_t sent_at;
    uint32_t next_at;             /* the next attempt is due from here */
    unsigned fails;               /* failed attempts in a row (retry schedule) */
} slot_t;

static slot_t s_slot[SD_MAX_KEYS];   /* parallel to s_keys (all empty while constructors still insert) */
static const sd_ops_t *s_ops;
static bool s_refused;               /* this session's service answered ERR 1: not attached until a HELLO */
static uint32_t s_sent;
static uint32_t s_token;

static void lock(void)
{
    if (s_ops && s_ops->lock) s_ops->lock(s_ops->ctx);
}

static void unlock(void)
{
    if (s_ops && s_ops->unlock) s_ops->unlock(s_ops->ctx);
}

static bool due(uint32_t now, uint32_t at) { return (int32_t)(now - at) >= 0; }

uint32_t sd_retry_delay_ms(unsigned failures)
{
    switch (failures) {
    case 0: return 0;
    case 1: return 5000;
    case 2: return 10000;
    case 3: return 20000;
    default: return 60000;
    }
}

/* An attempt made for generation `gen` failed (ERR 3, another code, no answer, not sent): the next one follows the
 * schedule -- unless the key changed since, which already restarted the schedule (sd_changed). Lock held. */
static void attempt_failed(slot_t *s, uint32_t gen, uint32_t now)
{
    if (s->gen != gen) return;
    s->fails++;
    s->next_at = now + sd_retry_delay_ms(s->fails);
}

void sd_core_set_ops(const sd_ops_t *ops) { s_ops = ops; }
const sd_ops_t *sd_core_ops(void) { return s_ops; }

void sd_core_reset(void)
{
    lock();
    memset(s_slot, 0, sizeof s_slot);
    s_refused = false;
    s_sent = 0;
    unlock();
}

bool sd_attached(void)
{
    const sd_ops_t *o = s_ops;
    if (!o || !o->linked || !o->linked(o->ctx)) return false;
    lock();
    bool r = !s_refused;
    unlock();
    return r;
}

bool sd_changed(const char *key)
{
    const sd_ops_t *o = s_ops;
    int i = key_index(key);
    if (!o || i < 0 || !o->linked || !o->linked(o->ctx)) return false;
    uint8_t host[SD_HOST_ID_LEN];
    bool has = o->host_id && o->host_id(o->ctx, host);
    uint32_t now = o->now_ms(o->ctx);
    lock();
    bool attached = !s_refused;
    if (attached) {
        slot_t *s = &s_slot[i];
        s->pending = true;
        s->gen++;
        s->has_host = has;
        if (has) memcpy(s->host, host, sizeof s->host);
        s->fails = 0;      /* a new change restarts the schedule */
        s->next_at = now;  /* due at the next tick (after the in-flight answer, if one is out) */
    }
    unlock();
    return attached;
}

bool sd_pending(const char *key)
{
    int i = key_index(key);
    if (i < 0) return false;
    lock();
    bool p = s_slot[i].pending;
    unlock();
    return p;
}

uint32_t sd_core_sent(void)
{
    lock();
    uint32_t n = s_sent;
    unlock();
    return n;
}

size_t sd_core_pending_keys(const char **out, size_t max)
{
    size_t n = 0;
    lock();
    for (size_t i = 0; i < s_nkeys && n < max; i++)
        if (s_slot[i].pending) out[n++] = s_keys[i]->key;
    unlock();
    return n;
}

/* ------------------------------------------------------------------------------------------------ outcomes */
static void outcome(size_t i, sd_outcome_t o, const char *reason)
{
    const sd_key_t *k = s_keys[i];
    if (o == SD_OUTCOME_REJECTED && k->label && s_ops && s_ops->toast) {
        char text[96];
        snprintf(text, sizeof text, "%s failed: %s", k->label, reason);
        s_ops->toast(s_ops->ctx, text);
    }
    if (k->outcome) k->outcome(k->ctx, o, o == SD_OUTCOME_REJECTED ? reason : NULL);
}

static void drop_all(uint32_t mask)
{
    for (size_t i = 0; i < s_nkeys; i++)
        if (mask & (1u << i)) outcome(i, SD_OUTCOME_DROPPED, NULL);
}

/* ------------------------------------------------------------------------------------------------ sending */
/* Encode key i's current value and send it (link task, lock not held). gen: the slot's generation before encoding. */
static void send_slot(size_t i, uint32_t gen, uint32_t now)
{
    const sd_ops_t *o = s_ops;
    const sd_key_t *k = s_keys[i];
    slot_t *s = &s_slot[i];
    uint8_t vbuf[SD_VALUE_MAX + 1];
    m80_cbor_writer_t vw;
    m80_cbor_writer_init(&vw, vbuf, sizeof vbuf);
    if (!k->encode || !k->encode(k->ctx, &vw)) { /* nothing to report any more: the slot is cleared quietly */
        lock();
        if (s->gen == gen) s->pending = false;
        unlock();
        return;
    }
    int vn = m80_cbor_writer_finish(&vw);
    uint8_t pbuf[SD_VALUE_MAX + 2 * SD_KEY_WIRE_MAX];
    int pn = -1;
    if (vn > 0 && vn <= SD_VALUE_MAX && m80_cbor_check(vbuf, (size_t)vn, true) == vn) {
        m80_cbor_writer_t w;
        m80_cbor_writer_init(&w, pbuf, sizeof pbuf);
        m80_cbor_map_begin(&w);
        m80_cbor_kv_text(&w, "key", k->key);
        m80_cbor_put_text(&w, "value");
        m80_cbor_put_raw(&w, vbuf, (size_t)vn);
        m80_cbor_map_end(&w);
        pn = m80_cbor_writer_finish(&w);
    }
    if (pn <= 0) { /* not one item of at most 256 bytes: the service would answer ERR 2 "value" -- a refusal */
        lock();
        bool mine = s->gen == gen;
        if (mine) s->pending = false;
        unlock();
        if (mine) outcome(i, SD_OUTCOME_REJECTED, SD_NOT_ACCEPTED);
        return;
    }
    lock();
    if (++s_token == 0) s_token = 1;
    uint32_t token = s_token;
    unlock();
    int r = o->send(o->ctx, pbuf, (size_t)pn, token);
    lock();
    if (r >= 0) {
        s->inflight = true;
        s->inflight_gen = gen;
        s->token = token;
        s->sent_at = now;
        s_sent++;
    } else {
        attempt_failed(s, gen, now); /* the link did not take it: retried like ERR 3 */
    }
    unlock();
}

void sd_core_tick(void)
{
    const sd_ops_t *o = s_ops;
    if (!o) return;
    const uint32_t now = o->now_ms(o->ctx);
    const bool linked = o->linked(o->ctx);
    for (size_t i = 0; i < s_nkeys; i++) {
        slot_t *s = &s_slot[i];
        lock();
        if (s->inflight && due(now, s->sent_at + SD_ANSWER_TIMEOUT_MS)) {
            s->inflight = false; /* no answer in 10 s: retried like ERR 3 (a late answer is ignored) */
            attempt_failed(s, s->inflight_gen, now);
        }
        const bool go = linked && !s_refused && s->pending && !s->inflight && due(now, s->next_at);
        const uint32_t gen = s->gen;
        unlock();
        if (go) send_slot(i, gen, now);
    }
}

/* ------------------------------------------------------------------------------------------------ answers */
typedef enum { A_OK, A_REJECTED, A_DROPPED, A_REFUSED, A_RETRY } answer_t;

/* Cut a reason to SD_REASON_MAX bytes at a UTF-8 character boundary. */
static void copy_reason(char *dst, const char *s, size_t n)
{
    if (n > SD_REASON_MAX) {
        n = SD_REASON_MAX;
        while (n > 0 && ((unsigned char)s[n] & 0xC0) == 0x80) n--; /* s[n] continues a character: drop it */
    }
    memcpy(dst, s, n);
    dst[n] = 0;
}

static answer_t classify(int kind, const uint8_t *payload, size_t plen, char reason[SD_REASON_MAX + 1])
{
    m80_cbor_item_t body, v;
    strcpy(reason, SD_NOT_ACCEPTED);
    if (kind != M80_KIND_RSP && kind != M80_KIND_ERR) return A_RETRY; /* no answer within 10 s */
    if (!payload || !plen || !m80_cbor_parse(payload, plen, &body) || m80_cbor_type(body) != M80_CBOR_MAP)
        return A_RETRY;
    if (kind == M80_KIND_RSP) {
        bool ok;
        if (!m80_cbor_map_get(body, "ok", &v) || !m80_cbor_get_bool(v, &ok)) return A_RETRY;
        if (ok) return A_OK;
        const char *s;
        size_t n;
        if (m80_cbor_map_get(body, "reason", &v) && m80_cbor_get_text(v, &s, &n) && n > 0) copy_reason(reason, s, n);
        return A_REJECTED;
    }
    uint64_t code;
    if (!m80_cbor_map_get(body, "code", &v) || !m80_cbor_get_uint(v, &code)) return A_RETRY;
    switch (code) {
    case M80_ERR_UNKNOWN_METHOD: return A_REFUSED;   /* an old service: stop until the next HELLO */
    case M80_ERR_BAD_PAYLOAD: return A_REJECTED;     /* treated as a refusal, reason "not accepted" */
    case M80_ERR_NOT_FOUND: return A_DROPPED;        /* nobody owns the key: keep the local value */
    default: return A_RETRY;                         /* ERR 3 busy, any other code */
    }
}

void sd_core_answer(uint32_t token, int kind, const uint8_t *payload, size_t plen)
{
    const sd_ops_t *o = s_ops;
    if (!o || !token) return;
    const uint32_t now = o->now_ms(o->ctx);
    char reason[SD_REASON_MAX + 1];
    const answer_t a = classify(kind, payload, plen, reason);
    int idx = -1;
    uint32_t drop = 0;
    lock();
    for (size_t i = 0; i < s_nkeys; i++)
        if (s_slot[i].inflight && s_slot[i].token == token) idx = (int)i;
    if (idx < 0) { /* abandoned at a HELLO, timed out, or cleared by ERR 1: ignored */
        unlock();
        return;
    }
    slot_t *s = &s_slot[idx];
    s->inflight = false;
    if (s->gen != s->inflight_gen) { /* changed again since: ignore the answer, the newer value goes out at once */
        s->next_at = now;
        unlock();
        return;
    }
    switch (a) {
    case A_OK:
    case A_REJECTED:
    case A_DROPPED: s->pending = false; break;
    case A_REFUSED:
        s_refused = true;
        for (size_t i = 0; i < s_nkeys; i++) {
            if (s_slot[i].pending) drop |= 1u << i;
            s_slot[i].pending = false;
            s_slot[i].inflight = false;
        }
        break;
    case A_RETRY: attempt_failed(s, s->inflight_gen, now); break;
    }
    unlock();
    switch (a) {
    case A_OK: outcome((size_t)idx, SD_OUTCOME_OK, NULL); break;
    case A_REJECTED: outcome((size_t)idx, SD_OUTCOME_REJECTED, reason); break;
    case A_DROPPED: outcome((size_t)idx, SD_OUTCOME_DROPPED, NULL); break;
    case A_REFUSED: drop_all(drop); break;
    case A_RETRY: break;
    }
}

/* ------------------------------------------------------------------------------------------------ HELLO */
void sd_core_hello(const uint8_t *host_id)
{
    const sd_ops_t *o = s_ops;
    if (!o) return;
    const uint32_t now = o->now_ms(o->ctx);
    uint32_t drop = 0;
    lock();
    s_refused = false; /* a new session: its service may accept reports */
    for (size_t i = 0; i < s_nkeys; i++) {
        slot_t *s = &s_slot[i];
        s->inflight = false; /* abandoned: a later answer is ignored, the slot counts as not sent */
        if (!s->pending) continue;
        if (host_id && s->has_host && memcmp(s->host, host_id, SD_HOST_ID_LEN) == 0) {
            s->fails = 0;
            s->next_at = now; /* the same computer: sent in the first tick after the HELLO response */
        } else {
            s->pending = false; /* a change meant for one computer never goes to another */
            drop |= 1u << i;
        }
    }
    unlock();
    drop_all(drop); /* (consumers must not send frames from here: the HELLO response is not out yet) */
}
