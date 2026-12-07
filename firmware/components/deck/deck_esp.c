/*
 * deck on the device (docs/contracts/deck/README.md "The Deck screen (firmware)", "Seams this contract uses"): the
 * core's ops -- its lock, INPUT and PAGE on channel 5 through the sender task, toasts (sd_toast), PSRAM -- the card
 * (DECK_CARD: icons, the clean-up, dbg.deck_act), the deck worker task, and the registrations: the profile section
 * "deck" (PROFILE_SECTION: on_activate decodes the layout, on_store_changed starts the icon clean-up), channel 5 with
 * the HELLO capability "deck", the link tick (the link counts as attached or not; a PAGE owed; the clean-up's removal
 * steps), dbg.deck, the test hook dbg.deck_act and dbg.deck_io (diagnostics of this implementation).
 *
 * Tasks:
 *  - the boot activation (neutral) on the main task before the UI exists; every other activation, the clean-up's start
 *    and its removal steps, channel 5, the tick, dbg.deck, dbg.deck_act and dbg.deck_io on the link task;
 *  - the screen (deck_screen.c) on the LVGL task: it never touches the card and never waits for the link;
 *  - "deck_tx" (priority 5, as the link task): sends the INPUT and PAGE the core queued (send_input / send_page only
 *    queue). The link's write may wait for the transport (USB: up to CONFIG_M80_LINK_USB_TX_TIMEOUT_MS when the host
 *    keeps the port open and stops reading) -- here, holding no deck lock and not the LVGL lock;
 *  - "deck_io" (priority 2: below the files worker 3, the LVGL task 4 and the link task 5, beside imaging's loader):
 *    icon loads for the page first, then the clean-up's reading, one bounded step at a time.
 * Locks, all leaves: the core's mutex (nothing called with it held takes another deck lock or blocks), the clean-up's
 * and the icon hand-off's (bookkeeping only, never card I/O).
 */
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>
#include "appstate.h"
#include "board_pins.h"
#include "deck_esp.h"
#include "esp_heap_caps.h"
#include "esp_log.h"
#include "esp_timer.h"
#include "freertos/FreeRTOS.h"
#include "freertos/queue.h"
#include "freertos/semphr.h"
#include "freertos/task.h"
#include "m80_reg.h"
#include "profile.h"
#include "sd_rows.h"

static const char *TAG = "deck";

#define CARD_PATH_MAX 448
#define READ_CHUNK (32 * 1024) /* per read() call: FatFs reads whole sectors in place and frees the volume between them */
#define BUF_ALIGN 128          /* >= the PSRAM cache line: the card's DMA writes whole sectors straight into the buffer */

/* Stacks, from the most each used in the emulator under tests/test_m80fw_deck_hardening.py (dbg.deck_io "stack_free"),
 * sized to at least one and a half times that and 1 KiB spare:
 *  deck_tx  used 1,828 bytes (a send over UART or USB and its log line)          -> 3,072 (1,244 spare)
 *  deck_io  used 3,380 bytes (the clean-up of 16 worst-case profiles; icon loads 2,500), plus up to ~1.3 KiB the
 *           tests do not reach (the clean-up's descent into stray directories nested in /cache/icons/<hh>/, three
 *           levels of 400-byte paths)                                            -> 6,144 (2,764 spare as measured) */
#define TX_STACK 3072
#define TX_PRIO 5
#define TX_DEPTH 16            /* INPUT / PAGE waiting for the sender (a stalled USB link makes it wait once, up to
                                  CONFIG_M80_LINK_USB_TX_TIMEOUT_MS, then drops at once until the host reads again) */
#define TX_PAYLOAD 128         /* the largest INPUT (two 32-byte ids, "cancel", two uint32) is 110 bytes */
#define IO_STACK 6144
#define IO_PRIO 2

uint32_t deck_now_ms(void) { return (uint32_t)(esp_timer_get_time() / 1000); }

/* ------------------------------------------------------------------------------------------------ memory */

static void *ps_alloc(size_t n)
{
    void *p = heap_caps_malloc(n, MALLOC_CAP_SPIRAM | MALLOC_CAP_8BIT);
    return p ? p : malloc(n);
}

static void ps_free(void *p) { free(p); } /* (heap_caps_malloc memory is freed by free()) */

/* File buffers: whole icon files and sections, aligned for the card's DMA; PSRAM only (an icon that does not fit
 * counts as missing rather than eat internal RAM). */
static void *file_alloc(size_t n) { return heap_caps_aligned_alloc(BUF_ALIGN, n ? n : 1, MALLOC_CAP_SPIRAM); }
static void file_free(void *p) { heap_caps_free(p); }

/* ------------------------------------------------------------------------------------------------ the sender */
/* send_input / send_page are called with the core's lock held, on the LVGL task (touches) or the link task (host PAGE,
 * an activation, the link coming back): they only put the encoded payload into one of TX_DEPTH slots (PSRAM) and pass
 * its index to deck_tx, which sends it. Two queues of indices (free, full): nothing but an index is copied under the
 * lock, and the internal RAM used is two tiny queues. */

typedef struct {
    uint8_t method;
    uint8_t ev;
    uint16_t len;
    uint32_t press;
    char id[DECK_ID_MAX + 1];  /* the button (INPUT) or the page (PAGE), for the log */
    uint8_t buf[TX_PAYLOAD];
} tx_msg_t;

static tx_msg_t *s_tx;
static QueueHandle_t s_tx_free, s_tx_full;
static TaskHandle_t s_tx_task;
static volatile uint32_t s_tx_queued, s_tx_sent, s_tx_errors, s_tx_full_n, s_tx_max_ms;

static bool tx_queue(uint8_t method, const uint8_t *p, int n, const char *id, uint8_t ev, uint32_t press)
{
    uint8_t i;
    if (n <= 0 || n > TX_PAYLOAD || !s_tx_free || xQueueReceive(s_tx_free, &i, 0) != pdTRUE) {
        s_tx_full_n++;
        return false;
    }
    tx_msg_t *m = &s_tx[i];
    m->method = method;
    m->ev = ev;
    m->len = (uint16_t)n;
    m->press = press;
    snprintf(m->id, sizeof m->id, "%s", id);
    memcpy(m->buf, p, (size_t)n);
    xQueueSend(s_tx_full, &i, 0); /* (room for every index: never blocks) */
    s_tx_queued++;
    return true;
}

static void tx_task(void *arg)
{
    (void)arg;
    for (;;) {
        uint8_t i;
        if (xQueueReceive(s_tx_full, &i, portMAX_DELAY) != pdTRUE) continue;
        const tx_msg_t *m = &s_tx[i];
        m80_link_t *l = m80_reg_link();
        const int64_t t0 = esp_timer_get_time();
        const int r = l ? m80_link_send_evt(l, DECK_CHAN, m->method, m->buf, m->len) : -1;
        const uint32_t ms = (uint32_t)((esp_timer_get_time() - t0) / 1000);
        if (ms > s_tx_max_ms) s_tx_max_ms = ms;
        if (r == M80_OK) s_tx_sent++;
        else s_tx_errors++; /* dropped by the transport: as a frame lost on the wire (no ACK: "no reply") */
        if (m->method == DECK_M_INPUT)
            ESP_LOGD(TAG, "INPUT %s %s press %lu%s", deck_ev_name((deck_ev_t)m->ev), m->id, (unsigned long)m->press,
                     r == M80_OK ? "" : " (not sent)");
        else
            ESP_LOGI(TAG, "PAGE %s%s", m->id, r == M80_OK ? "" : " (not sent)");
        xQueueSend(s_tx_free, &i, 0);
    }
}

/* ------------------------------------------------------------------------------------------------ core ops */

static SemaphoreHandle_t s_mu;
static StaticSemaphore_t s_mu_buf;

static void lock(void *ctx)
{
    (void)ctx;
    xSemaphoreTake(s_mu, portMAX_DELAY);
}

static void unlock(void *ctx)
{
    (void)ctx;
    xSemaphoreGive(s_mu);
}

static bool send_input(void *ctx, const char *page, const char *button, deck_ev_t ev, uint32_t t_ms, uint32_t press)
{
    (void)ctx;
    uint8_t buf[TX_PAYLOAD];
    int n = deck_msg_input(buf, sizeof buf, page, button, ev, t_ms, press);
    return tx_queue(DECK_M_INPUT, buf, n, button, (uint8_t)ev, press);
}

static bool send_page(void *ctx, const char *page)
{
    (void)ctx;
    uint8_t buf[64];
    int n = deck_msg_page_encode(buf, sizeof buf, page);
    return tx_queue(DECK_M_PAGE, buf, n, page, 0, 0);
}

static void toast(void *ctx, deck_toast_kind_t kind, const char *text)
{
    (void)ctx;
    sd_toast((sd_toast_kind_t)kind, text); /* (same order: finished, failed, info; it only copies the text) */
}

static const deck_ops_t OPS = {
    .lock = lock, .unlock = unlock, .send_input = send_input, .send_page = send_page, .toast = toast,
    .alloc = ps_alloc, .free = ps_free,
};

/* ------------------------------------------------------------------------------------------------ the card */

static void full_path(char *out, size_t n, const char *path) { snprintf(out, n, "%s%s", BOARD_SD_MOUNT_POINT, path); }

static void *card_open(void *ctx, const char *path, long *size, int *err)
{
    (void)ctx;
    char full[CARD_PATH_MAX];
    full_path(full, sizeof full, path);
    int fd = open(full, O_RDONLY);
    if (fd < 0) {
        *err = errno == ENOENT ? DECK_FS_ABSENT : DECK_FS_ERROR;
        return NULL;
    }
    struct stat st;
    if (fstat(fd, &st) != 0 || !S_ISREG(st.st_mode)) {
        close(fd);
        *err = DECK_FS_ERROR;
        return NULL;
    }
    *size = (long)st.st_size;
    return (void *)(intptr_t)(fd + 1);
}

static long card_read(void *ctx, void *f, uint8_t *buf, size_t n)
{
    (void)ctx;
    const int fd = (int)(intptr_t)f - 1;
    for (;;) {
        ssize_t r = read(fd, buf, n);
        if (r < 0 && errno == EINTR) continue;
        return r < 0 ? -1 : (long)r;
    }
}

static void card_close(void *ctx, void *f)
{
    (void)ctx;
    close((int)(intptr_t)f - 1);
}

static void *card_opendir(void *ctx, const char *dir, int *err)
{
    (void)ctx;
    char full[CARD_PATH_MAX];
    full_path(full, sizeof full, dir);
    DIR *d = opendir(full);
    if (!d) *err = errno == ENOENT ? DECK_FS_ABSENT : DECK_FS_ERROR;
    return d;
}

static int card_readdir(void *ctx, void *d, deck_dirent_t *out)
{
    (void)ctx;
    for (;;) {
        errno = 0;
        struct dirent *e = readdir((DIR *)d);
        if (!e) return errno ? -1 : 0;
        size_t l = strlen(e->d_name);
        if (l == 0 || l >= DECK_NAME_MAX || strcmp(e->d_name, ".") == 0 || strcmp(e->d_name, "..") == 0) continue;
        memcpy(out->name, e->d_name, l + 1);
        out->dir = e->d_type == DT_DIR;
        return 1;
    }
}

static void card_closedir(void *ctx, void *d)
{
    (void)ctx;
    closedir((DIR *)d);
}

static bool card_remove(void *ctx, const char *path)
{
    (void)ctx;
    char full[CARD_PATH_MAX];
    full_path(full, sizeof full, path);
    bool ok = unlink(full) == 0;
    if (!ok && errno != ENOENT) ESP_LOGW(TAG, "icon cache: could not remove %s (errno %d)", path, errno);
    return ok;
}

static bool card_rmdir(void *ctx, const char *path)
{
    (void)ctx;
    char full[CARD_PATH_MAX];
    full_path(full, sizeof full, path);
    return rmdir(full) == 0;
}

const deck_fs_t DECK_CARD = {
    .open = card_open, .read = card_read, .close = card_close,
    .opendir = card_opendir, .readdir = card_readdir, .closedir = card_closedir,
    .remove = card_remove, .rmdir = card_rmdir, .alloc = file_alloc, .free = file_free, .chunk = READ_CHUNK,
};

/* ------------------------------------------------------------------------------------------------ the worker */

deck_icons_t *deck_icon_cache;
static SemaphoreHandle_t s_icons_mu, s_gc_mu;
static StaticSemaphore_t s_icons_mu_buf, s_gc_mu_buf;
static deck_gc_t *s_gc;
static TaskHandle_t s_io_task;

static void io_wake(void)
{
    if (s_io_task) xTaskNotifyGive(s_io_task);
}

static void icons_lock(void *ctx)
{
    (void)ctx;
    xSemaphoreTake(s_icons_mu, portMAX_DELAY);
}
static void icons_unlock(void *ctx)
{
    (void)ctx;
    xSemaphoreGive(s_icons_mu);
}
static void icons_wake(void *ctx)
{
    (void)ctx;
    io_wake();
}

static void gc_lock(void *ctx)
{
    (void)ctx;
    xSemaphoreTake(s_gc_mu, portMAX_DELAY);
}
static void gc_unlock(void *ctx)
{
    (void)ctx;
    xSemaphoreGive(s_gc_mu);
}

/* The link's received-frame count. The link task bumps it before it dispatches a frame; read with acquire ordering from
 * the worker (a value never ahead of what was dispatched), exactly on the link task. */
static uint32_t gc_rx_count(void *ctx)
{
    (void)ctx;
    m80_link_t *l = m80_reg_link();
    return l ? __atomic_load_n(&l->stats.rx_frames, __ATOMIC_ACQUIRE) : 0;
}

/* Link task: has the session's computer a staged deck.cbor now? Only it can BEGIN a sync in this session (channel 7
 * names the session's host), and the handshake cleared everyone else's staging. 1 when it cannot be told. */
static int gc_session_staged(void *ctx)
{
    (void)ctx;
    uint8_t id[APPSTATE_HOST_ID_LEN];
    if (!appstate_get_host_id(id)) return 0; /* no session host: no BEGIN is accepted */
    char rel[96], full[CARD_PATH_MAX];
    int n = snprintf(rel, sizeof rel, "/hosts/");
    for (int i = 0; i < APPSTATE_HOST_ID_LEN; i++) n += snprintf(rel + n, sizeof rel - (size_t)n, "%02x", id[i]);
    snprintf(rel + n, sizeof rel - (size_t)n, "/.incoming/%s.cbor", DECK_SECTION_NAME);
    full_path(full, sizeof full, rel);
    struct stat st;
    if (stat(full, &st) == 0) return 1;
    return errno == ENOENT ? 0 : 1;
}

/* Icon loads first (someone is looking at the page), then a step of the clean-up's reading; asleep when neither has
 * anything to do (woken by the page's wants, an adopted batch, a clean-up request or a rescan). */
static void io_task(void *arg)
{
    (void)arg;
    for (;;) {
        if (deck_icons_work(deck_icon_cache)) continue;
        if (s_gc && deck_gc_work(s_gc)) continue;
        ulTaskNotifyTake(pdTRUE, portMAX_DELAY);
    }
}

/* Before the boot activation (profile_boot, M80_PHASE_SETTINGS 900). */
static void deck_boot(m80_link_t *link)
{
    (void)link;
    s_mu = xSemaphoreCreateMutexStatic(&s_mu_buf);
    s_icons_mu = xSemaphoreCreateMutexStatic(&s_icons_mu_buf);
    s_gc_mu = xSemaphoreCreateMutexStatic(&s_gc_mu_buf);
    deck_core_init(&OPS);
    const deck_icons_env_t ienv = {
        .fs = &DECK_CARD, .lock = icons_lock, .unlock = icons_unlock, .wake = icons_wake,
        .drop = deck_screen_icon_dropped,
    };
    deck_icon_cache = heap_caps_malloc(sizeof *deck_icon_cache, MALLOC_CAP_SPIRAM | MALLOC_CAP_8BIT);
    if (!deck_icon_cache) deck_icon_cache = malloc(sizeof *deck_icon_cache);
    deck_icons_init(deck_icon_cache, &ienv); /* (zeroes it) */
    const deck_gc_env_t genv = {
        .fs = &DECK_CARD, .rx_count = gc_rx_count, .session_staged = gc_session_staged, .now_ms = deck_now_ms, .lock = gc_lock, .unlock = gc_unlock,
        .step_ms = DECK_GC_STEP_MS, .step_max = DECK_GC_STEP_MAX,
    };
    s_gc = deck_gc_new(&genv);
    s_tx = heap_caps_calloc(TX_DEPTH, sizeof *s_tx, MALLOC_CAP_SPIRAM);
    s_tx_free = xQueueCreate(TX_DEPTH, sizeof(uint8_t));
    s_tx_full = xQueueCreate(TX_DEPTH, sizeof(uint8_t));
    if (!s_tx || !s_tx_free || !s_tx_full) {
        ESP_LOGE(TAG, "no memory for the INPUT queue: presses get no reply");
        s_tx_free = NULL;
    } else {
        for (uint8_t i = 0; i < TX_DEPTH; i++) xQueueSend(s_tx_free, &i, 0);
    }
    if (!s_gc) ESP_LOGE(TAG, "no memory for the icon clean-up: icon files stay");
}
M80_INIT(deck_boot, M80_PHASE_SETTINGS, 850, deck_boot);

/* The tasks, once the link exists (nothing is queued for them before: no touch reaches the Deck before the cut to
 * Home, and PAGE waits for a computer). */
static void deck_start(m80_link_t *link)
{
    (void)link;
    if (xTaskCreate(tx_task, "deck_tx", TX_STACK, NULL, TX_PRIO, &s_tx_task) != pdPASS) {
        s_tx_task = NULL;
        ESP_LOGE(TAG, "no sender task: presses get no reply");
    }
    if (xTaskCreate(io_task, "deck_io", IO_STACK, NULL, IO_PRIO, &s_io_task) != pdPASS) {
        s_io_task = NULL;
        ESP_LOGE(TAG, "no worker task: icons are not drawn and the icon cache is not cleaned up");
    }
}
M80_INIT(deck_start, M80_PHASE_LINK, 850, deck_start);

/* ------------------------------------------------------------------------------------------------ the section */

static void on_activate(void *ctx, const profile_activation_t *a, const profile_section_data_t *d)
{
    (void)ctx;
    const int64_t t0 = esp_timer_get_time();
    deck_core_on_activate(a, d, deck_now_ms());
    const deck_layout_t *L = deck_core_layout();
    const char *why = L ? deck_why_name(L->why) : "?";
    ESP_LOGI(TAG, "activation (%s): %s, %u pages, %u buttons (%lld us)",
             a->source == PROFILE_SOURCE_NEUTRAL ? "neutral" : a->source == PROFILE_SOURCE_CACHE ? "cache" : "sync",
             why ? why : "layout", L && !why ? L->n_pages : 0, L && !why ? L->n_buttons : 0,
             (long long)(esp_timer_get_time() - t0));
}

/* Link task: the clean-up starts (or starts over) in the background; nothing here touches the card. */
static void start_gc(void)
{
    if (!s_gc) return;
    deck_gc_request(s_gc);
    io_wake();
    ESP_LOGI(TAG, "icon cache clean-up started");
}

static void on_store_changed(void *ctx)
{
    (void)ctx;
    start_gc();
}

PROFILE_SECTION(deck_section, .name = DECK_SECTION_NAME, .max_bytes = DECK_SECTION_MAX, .order = DECK_SECTION_ORDER,
                .on_activate = on_activate, .on_store_changed = on_store_changed);

/* ------------------------------------------------------------------------------------------------ channel 5 */

static const deck_chan_ctx_t CHAN_CTX = {.now_ms = deck_now_ms};
M80_CHANNEL(deck, .chan = DECK_CHAN, .name = "deck", .handler = deck_chan_handler, .ctx = (void *)&CHAN_CTX,
            .cap = "deck");

static volatile uint32_t s_link_stack_free;

/* The clean-up's removal step, and the line when a run ends. */
static void gc_tick(void)
{
    if (!s_gc) return;
    bool wake = false;
    uint32_t n = deck_gc_link_step(s_gc, &wake);
    if (n) deck_core_count_removed(n);
    if (wake) io_wake();
    static uint32_t runs, aborted;
    deck_gc_stats_t st;
    deck_gc_stats(s_gc, &st);
    if (st.runs != runs) {
        runs = st.runs;
        ESP_LOGI(TAG, "icon cache clean-up: %lu removed in total, run of %lu ms (%lu sections, %lu rescans, longest "
                      "link step %lu ms)", (unsigned long)st.removed, (unsigned long)st.last_ms,
                 (unsigned long)st.sections, (unsigned long)st.rescans, (unsigned long)st.max_link_step_ms);
    }
    if (st.aborted != aborted) {
        aborted = st.aborted;
        ESP_LOGW(TAG, "icon cache clean-up stopped: the card could not be read completely (nothing more removed)");
    }
}

/* After the profile tick (1000): the ACTIVE of an activation goes out before the PAGE that follows it, and a COMMIT's
 * on_store_changed has restarted the clean-up before its next removal step. */
static void deck_tick(m80_link_t *link, uint32_t now_ms)
{
    (void)link;
    (void)now_ms;
    const uint32_t now = deck_now_ms();
    deck_core_set_attached(appstate_linked(), now);
    deck_core_tick(now); /* "no reply" and flash ends also while the page's own timer rests (deck_screen.c) */
    gc_tick();
    s_link_stack_free = (uint32_t)uxTaskGetStackHighWaterMark(NULL);
}
M80_TICK(deck_tick, 1100, deck_tick);

/* ------------------------------------------------------------------------------------------------ diagnostics */

static int get_deck(void *ctx, const m80_msg_t *m, m80_reply_t *r)
{
    (void)ctx;
    (void)m;
    deck_core_dbg(&r->w);
    return 0;
}
M80_SETTING(dbg_deck, .key = "dbg.deck", .get = get_deck);

/* dbg.deck_io (GET; diagnostics of this implementation, beyond the contract): the clean-up, the icon loads, the
 * sender, the least free stack of the tasks involved (bytes). */
static int get_deck_io(void *ctx, const m80_msg_t *m, m80_reply_t *r)
{
    (void)ctx;
    (void)m;
    m80_cbor_writer_t *w = &r->w;
    deck_gc_stats_t st;
    deck_gc_stats(s_gc, &st);
    m80_cbor_map_begin(w);
    m80_cbor_put_text(w, "gc");
    m80_cbor_map_begin(w);
    m80_cbor_kv_text(w, "state", deck_gc_state_name(st.state));
    m80_cbor_kv_uint(w, "requests", st.requests);
    m80_cbor_kv_uint(w, "runs", st.runs);
    m80_cbor_kv_uint(w, "restarts", st.restarts);
    m80_cbor_kv_uint(w, "rescans", st.rescans);
    m80_cbor_kv_uint(w, "checks", st.checks);
    m80_cbor_kv_uint(w, "aborted", st.aborted);
    m80_cbor_kv_uint(w, "removed", st.removed);
    m80_cbor_kv_uint(w, "pending", st.pending);
    m80_cbor_kv_uint(w, "sections", st.sections);
    m80_cbor_kv_uint(w, "max_step_ms", st.max_link_step_ms);
    m80_cbor_kv_uint(w, "last_ms", st.last_ms);
    m80_cbor_map_end(w);
    uint32_t loading, lvgl_free;
    deck_screen_stats(&loading, &lvgl_free);
    m80_cbor_put_text(w, "icons");
    m80_cbor_map_begin(w);
    m80_cbor_kv_uint(w, "loading", loading);
    m80_cbor_kv_bool(w, "pending", deck_icons_pending(deck_icon_cache));
    m80_cbor_kv_uint(w, "loads", deck_icon_cache->loads);
    m80_cbor_kv_uint(w, "missing", deck_icon_cache->missing);
    m80_cbor_kv_uint(w, "bytes", deck_icon_cache->bytes); /* (the LVGL task's count, read as it is) */
    m80_cbor_map_end(w);
    uint32_t lost_inputs, lost_presses;
    deck_core_lost(&lost_inputs, &lost_presses);
    m80_cbor_put_text(w, "tx");
    m80_cbor_map_begin(w);
    m80_cbor_kv_uint(w, "queued", s_tx_queued);
    m80_cbor_kv_uint(w, "sent", s_tx_sent);
    m80_cbor_kv_uint(w, "errors", s_tx_errors);
    m80_cbor_kv_uint(w, "full", s_tx_full_n);
    m80_cbor_kv_uint(w, "max_ms", s_tx_max_ms);
    m80_cbor_kv_uint(w, "lost_inputs", lost_inputs);
    m80_cbor_kv_uint(w, "lost_presses", lost_presses);
    m80_cbor_map_end(w);
    m80_cbor_put_text(w, "stack_free");
    m80_cbor_map_begin(w);
    m80_cbor_kv_uint(w, "link", s_link_stack_free);
    m80_cbor_kv_uint(w, "lvgl", lvgl_free);
    m80_cbor_kv_uint(w, "deck_io", s_io_task ? (uint64_t)uxTaskGetStackHighWaterMark(s_io_task) : 0);
    m80_cbor_kv_uint(w, "deck_tx", s_tx_task ? (uint64_t)uxTaskGetStackHighWaterMark(s_tx_task) : 0);
    m80_cbor_map_end(w);
    m80_cbor_map_end(w);
    return 0;
}
M80_SETTING(dbg_deck_io, .key = "dbg.deck_io", .get = get_deck_io);

/* The file at `path` on the card, as the profile component would hand it over (a directory or an I/O error:
 * UNREADABLE). The test hook's own read on the link task, as the profile component reads a section there. */
/* (its own frame: the path buffer is gone before the read's own, on the link task's stack) */
static __attribute__((noinline)) profile_section_status_t section_status(const char *path)
{
    char full[CARD_PATH_MAX];
    full_path(full, sizeof full, path);
    struct stat st;
    if (stat(full, &st) != 0) return errno == ENOENT ? PROFILE_SECTION_ABSENT : PROFILE_SECTION_UNREADABLE;
    if (S_ISDIR(st.st_mode)) return PROFILE_SECTION_UNREADABLE;
    return st.st_size > DECK_SECTION_MAX ? PROFILE_SECTION_TOO_LARGE : PROFILE_SECTION_PRESENT;
}

static profile_section_status_t read_section(const char *path, uint8_t **buf, size_t *len)
{
    const profile_section_status_t s = section_status(path);
    if (s != PROFILE_SECTION_PRESENT) return s;
    int r = deck_fs_read_file(&DECK_CARD, path, 0, DECK_SECTION_MAX, buf, len, NULL, NULL);
    if (r == DECK_READ_ABSENT) return PROFILE_SECTION_ABSENT;
    if (r == DECK_READ_SIZE) return PROFILE_SECTION_TOO_LARGE;
    return r == DECK_READ_OK ? PROFILE_SECTION_PRESENT : PROFILE_SECTION_UNREADABLE;
}

static int set_deck_act(void *ctx, const m80_msg_t *m, m80_cbor_item_t value, m80_reply_t *r)
{
    (void)ctx;
    (void)m;
    static const char *const SRC[] = {"neutral", "cache", "sync"};
    static const char *const ST[] = {"none", "absent", "present", "too_large", "unreadable"};
    bool gc, has_path;
    profile_source_t src;
    char path[256];
    const char *bad = NULL;
    int err = deck_act_parse(value, &gc, &src, path, sizeof path, &has_path, &bad);
    if (err) {
        r->err_msg = bad;
        return err;
    }
    if (gc) {
        start_gc(); /* as on_store_changed: in the background (dbg.deck_io "gc" says when it is done) */
        return 0;
    }
    profile_activation_t a = {.source = src, .has_host = src != PROFILE_SOURCE_NEUTRAL};
    profile_section_data_t d = {.status = PROFILE_SECTION_NONE};
    uint8_t *buf = NULL;
    size_t len = 0;
    if (src != PROFILE_SOURCE_NEUTRAL) d.status = has_path ? read_section(path, &buf, &len) : PROFILE_SECTION_ABSENT;
    if (d.status == PROFILE_SECTION_PRESENT) {
        d.data = buf;
        d.len = len;
    }
    ESP_LOGI(TAG, "dbg.deck_act: %s %s -> %s", SRC[src], has_path ? path : "-", ST[d.status]);
    on_activate(NULL, &a, &d); /* exactly as the profile component calls it */
    if (buf) file_free(buf);
    return 0;
}
M80_SETTING(dbg_deck_act, .key = "dbg.deck_act", .set = set_deck_act);
