/*
 * power on the device: the platform behind power_core (clock, lock, DISPLAY EVTs, policy in NVS), the actuator
 * task that turns the state machine's decisions into backlight / panel / rendering / overlay sequences, the touch
 * hook (first touch wakes and is swallowed), the USB bus hook (power.h) and the dbg.power diagnostics key.
 *
 * Sequences (actuator task; the board's display calls may block for a few hundred ms, so they never run on the LVGL
 * or link task):
 *   -> ON / DIM   [panel asleep: resume rendering, let LVGL redraw, the board's display-on path] hide ambient,
 *                 ramp the backlight limit to 100 (ON, 250 ms) or dim_level (DIM, 600 ms)
 *   -> OFF        backlight 0, refresh pass (aborted by a wake), the board's display-off path, pause rendering
 *   -> AMBIENT    from a lit UI: backlight 0 + refresh pass; ambient overlay; [panel asleep: wake it];
 *                 ramp to dim_level
 * "Panel asleep" / "panel sleep" (docs/contracts/power) means the board's display-off path (board_display_sleep):
 * by default nothing beyond the backlight at 0 -- what the vendor firmware does, the panel keeps refreshing
 * (docs/contracts/hw-align B5) -- or, with SET dbg.panel_sleep {"on": true} (run time only, not persisted), DCS
 * display off + sleep in, woken by a panel reset + the init sequence.
 * The backlight goes through the brightness arbiter (board_backlight_set_limit): the user's `brightness` setting
 * stays the user's, the power state only caps it.
 *
 * Seams read through the platform (power_core.h): contact = appstate_rx_age_ms (docs/contracts/power/README.md D2),
 * keyboard reports = sd_changed / sd_pending and the failure toast = sd_toast (settings-device; power_kb.c,
 * power_rows.c), the user's level = settings_brightness / control SET brightness's two steps (services, board: POLICY_SET
 * `brightness`, docs/contracts/gaps1/ "Row 6"), the refresh pass = power_refresh_request (REFRESH, "Row 9").
 *
 * The UI is never kept waiting by the link (the deck hardening rule): the LVGL task's touch hook takes the power lock,
 * so nothing slow happens under it -- the DISPLAY EVTs of transitions are queued under the lock (a ring of
 * EVT_RING) and sent by the link task once the lock is free (the `unlocked` platform hook, which does nothing on any
 * other task, and power_tx_tick), so a wake by touch while the computer does not read the port costs the LVGL task
 * nothing; the policy's and the level's NVS writes happen outside it too. dbg.power reports the longest hold of the
 * lock ("lock_max_us").
 */
#include <string.h>
#include "power.h"
#include "power_core.h"
#include "power_kb.h"
#include "power_unlinked.h"
#include "protect.h"
#include "appstate.h"
#include "board.h"
#include "m80_reg.h"
#include "sd_rows.h"
#include "services.h"
#include "settings_device.h"
#include "ui.h"
#include "esp_log.h"
#include "esp_lvgl_port.h"
#include "esp_timer.h"
#include "freertos/FreeRTOS.h"
#include "freertos/semphr.h"
#include "freertos/task.h"
#include "nvs.h"

static const char *TAG = "power";
#define NVS_NS "power"
#define NVS_KEY "policy"
#define NVS_KEY_UNLINKED "unl_off_s"   /* power.unlinked_off_s (u32; docs/contracts/clock/ "What flash holds") */

#define RAMP_STEP_MS 25
#define RAMP_ON_MS 250
#define RAMP_DIM_MS 600
#define REDRAW_WAIT_MS 80

static SemaphoreHandle_t s_mu;
static TaskHandle_t s_act;
static TaskHandle_t s_link_task;   /* the task that runs the M80_TICK hooks (power_tx_tick): the DISPLAY EVT sender */
static volatile power_state_t s_target = POWER_ON;
static volatile uint8_t s_dim_level = 15;
static volatile bool s_manual_refresh;

/* actuator state (actuator task; read racily by dbg.power) */
static volatile uint8_t s_limit = 100;
static volatile bool s_panel_awake = true;
static volatile bool s_ambient;

/* touch hook state (LVGL task) */
static lv_indev_read_cb_t s_orig_read;
static bool s_was_pressed, s_swallowing;
static uint64_t s_hold_ms;
static volatile uint32_t s_swallowed, s_touches;

static uint64_t now_ms(void) { return (uint64_t)(esp_timer_get_time() / 1000); }

/* ------------------------------------------------------------------------------------------------ platform */
/* The lock, with the longest hold measured (recursive: the outermost take to the outermost give). */
static int s_depth;                 /* the owner's nesting (only the owner touches it) */
static int64_t s_taken_us;
static volatile uint32_t s_lock_max_us;

static void lock(void)
{
    xSemaphoreTakeRecursive(s_mu, portMAX_DELAY);
    if (s_depth++ == 0) s_taken_us = esp_timer_get_time();
}

static void unlock(void)
{
    if (--s_depth == 0) {
        const int64_t held = esp_timer_get_time() - s_taken_us;
        if (held > (int64_t)s_lock_max_us) s_lock_max_us = held > UINT32_MAX ? UINT32_MAX : (uint32_t)held;
    }
    xSemaphoreGiveRecursive(s_mu);
}

/* DISPLAY EVTs: queued under the lock by on_transition, sent by the link task outside it, in order. */
#define EVT_RING 16
static power_event_t s_evt[EVT_RING];   /* under the lock */
static uint8_t s_evt_head, s_evt_n;
static volatile uint32_t s_evt_dropped;  /* the oldest went when the ring was full (the link task held up) */

static void queue_display_evt(const power_sm_t *sm)
{
    if (s_evt_n == EVT_RING) {
        s_evt_head = (uint8_t)((s_evt_head + 1) % EVT_RING);
        s_evt_n--;
        s_evt_dropped++;
    }
    s_evt[(s_evt_head + s_evt_n) % EVT_RING] =
        (power_event_t){ .state = (uint8_t)sm->state, .why = (uint8_t)sm->why, .t_ms = sm->since_ms };
    s_evt_n++;
}

/* Link task only: send what is queued (taken out under the lock, sent without it). */
static void send_display_evts(void)
{
    power_event_t ev[EVT_RING];
    unsigned n = 0;
    lock();
    while (s_evt_n) {
        ev[n++] = s_evt[s_evt_head];
        s_evt_head = (uint8_t)((s_evt_head + 1) % EVT_RING);
        s_evt_n--;
    }
    unlock();
    m80_link_t *link = m80_reg_link();
    for (unsigned i = 0; i < n; i++) {
        ESP_LOGI(TAG, "display %s (%s)", power_state_name((power_state_t)ev[i].state),
                 power_why_name((power_why_t)ev[i].why)); /* (logged here: the console may block, never under the lock) */
        if (!link) continue;
        uint8_t buf[64];
        m80_cbor_writer_t w;
        m80_cbor_writer_init(&w, buf, sizeof buf);
        power_display_write(&w, (power_state_t)ev[i].state, (power_why_t)ev[i].why, ev[i].t_ms);
        const int len = m80_cbor_writer_finish(&w);
        if (len > 0) m80_link_send_evt(link, POWER_CHAN, POWER_M_DISPLAY, buf, (size_t)len);
    }
}

/* the core let go of the lock: on the link task, send at once (the order of a handler's EVT and its reply is kept);
 * on any other task, nothing (the next power_tx_tick sends it, within M80_TICK_MS) */
static void on_unlocked(void)
{
    if (s_link_task && xTaskGetCurrentTaskHandle() == s_link_task) send_display_evts();
}

static void on_transition(const power_sm_t *sm)
{
    s_target = sm->state;
    s_dim_level = sm->policy.dim_level;
    protect_set_display((int)sm->state);
    if (sm->why != POWER_WHY_BOOT) queue_display_evt(sm);
    if (s_act) xTaskNotifyGive(s_act);
}

/* After power_tick (order 1000): this is the link task; send what other tasks' transitions queued. */
static void power_tx_tick(m80_link_t *link, uint32_t now)
{
    (void)link;
    (void)now;
    if (!s_link_task) s_link_task = xTaskGetCurrentTaskHandle();
    send_display_evts();
}
M80_TICK(power_tx_tick, 1001, power_tx_tick);

static void save_policy(const power_policy_t *p)
{
    uint8_t blob[POWER_POLICY_BLOB_LEN];
    power_policy_pack(p, blob);
    nvs_handle_t h;
    if (nvs_open(NVS_NS, NVS_READWRITE, &h) != ESP_OK) {
        ESP_LOGW(TAG, "policy not saved (nvs)");
        return;
    }
    if (nvs_set_blob(h, NVS_KEY, blob, sizeof blob) == ESP_OK) nvs_commit(h);
    nvs_close(h);
}

static void on_policy(const power_policy_t *p, bool persist)
{
    s_dim_level = p->dim_level;
    protect_set_policy(p->pixel_shift, p->static_limit_s);
    if (persist) {
        save_policy(p);
        ESP_LOGI(TAG, "policy: dim %lus off %lus level %u%% lock %s touch %d/%lus clock %d shift %d static %lus",
                 (unsigned long)p->dim_after_s, (unsigned long)p->off_after_s, p->dim_level,
                 power_on_lock_name(p->on_lock), p->wake_on_touch, (unsigned long)p->touch_awake_s,
                 p->always_on_clock, p->pixel_shift, (unsigned long)p->static_limit_s);
    }
    if (s_act) xTaskNotifyGive(s_act); /* the dim level may have changed */
}

static void toast_failed(const char *text) { sd_toast(SD_TOAST_FAILED, text); }

/* power.unlinked_off_s: written only when it changes (power_core calls this then), outside the power lock */
static void save_unlinked_off(uint32_t s)
{
    nvs_handle_t h;
    if (nvs_open(NVS_NS, NVS_READWRITE, &h) != ESP_OK) {
        ESP_LOGW(TAG, "screen off without a computer not saved (nvs)");
        return;
    }
    if (nvs_set_u32(h, NVS_KEY_UNLINKED, s) == ESP_OK) nvs_commit(h);
    nvs_close(h);
    char t[24];
    power_unlinked_text(t, sizeof t, s);
    ESP_LOGI(TAG, "screen off without a computer: %s", t);
}

/* POLICY_SET brightness: exactly control SET brightness's two steps (services/settings.c): the user's level through the
 * brightness arbiter at once, then the settings NVS key (its only store; INFO and GET read it). */
static bool set_brightness(uint8_t level)
{
    if (board_backlight_set(level) != ESP_OK || settings_set_brightness(level) != ESP_OK) {
        ESP_LOGW(TAG, "brightness %u%% from the policy not stored", level);
        return false;
    }
    ESP_LOGI(TAG, "brightness %u%% from the policy", level);
    return true;
}

static const power_platform_t PLATFORM = {
    .now_ms = now_ms, .lock = lock, .unlock = unlock, .on_transition = on_transition, .on_policy = on_policy,
    .unlocked = on_unlocked, .contact_age_ms = appstate_rx_age_ms, .sd_changed = sd_changed,
    .toast_failed = toast_failed, .sd_pending = sd_pending, .brightness = settings_brightness,
    .set_brightness = set_brightness, .refresh_start = power_refresh_request, .refresh_busy = power_refresh_busy,
    .linked = appstate_linked, .save_unlinked_off = save_unlinked_off,
};

static void on_static_watchdog(void) { power_core_static(); }

/* M80_PHASE_SETTINGS: NVS is open. Boot = ON with the persisted policy (or the defaults). */
static void power_boot(m80_link_t *link)
{
    (void)link;
    s_mu = xSemaphoreCreateRecursiveMutex();
    power_core_set_platform(&PLATFORM);
    power_policy_t p;
    power_policy_default(&p);
    uint32_t unl = POWER_UNLINKED_DEFAULT_S;
    nvs_handle_t h;
    if (nvs_open(NVS_NS, NVS_READONLY, &h) == ESP_OK) {
        uint8_t blob[POWER_POLICY_BLOB_LEN];
        size_t n = sizeof blob;
        power_policy_t q;
        if (nvs_get_blob(h, NVS_KEY, blob, &n) == ESP_OK && power_policy_unpack(&q, blob, n)) p = q;
        else ESP_LOGI(TAG, "no stored policy: defaults");
        uint32_t v;
        if (nvs_get_u32(h, NVS_KEY_UNLINKED, &v) == ESP_OK && power_unlinked_valid(v)) unl = v;
        nvs_close(h);
    }
    protect_set_watchdog_cb(on_static_watchdog);
    power_core_init(&p);
    power_core_restore_unlinked_off(unl);
    ESP_LOGI(TAG, "boot: display on, dim %lus off %lus; without a computer %lus", (unsigned long)p.dim_after_s,
             (unsigned long)p.off_after_s, (unsigned long)unl);
}
M80_INIT(power_boot, M80_PHASE_SETTINGS, 1000, power_boot);

/* ------------------------------------------------------------------------------------------------ actuator */
/* "Clear ghosting" (the Settings row, dbg.power {"refresh": true}): one refresh pass while ON. */
void power_refresh_request(void)
{
    s_manual_refresh = true;
    if (s_act) xTaskNotifyGive(s_act);
}

bool power_refresh_busy(void) { return s_manual_refresh || protect_refresh_running(); }

static void set_limit(uint8_t v)
{
    s_limit = v;
    board_backlight_set_limit(v);
}

/* Ramp the backlight limit; gives up early when the target changes (the caller re-plans). */
static void ramp_to(uint8_t goal, uint32_t total_ms)
{
    const power_state_t t0 = s_target;
    const int from = s_limit;
    const int steps = total_ms / RAMP_STEP_MS > 0 ? (int)(total_ms / RAMP_STEP_MS) : 1;
    if (from == goal) return;
    for (int i = 1; i <= steps; i++) {
        if (s_target != t0) return;
        set_limit((uint8_t)(from + (goal - from) * i / steps));
        if (i < steps) vTaskDelay(pdMS_TO_TICKS(RAMP_STEP_MS));
    }
}

static bool target_lit(void) { return s_target == POWER_ON || s_target == POWER_DIM; }

/* Run a refresh pass to its end. False if a wake (ON / DIM) cut it short (the overlay is gone then). */
static bool refresh_pass(bool abort_on_wake)
{
    lvgl_port_lock(0);
    protect_refresh_start();
    lvgl_port_unlock();
    while (protect_refresh_running()) {
        vTaskDelay(pdMS_TO_TICKS(20));
        if (abort_on_wake && target_lit()) {
            lvgl_port_lock(0);
            protect_refresh_stop();
            lvgl_port_unlock();
            return false;
        }
    }
    return true;
}

/* The panel is asleep: render a fresh frame, then wake the panel (backlight still at 0). */
static void wake_panel(bool ambient)
{
    lvgl_port_lock(0);
    protect_refresh_stop();
    protect_ambient_show(ambient);
    s_ambient = ambient;
    ui_display_pause(false);
    lvgl_port_unlock();
    vTaskDelay(pdMS_TO_TICKS(REDRAW_WAIT_MS));
    if (board_display_sleep(false) != ESP_OK) ESP_LOGE(TAG, "panel wake failed");
    s_panel_awake = true;
}

static void apply(power_state_t t)
{
    switch (t) {
    case POWER_ON:
    case POWER_DIM:
        if (!s_panel_awake) {
            wake_panel(false);
        } else if (s_ambient) {
            lvgl_port_lock(0);
            protect_ambient_show(false);
            protect_refresh_stop();
            lvgl_port_unlock();
            s_ambient = false;
        }
        ramp_to(t == POWER_ON ? 100 : s_dim_level, t == POWER_ON ? RAMP_ON_MS : RAMP_DIM_MS);
        if (t == POWER_ON && s_manual_refresh && s_target == POWER_ON) { /* "clear ghosting" on request */
            s_manual_refresh = false;
            if (refresh_pass(false)) {
                lvgl_port_lock(0);
                protect_refresh_stop();
                lvgl_port_unlock();
            }
        }
        break;
    case POWER_OFF:
        if (!s_panel_awake) break;
        set_limit(0);
        if (!refresh_pass(true) || s_target != POWER_OFF) break; /* woken (or re-targeted) meanwhile */
        if (board_display_sleep(true) != ESP_OK) ESP_LOGE(TAG, "panel sleep failed");
        lvgl_port_lock(0);
        ui_display_pause(true);
        protect_refresh_stop();
        protect_ambient_show(false);
        lvgl_port_unlock();
        s_ambient = false;
        s_panel_awake = false;
        break;
    case POWER_AMBIENT:
        if (!s_ambient) {
            if (s_panel_awake) {
                set_limit(0);
                if (!refresh_pass(true) || s_target != POWER_AMBIENT) break;
                lvgl_port_lock(0);
                protect_ambient_show(true);
                protect_refresh_stop();
                lvgl_port_unlock();
                s_ambient = true;
            } else {
                wake_panel(true);
            }
        }
        ramp_to(s_dim_level, RAMP_DIM_MS);
        break;
    }
}

static void actuator_task(void *arg)
{
    (void)arg;
    for (;;) {
        ulTaskNotifyTake(pdTRUE, portMAX_DELAY);
        power_state_t t;
        do {
            t = s_target;
            apply(t);
        } while (t != s_target);
    }
}

/* ------------------------------------------------------------------------------------------------ touch */
/* Wraps the LVGL touch read: a press that lands while the display is not ON wakes it and is reported to LVGL as
 * "released" until the finger lifts, so nothing underneath is pressed by accident. */
static void touch_read(lv_indev_t *indev, lv_indev_data_t *data)
{
    s_orig_read(indev, data);
    const bool pressed = data->state == LV_INDEV_STATE_PRESSED;
    const uint64_t now = now_ms();
    if (pressed && !s_was_pressed) {
        s_touches++;
        s_swallowing = power_core_touch_down();
        if (s_swallowing) s_swallowed++;
        protect_note_touch();
        s_hold_ms = now;
    } else if (pressed && !s_swallowing && now - s_hold_ms >= 1000) {
        power_core_touch_hold(); /* a long press or drag keeps the display awake */
        protect_note_touch();
        s_hold_ms = now;
    }
    s_was_pressed = pressed;
    if (!pressed) s_swallowing = false;
    else if (s_swallowing) data->state = LV_INDEV_STATE_RELEASED;
}

/* M80_PHASE_UI (LVGL lock held): hook the touch input, start the actuator. */
static void power_ui(m80_link_t *link)
{
    (void)link;
    for (lv_indev_t *i = lv_indev_get_next(NULL); i; i = lv_indev_get_next(i)) {
        if (lv_indev_get_type(i) == LV_INDEV_TYPE_POINTER && !s_orig_read) {
            s_orig_read = lv_indev_get_read_cb(i);
            lv_indev_set_read_cb(i, touch_read);
        }
    }
    if (!s_orig_read) ESP_LOGW(TAG, "no touch input: touch wake unavailable");
    if (xTaskCreate(actuator_task, "power", 4096, NULL, 3, &s_act) != pdPASS) ESP_LOGE(TAG, "no actuator task");
}
M80_INIT(power_ui, M80_PHASE_UI, 1000, power_ui);

/* ------------------------------------------------------------------------------------------------ USB */
void power_usb_bus_event(bool suspended)
{
    if (!s_mu) return; /* before boot */
    ESP_LOGI(TAG, "USB bus %s", suspended ? "suspended" : "resumed");
    power_core_usb(suspended);
}

/* ------------------------------------------------------------------------------------------------ dbg.power */
static const char *host_name(power_host_t h) { return h == POWER_HOST_LIVE ? "live" : h == POWER_HOST_LOST ? "lost" : "none"; }
static const char *ovr_name(power_ovr_t o) { return o == POWER_OVR_AWAKE ? "awake" : o == POWER_OVR_SLEEP ? "sleep" : "none"; }

/* GET dbg.power: the state machine, the actuators and the protection layers. "ovr_origin" is "link" | "keyboard" |
 * null (no override); "contact_ms" the ms since the last valid host frame as the state machine has seen it (its tick
 * reads the contact source every M80_TICK_MS: this GET itself counts from the next tick), null before any (P11).
 * "brightness_held": POLICY_SET levels held back for a pending keyboard report; "lock_max_us": the longest the power
 * lock was held; "evt_dropped": DISPLAY EVTs lost to a full queue; "linked", "unlinked_off_s", "timer_dim_s",
 * "timer_off_s", "screen_off_caption": the timers without a computer (docs/contracts/clock/). */
static int get_dbg_power(void *ctx, const m80_msg_t *m, m80_reply_t *r)
{
    (void)ctx;
    (void)m;
    static power_sm_t sm; /* link task only */
    power_core_snapshot(&sm);
    protect_info_t pi;
    protect_info(&pi);
    const uint64_t now = now_ms();
    m80_cbor_writer_t *w = &r->w;
    m80_cbor_map_begin(w);
    m80_cbor_kv_text(w, "state", power_state_name(sm.state));
    m80_cbor_kv_text(w, "why", power_why_name(sm.why));
    m80_cbor_kv_uint(w, "since_ms", sm.since_ms);
    m80_cbor_kv_uint(w, "now_ms", now);
    m80_cbor_kv_text(w, "host", host_name(sm.host));
    m80_cbor_kv_text(w, "user", power_user_name(sm.user));
    m80_cbor_kv_text(w, "override", ovr_name(sm.ovr));
    m80_cbor_put_text(w, "ovr_origin");
    if (sm.ovr == POWER_OVR_NONE) m80_cbor_put_null(w);
    else m80_cbor_put_text(w, sm.ovr_origin == POWER_ORIGIN_KEYBOARD ? "keyboard" : "link");
    m80_cbor_put_text(w, "contact_ms");
    if (!sm.has_contact) m80_cbor_put_null(w);
    else m80_cbor_put_uint(w, now > sm.contact_ms ? now - sm.contact_ms : 0);
    m80_cbor_kv_bool(w, "usb_suspended", sm.usb_suspended);
    m80_cbor_kv_uint(w, "idle_ms", power_sm_idle_ms(&sm, now));
    m80_cbor_kv_bool(w, "wd_latched", sm.wd_latched);
    m80_cbor_kv_uint(w, "touches", s_touches);
    m80_cbor_kv_uint(w, "swallowed", s_swallowed);
    m80_cbor_kv_uint(w, "limit", s_limit);
    m80_cbor_kv_bool(w, "panel_awake", s_panel_awake);
    m80_cbor_kv_bool(w, "paused", ui_display_paused());
    m80_cbor_kv_int(w, "offset_x", pi.offset_x);
    m80_cbor_kv_int(w, "offset_y", pi.offset_y);
    m80_cbor_kv_uint(w, "shift_steps", pi.shift_steps);
    m80_cbor_kv_bool(w, "chrome_hidden", pi.chrome_hidden);
    m80_cbor_kv_bool(w, "ambient", pi.ambient);
    m80_cbor_kv_int(w, "ambient_x", pi.ambient_x);
    m80_cbor_kv_int(w, "ambient_y", pi.ambient_y);
    m80_cbor_kv_text(w, "ambient_text", pi.ambient_text);
    m80_cbor_kv_bool(w, "refreshing", pi.refreshing);
    m80_cbor_kv_uint(w, "refresh_passes", pi.refresh_passes);
    m80_cbor_kv_uint(w, "wd_permille", pi.wd_permille);
    m80_cbor_kv_uint(w, "wd_static_ms", pi.wd_static_ms);
    m80_cbor_kv_uint(w, "wd_fired", pi.wd_fired);
    m80_cbor_kv_uint(w, "brightness_held", power_core_brightness_held());
    m80_cbor_kv_uint(w, "lock_max_us", s_lock_max_us);
    m80_cbor_kv_uint(w, "evt_dropped", s_evt_dropped);
    /* docs/contracts/clock/ "Screen off without a computer": whether the state machine sees a computer linked, the
     * value, the inactivity timers in force (null: none) and the Screen off page's caption as drawn ("" while closed) */
    uint32_t dim_s, off_s;
    power_sm_timers(&sm, &dim_s, &off_s);
    m80_cbor_kv_bool(w, "linked", !sm.unlinked);
    m80_cbor_kv_uint(w, "unlinked_off_s", sm.unlinked_off_s);
    m80_cbor_put_text(w, "timer_dim_s");
    if (dim_s) m80_cbor_put_uint(w, dim_s);
    else m80_cbor_put_null(w);
    m80_cbor_put_text(w, "timer_off_s");
    if (off_s) m80_cbor_put_uint(w, off_s);
    else m80_cbor_put_null(w);
    m80_cbor_kv_text(w, "screen_off_caption", power_rows_caption());
    m80_cbor_map_end(w);
    return 0;
}

/* SET dbg.power, test hooks: {"usb": "suspend"|"resume"} (what the USB transport reports, for tests without USB),
 * {"refresh": true} (a manual "clear ghosting" pass while ON), {"lock_max_reset": true} (lock_max_us from 0 again),
 * {"keyboard": {"mode": "awake"|"sleep"|"none",
 * "for_s": uint?}} (what the Settings rows call, with any for_s: power_core_keyboard_override). (The rows' stand-in
 * {"rows": bool} of the power-fw2 lane is gone: its rows are on the real Settings page since the integration.) */
static int set_dbg_power(void *ctx, const m80_msg_t *m, m80_cbor_item_t v, m80_reply_t *r)
{
    (void)ctx;
    (void)m;
    m80_cbor_item_t x, y;
    char s[8];
    bool b;
    if (m80_cbor_type(v) != M80_CBOR_MAP) {
        r->err_msg = "dbg.power: map expected";
        return M80_ERR_BAD_PAYLOAD;
    }
    if (m80_cbor_map_get(v, "keyboard", &x)) {
        uint64_t for_s = 0;
        power_ovr_t o;
        if (m80_cbor_type(x) != M80_CBOR_MAP || !m80_cbor_map_get(x, "mode", &y) ||
            !m80_cbor_get_text_buf(y, s, sizeof s)) {
            r->err_msg = "keyboard: mode";
            return M80_ERR_BAD_PAYLOAD;
        }
        if (strcmp(s, "awake") == 0) o = POWER_OVR_AWAKE;
        else if (strcmp(s, "sleep") == 0) o = POWER_OVR_SLEEP;
        else if (strcmp(s, "none") == 0) o = POWER_OVR_NONE;
        else {
            r->err_msg = "keyboard: mode";
            return M80_ERR_BAD_PAYLOAD;
        }
        if (m80_cbor_map_get(x, "for_s", &y) && (!m80_cbor_get_uint(y, &for_s) || for_s > POWER_KB_MAX_FOR_S)) {
            r->err_msg = "keyboard: for_s";
            return M80_ERR_BAD_PAYLOAD;
        }
        power_core_keyboard_override(o, (uint32_t)for_s);
    }
    if (m80_cbor_map_get(v, "usb", &x)) {
        if (!m80_cbor_get_text_buf(x, s, sizeof s) || (strcmp(s, "suspend") != 0 && strcmp(s, "resume") != 0)) {
            r->err_msg = "usb: suspend|resume";
            return M80_ERR_BAD_PAYLOAD;
        }
        power_usb_bus_event(strcmp(s, "suspend") == 0);
    }
    if (m80_cbor_map_get(v, "refresh", &x) && m80_cbor_get_bool(x, &b) && b) power_refresh_request();
    if (m80_cbor_map_get(v, "lock_max_reset", &x) && m80_cbor_get_bool(x, &b) && b) s_lock_max_us = 0;
    return 0;
}
M80_SETTING(dbg_power, .key = "dbg.power", .get = get_dbg_power, .set = set_dbg_power);

/* GET / SET dbg.panel_sleep {"on": bool}: the board's display-off path also sends DCS display off + sleep in (default
 * off: backlight only). Run time only, never persisted; takes effect at the next OFF (a panel already asleep wakes the
 * way it was put to sleep). */
static int get_dbg_panel_sleep(void *ctx, const m80_msg_t *m, m80_reply_t *r)
{
    (void)ctx;
    (void)m;
    m80_cbor_map_begin(&r->w);
    m80_cbor_kv_bool(&r->w, "on", board_display_dcs_sleep());
    m80_cbor_map_end(&r->w);
    return 0;
}

static int set_dbg_panel_sleep(void *ctx, const m80_msg_t *m, m80_cbor_item_t v, m80_reply_t *r)
{
    (void)ctx;
    (void)m;
    m80_cbor_item_t x;
    bool on;
    if (m80_cbor_type(v) != M80_CBOR_MAP || !m80_cbor_map_get(v, "on", &x) || !m80_cbor_get_bool(x, &on)) {
        r->err_msg = "on: bool expected";
        return M80_ERR_BAD_PAYLOAD;
    }
    board_display_set_dcs_sleep(on);
    return 0;
}
M80_SETTING(dbg_panel_sleep, .key = "dbg.panel_sleep", .get = get_dbg_panel_sleep, .set = set_dbg_panel_sleep);
