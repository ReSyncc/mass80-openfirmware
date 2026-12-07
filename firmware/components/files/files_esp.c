/*
 * Channel 2 (files) on the device: registration, the worker task, and deferred replies (files_core.h).
 *
 * SD card I/O never runs on the link task: the channel handler only copies a request into one of FILES_SLOTS
 * buffers, queues it and returns M80_REPLY_DEFERRED; the worker task runs the core and sends the reply with
 * m80_link_reply(). A slow card therefore delays files replies only -- the link keeps answering PING/INFO/STATS and
 * the UI (LVGL task) is never involved. Memory is fixed at boot: the slots, one reply buffer, one I/O buffer, the
 * core's state and at most two open FatFs files (an upload and the READ cache).
 *
 * Retries: deferred replies bypass the link's duplicate cache, so the handler recognises a retried REQ (same seq,
 * method and payload) itself -- still queued or running: nothing is sent (the reply is on its way); completed in the
 * last 10 s: the remembered reply is sent again (files_dup_*). A HELLO starts a new generation: queued requests of
 * the old session are dropped unanswered, the remembered replies are forgotten, and the worker discards the upload
 * in progress before it touches any request of the new session.
 */
#include <string.h>
#include "files_backend.h"
#include "files_core.h"
#include "m80_reg.h"
#include "esp_heap_caps.h"
#include "esp_log.h"
#include "esp_random.h"
#include "esp_timer.h"
#include "freertos/FreeRTOS.h"
#include "freertos/queue.h"
#include "freertos/semphr.h"
#include "freertos/task.h"

static const char *TAG = "files";

#define FILES_SLOTS 3           /* requests queued or running at once; more are answered ERR 3 */
#define WORKER_STACK 6144
#define WORKER_PRIO 3           /* below the LVGL task (4) and the link task (5) */
#define WORKER_IDLE_MS 500      /* tick period while no request arrives (idle upload expiry) */
#define WAKE (-1)               /* queue item: no request, just look at the generation now */

typedef struct {
    bool used;
    uint32_t gen;
    uint16_t seq, method;
    files_reqkey_t key;
    size_t plen;
    uint8_t *payload;           /* M80_MAX_PAYLOAD bytes */
} slot_t;

typedef struct {
    uint32_t requests, replayed, retries_waiting, busy, dropped;
    bool xfer;
    uint32_t xfer_id;
    uint64_t xfer_written, xfer_size;
} stats_t;

static struct {
    m80_link_t *link;
    SemaphoreHandle_t mu;       /* slots[].used/gen/key, dup, gen, stats */
    QueueHandle_t q;
    slot_t slots[FILES_SLOTS];
    files_dup_t dup;
    uint32_t gen;               /* HELLOs so far */
    files_core_t *core;         /* worker only */
    uint8_t *reply;             /* worker only */
    stats_t st;
} S;

static uint32_t now_ms(void) { return (uint32_t)(esp_timer_get_time() / 1000); }
static void lock(void) { xSemaphoreTake(S.mu, portMAX_DELAY); }
static void unlock(void) { xSemaphoreGive(S.mu); }

/* ------------------------------------------------------------------------------------------------ link task */

static int files_handler(void *ctx, const m80_msg_t *m, m80_reply_t *r)
{
    (void)ctx;
    if (m->kind != M80_KIND_REQ) return 0; /* no events on this channel */
    if (m->method < FILES_STAT || m->method > FILES_RENAME) return M80_ERR_UNKNOWN_METHOD;
    if (!S.q) {
        r->err_msg = "files service not running";
        return M80_ERR_INTERNAL;
    }
    const files_reqkey_t k = files_reqkey(m->seq, m->method, m->payload, m->plen);
    uint8_t again[FILES_DUP_MAX_REPLY];
    size_t again_n = 0;
    int again_kind = -1, slot = -1;
    bool running = false;
    lock();
    for (int i = 0; i < FILES_SLOTS; i++)
        if (S.slots[i].used && S.slots[i].gen == S.gen && files_reqkey_eq(&S.slots[i].key, &k)) running = true;
    const files_dup_entry_t *d = running ? NULL : files_dup_find(&S.dup, &k, now_ms());
    if (running) {
        S.st.retries_waiting++;
    } else if (d) {
        memcpy(again, d->p, d->n);
        again_n = d->n;
        again_kind = d->kind;
        S.st.replayed++;
    } else {
        for (int i = 0; i < FILES_SLOTS && slot < 0; i++)
            if (!S.slots[i].used) slot = i;
        if (slot >= 0) {
            slot_t *s = &S.slots[slot];
            s->used = true;
            s->gen = S.gen;
            s->seq = m->seq;
            s->method = m->method;
            s->key = k;
            s->plen = m->plen;
            if (m->plen) memcpy(s->payload, m->payload, m->plen);
            S.st.requests++;
        } else {
            S.st.busy++;
        }
    }
    unlock();
    if (running) return M80_REPLY_DEFERRED; /* a retry of a request still in progress: its reply is coming */
    if (again_kind >= 0) {
        m80_link_reply(m->link, m->chan, m->seq, m->method, (uint8_t)again_kind, again, again_n);
        return M80_REPLY_DEFERRED;
    }
    if (slot < 0) {
        r->err_msg = "busy: too many requests in progress";
        return M80_ERR_BUSY;
    }
    xQueueSend(S.q, &slot, 0); /* room for every slot plus wake-ups: never blocks */
    return M80_REPLY_DEFERRED;
}

static void files_on_hello(m80_link_t *link, const struct m80_hello_req *req)
{
    (void)link;
    (void)req;
    if (!S.q) return;
    lock();
    S.gen++;
    files_dup_clear(&S.dup);
    unlock();
    const int wake = WAKE;
    xQueueSend(S.q, &wake, 0); /* discard the upload now rather than at the next request */
}

/* ------------------------------------------------------------------------------------------------ worker */

static void process(int i, uint32_t gen, uint32_t now)
{
    slot_t *s = &S.slots[i];
    if (s->gen != gen) { /* queued before a HELLO: that session is over */
        lock();
        s->used = false;
        S.st.dropped++;
        unlock();
        return;
    }
    m80_cbor_item_t body = { NULL, 0 };
    if (s->plen && !m80_cbor_parse(s->payload, s->plen, &body)) body.p = NULL; /* the dispatcher checked it */
    size_t max_payload = (size_t)S.link->peer_max_frame - M80_MIN_FRAME;
    m80_cbor_writer_t w;
    m80_cbor_writer_init(&w, S.reply, max_payload);
    files_result_t res;
    files_core_request(S.core, s->method, body, now, max_payload, &w, &res);
    int n = 0;
    uint8_t kind = M80_KIND_RSP;
    if (res.code == 0) {
        n = m80_cbor_writer_finish(&w);
        if (n < 0) {
            res.code = M80_ERR_INTERNAL;
            res.msg = "reply too large";
            res.has_next = false;
        }
    }
    if (res.code) {
        kind = M80_KIND_ERR;
        n = files_err_payload(S.reply, M80_MAX_PAYLOAD, &res);
    }
    if (n >= 0) m80_link_reply(S.link, M80_CH_FILES, s->seq, s->method, kind, S.reply, (size_t)n);
    lock();
    if (n >= 0 && s->gen == S.gen) files_dup_store(&S.dup, &s->key, kind, S.reply, (size_t)n, now);
    s->used = false;
    unlock();
}

static void publish_state(void)
{
    const files_core_t *c = S.core;
    lock();
    S.st.xfer = c->x.active;
    S.st.xfer_id = c->x.active ? c->x.id : 0;
    S.st.xfer_written = c->x.active ? c->x.written : 0;
    S.st.xfer_size = c->x.active ? c->x.size : 0;
    unlock();
}

static void worker(void *arg)
{
    (void)arg;
    files_fatfs_init();
    files_core_boot(S.core); /* leftovers of an upload interrupted by a reset or power loss */
    lock();
    uint32_t gen_seen = S.gen;
    unlock();
    for (;;) {
        int i = WAKE;
        BaseType_t got = xQueueReceive(S.q, &i, pdMS_TO_TICKS(WORKER_IDLE_MS));
        lock();
        uint32_t gen = S.gen;
        unlock();
        if (gen != gen_seen) { /* a new host session: its requests must not see the old upload */
            if (S.core->x.active) ESP_LOGI(TAG, "upload %lu discarded (new host session)", (unsigned long)S.core->x.id);
            files_core_discard(S.core);
            gen_seen = gen;
        }
        uint32_t now = now_ms();
        bool was_active = S.core->x.active;
        files_core_tick(S.core, now);
        if (was_active && !S.core->x.active) ESP_LOGI(TAG, "idle upload discarded");
        if (got == pdTRUE && i != WAKE) process(i, gen, now);
        publish_state();
    }
}

static void files_start(m80_link_t *link)
{
    S.link = link;
    S.mu = xSemaphoreCreateMutex();
    QueueHandle_t q = xQueueCreate(FILES_SLOTS + 4, sizeof(int));
    const uint32_t ext = MALLOC_CAP_SPIRAM | MALLOC_CAP_8BIT;
    bool ok = S.mu && q;
    for (int i = 0; ok && i < FILES_SLOTS; i++) {
        S.slots[i].payload = heap_caps_malloc(M80_MAX_PAYLOAD, ext);
        ok = S.slots[i].payload != NULL;
    }
    S.reply = ok ? heap_caps_malloc(M80_MAX_PAYLOAD, ext) : NULL;
    S.core = S.reply ? heap_caps_calloc(1, sizeof(files_core_t), ext) : NULL;
    /* chunk data goes from here to the SD driver's DMA: internal, cache-line aligned */
    uint8_t *io = S.core ? heap_caps_malloc(FILES_IO_MIN, MALLOC_CAP_DMA | MALLOC_CAP_INTERNAL |
                                                           MALLOC_CAP_CACHE_ALIGNED) : NULL;
    if (!io) {
        ESP_LOGE(TAG, "out of memory: files channel disabled");
        return; /* S.q stays NULL: every request is answered ERR 7 */
    }
    const files_env_t env = {
        .fs = files_fatfs(), .hash = files_sha256(), .io = io, .io_len = FILES_IO_MIN,
        .first_xfer = 1 + (esp_random() & 0xFFFF), /* not 1 after every boot: stale ids from a host rarely match */
    };
    files_core_init(S.core, &env);
    S.q = q; /* before the worker runs; the link task (the only producer) has not started yet */
    if (xTaskCreate(worker, "files", WORKER_STACK, NULL, WORKER_PRIO, NULL) != pdPASS) {
        ESP_LOGE(TAG, "no worker task: files channel disabled");
        S.q = NULL;
    }
}

/* GET dbg.files: worker counters and the upload in progress (tests, diagnostics). */
static int get_dbg_files(void *ctx, const m80_msg_t *m, m80_reply_t *r)
{
    (void)ctx;
    (void)m;
    if (!S.mu) return M80_ERR_INTERNAL;
    lock();
    stats_t st = S.st;
    unlock();
    m80_cbor_map_begin(&r->w);
    m80_cbor_kv_uint(&r->w, "requests", st.requests);
    m80_cbor_kv_uint(&r->w, "replayed", st.replayed);
    m80_cbor_kv_uint(&r->w, "retries_waiting", st.retries_waiting);
    m80_cbor_kv_uint(&r->w, "busy", st.busy);
    m80_cbor_kv_uint(&r->w, "dropped", st.dropped);
    m80_cbor_put_text(&r->w, "xfer");
    if (st.xfer) {
        m80_cbor_map_begin(&r->w);
        m80_cbor_kv_uint(&r->w, "id", st.xfer_id);
        m80_cbor_kv_uint(&r->w, "written", st.xfer_written);
        m80_cbor_kv_uint(&r->w, "size", st.xfer_size);
        m80_cbor_map_end(&r->w);
    } else {
        m80_cbor_put_null(&r->w);
    }
    m80_cbor_map_end(&r->w);
    return 0;
}

M80_CHANNEL(files, .chan = M80_CH_FILES, .name = "files", .handler = files_handler, .cap = "files");
M80_INIT(files_init, M80_PHASE_LINK, 100, files_start);
M80_ON_HELLO(files_hello, 100, files_on_hello);
M80_SETTING(files_dbg, .key = "dbg.files", .get = get_dbg_files);
