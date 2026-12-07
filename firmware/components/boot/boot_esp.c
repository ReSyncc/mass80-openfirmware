/*
 * Start-up stages and restarts, ESP-IDF glue (boot_stage.h, boot.h): the signals under a spinlock with the time from
 * esp_timer, their log lines, the stored theme id (NVS),
 * the restart look's entry point, GET dbg.boot and -- test builds only -- a per-stage delay the emulator tests arm.
 *
 * Nothing here blocks the start-up: the signals are a few comparisons under a spinlock; boot_restarting() and
 * boot_wait_home() wait for bounded times only.
 */
#include <inttypes.h>
#include <string.h>
#include "boot.h"
#include "boot_internal.h"
#include "esp_attr.h"
#include "esp_log.h"
#include "esp_timer.h"
#include "freertos/FreeRTOS.h"
#include "freertos/task.h"
#include "m80_reg.h"
#include "nvs.h"
#include "sdkconfig.h"
#include "ui_theme.h"

static const char *TAG = "boot";

/*
 * The stored built-in theme (docs/contracts/theme "Themes on the keyboard": a theme picked on the keyboard with no
 * computer attached is stored in NVS as the neutral-profile theme; theme-fw owns writing it). Read here on its own,
 * before the SD card and without the theme component, every error tolerated: no namespace, no key, a value that is
 * not a string or longer than UI_THEME_ID_MAX bytes, or an id that is not a built-in -> Graphite.
 */
#define BOOT_THEME_NVS_NS  "theme"
#define BOOT_THEME_NVS_KEY "neutral"

static portMUX_TYPE s_mu = portMUX_INITIALIZER_UNLOCKED;
static char s_stored[UI_THEME_ID_MAX + 1];
static bool s_stored_ok;
static const char *s_theme_id = "";

uint32_t boot_now_ms(void) { return (uint32_t)(esp_timer_get_time() / 1000); }
void boot_lock(void) { portENTER_CRITICAL(&s_mu); }
void boot_unlock(void) { portEXIT_CRITICAL(&s_mu); }

void boot_view_now(boot_view_t *v)
{
    boot_lock();
    boot_core_view(boot_now_ms(), v);
    boot_unlock();
}

/* ------------------------------------------------------------------------------------------------ test builds */
#if CONFIG_M80_BOOT_DEBUG
/* A delay at the start of the i-th stage (position in the sequence), armed by the emulator tests through RTC memory
 * before a boot (tests/test_m80fw_boot_screen.py writes this record) and taken by the next boot only. It sleeps
 * (vTaskDelay): the idle tasks keep running, so it is a slow stage, not a hang -- hangs are safemode's debug hook. */
#define BOOT_DBG_MAGIC  0x47444254u               /* "BTDG" */
#define BOOT_DBG_STAGES 8
typedef struct {
    uint32_t magic;
    uint32_t delay_ms[BOOT_DBG_STAGES];
} boot_dbg_t;
RTC_NOINIT_ATTR boot_dbg_t boot_dbg;
static uint32_t s_delay[BOOT_DBG_STAGES];
static bool s_dbg_taken;

static void debug_delay(const char *id)
{
    if (!s_dbg_taken) {
        s_dbg_taken = true;
        if (boot_dbg.magic == BOOT_DBG_MAGIC) memcpy(s_delay, boot_dbg.delay_ms, sizeof s_delay);
        boot_dbg.magic = 0;
    }
    const int i = boot_core_index(boot_core_find(id));
    if (i < 0 || i >= BOOT_DBG_STAGES || !s_delay[i]) return;
    ESP_LOGW(TAG, "debug hook: stage %s takes %" PRIu32 " ms longer", id, s_delay[i]);
    vTaskDelay(pdMS_TO_TICKS(s_delay[i]));
}
#else
static void debug_delay(const char *id) { (void)id; }
#endif

/* ------------------------------------------------------------------------------------------------ signals */
static void log_completed(uint32_t mask)
{
    int i = 0;
    for (const boot_stage_t *s = boot_core_first(); s; s = s->next, i++)
        if (i < 32 && (mask >> i) & 1u)
            ESP_LOGI(TAG, "stage %s done at %" PRIu32 " ms (%" PRIu32 " ms)", s->id, s->done_ms,
                     s->done_ms - s->started_ms);
}

bool boot_stage_start(const char *id)
{
    uint32_t mask, now;
    boot_lock();
    now = boot_now_ms();
    const bool ok = boot_core_start(id, now, &mask);
    boot_unlock();
    if (!ok) {
        ESP_LOGW(TAG, "start of an unknown start-up stage \"%s\" ignored", id ? id : "");
        return false;
    }
    boot_screen_poke();
    log_completed(mask);
    ESP_LOGI(TAG, "stage %s started at %" PRIu32 " ms", id, now);
    debug_delay(id);
    return true;
}

bool boot_stage_done(const char *id)
{
    uint32_t mask;
    boot_lock();
    const bool ok = boot_core_done(id, boot_now_ms(), &mask);
    boot_unlock();
    if (!ok) {
        ESP_LOGW(TAG, "end of an unknown start-up stage \"%s\" ignored", id ? id : "");
        return false;
    }
    boot_screen_poke();
    log_completed(mask);
    return true;
}

void boot_finish(void)
{
    boot_lock();
    const uint32_t now = boot_now_ms();
    const uint32_t mask = boot_core_finish(now);
    boot_unlock();
    boot_screen_poke();
    log_completed(mask);
    ESP_LOGI(TAG, "start-up done at %" PRIu32 " ms", now);
}

/* ------------------------------------------------------------------------------------------------ theme */
const ui_builtin_theme_t *boot_theme_read(void)
{
    char id[UI_THEME_ID_MAX + 1] = "";
    bool ok = false;
    nvs_handle_t h;
    if (nvs_open(BOOT_THEME_NVS_NS, NVS_READONLY, &h) == ESP_OK) {   /* read only: never creates the namespace */
        size_t n = sizeof id;
        ok = nvs_get_str(h, BOOT_THEME_NVS_KEY, id, &n) == ESP_OK;
        nvs_close(h);
    }
    if (!ok) id[0] = 0;
    id[sizeof id - 1] = 0;
    const ui_builtin_theme_t *t = boot_theme_pick(id);
    boot_lock();
    memcpy(s_stored, id, sizeof s_stored);
    s_stored_ok = ok;
    s_theme_id = t->id;
    boot_unlock();
    ESP_LOGI(TAG, "theme %s (stored id: %s%s%s)", t->id, ok ? "\"" : "", ok ? id : "none", ok ? "\"" : "");
    return t;
}

const char *boot_theme_stored(void) { return s_stored_ok ? s_stored : NULL; }
const char *boot_theme_id(void) { return s_theme_id; }

/* ------------------------------------------------------------------------------------------------ restarts, Home */
void boot_restarting(safemode_restart_t mode, uint32_t wait_ms)
{
    if (!boot_screen_is_up()) return;              /* safe mode, or no display yet: nothing to show */
    const boot_restart_t look = mode == SAFEMODE_RESTART_BOOTLOADER                                ? BOOT_RESTART_FLASH
                                : mode == SAFEMODE_RESTART_SAFE || mode == SAFEMODE_RESTART_HOME_HOLD ? BOOT_RESTART_SAFE
                                                                                                    : BOOT_RESTART_NORMAL;
    boot_lock();
    boot_core_restart(look);
    boot_unlock();
    if (boot_screen_on_lvgl_task()) {              /* (a button on a screen): draw it here, the lock is ours */
        boot_screen_restart_here();
        return;
    }
    boot_screen_kick();
    const uint32_t t0 = boot_now_ms();
    while (!boot_restart_drawn && boot_now_ms() - t0 < wait_ms) vTaskDelay(1);
}

bool boot_wait_home(uint32_t timeout_ms)
{
    if (!boot_screen_is_up()) return true;
    const uint32_t t0 = boot_now_ms();
    while (!boot_home_drawn && !boot_restart_drawn) {
        if (boot_now_ms() - t0 >= timeout_ms) {
            ESP_LOGW(TAG, "Home not drawn within %" PRIu32 " ms of the end of start-up", timeout_ms);
            return false;
        }
        vTaskDelay(1);
    }
    return true;
}

/* ------------------------------------------------------------------------------------------------ dbg.boot */
static const char *look_name(boot_look_t l)
{
    switch (l) {
    case BOOT_LOOK_PROGRESS: return "progress";
    case BOOT_LOOK_DONE: return "done";
    case BOOT_LOOK_LONG: return "long";
    case BOOT_LOOK_RESTART: return "restart";
    default: return "home";
    }
}

static void put_ms(m80_cbor_writer_t *w, const char *key, bool set, uint32_t ms)
{
    m80_cbor_put_text(w, key);
    if (set) m80_cbor_put_uint(w, ms);
    else m80_cbor_put_null(w);
}

#define DBG_STAGES 12
static int get_dbg(void *ctx, const m80_msg_t *m, m80_reply_t *r)
{
    (void)ctx;
    (void)m;
    struct { const char *id; bool started, done; uint32_t start, end; } st[DBG_STAGES];
    size_t n = 0;
    boot_view_t v;
    boot_times_t t;
    char stored[UI_THEME_ID_MAX + 1];
    bool stored_ok;
    boot_lock();
    boot_core_view(boot_now_ms(), &v);
    boot_core_times(&t);
    for (const boot_stage_t *s = boot_core_first(); s && n < DBG_STAGES; s = s->next, n++) {
        st[n].id = s->id;
        st[n].started = s->started;
        st[n].done = s->done;
        st[n].start = s->started_ms;
        st[n].end = s->done_ms;
    }
    memcpy(stored, s_stored, sizeof stored);
    stored_ok = s_stored_ok;
    boot_unlock();

    m80_cbor_writer_t *w = &r->w;
    m80_cbor_map_begin(w);
    m80_cbor_kv_text(w, "look", look_name(v.look));
    m80_cbor_kv_text(w, "theme", s_theme_id);
    m80_cbor_put_text(w, "stored");
    if (stored_ok) m80_cbor_put_text(w, stored);
    else m80_cbor_put_null(w);
    m80_cbor_kv_uint(w, "lit", v.lit);
    m80_cbor_put_text(w, "stage");
    if (v.stage) m80_cbor_put_text(w, v.stage->id);
    else m80_cbor_put_null(w);
    put_ms(w, "shown_ms", t.shown, t.shown_ms);
    put_ms(w, "lit_ms", t.lit, t.lit_ms);
    put_ms(w, "finished_ms", t.finished, t.finished_ms);
    put_ms(w, "home_ms", t.home, t.home_ms);
    m80_cbor_put_text(w, "stages");                /* [[id, start ms | null, done ms | null], ...] in order */
    m80_cbor_array_begin(w);
    for (size_t i = 0; i < n; i++) {
        m80_cbor_array_begin(w);
        m80_cbor_put_text(w, st[i].id);
        if (st[i].started) m80_cbor_put_uint(w, st[i].start);
        else m80_cbor_put_null(w);
        if (st[i].done) m80_cbor_put_uint(w, st[i].end);
        else m80_cbor_put_null(w);
        m80_cbor_array_end(w);
    }
    m80_cbor_array_end(w);
    m80_cbor_map_end(w);
    return 0;
}
M80_SETTING(boot_dbg_key, .key = "dbg.boot", .get = get_dbg);
