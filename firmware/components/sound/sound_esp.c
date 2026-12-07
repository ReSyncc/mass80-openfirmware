/*
 * sound on the device (docs/contracts/sound/README.md "On the keyboard"): the ops under sound_core (sound_core.h) --
 * the lock, the clock, the link state, the SET_* requests over the link, the failed toast (sd_toast), the level bar's
 * context (the panel open, power_core_state(), the pager started) -- and the registrations: the boot hook, the HELLO
 * hook, the link tick, GET / SET dbg.sound.
 *
 * Tasks: the boot hook on the main task (M80_PHASE_SETTINGS, before the UI and the link); STATE (sound_chan.c), HELLO,
 * the tick, the answers and the GET on the link task; the SET marshals to the LVGL task through the LVGL lock. The
 * core's lock is a leaf (a static FreeRTOS mutex). Safe mode starts no component: none of this runs there.
 */
#include <string.h>
#include "appstate.h"
#include "esp_log.h"
#include "esp_lvgl_port.h"
#include "esp_timer.h"
#include "freertos/FreeRTOS.h"
#include "freertos/semphr.h"
#include "hello_codec.h"
#include "home_corner.h"
#include "m80_link.h"
#include "m80_reg.h"
#include "power_core.h"
#include "sd_rows.h"
#include "sound_core.h"
#include "sound_ui.h"

static const char *TAG = "sound";

static SemaphoreHandle_t s_mu;
static StaticSemaphore_t s_mu_buf;

static void lock(void)
{
    if (s_mu) xSemaphoreTake(s_mu, portMAX_DELAY);
}

static void unlock(void)
{
    if (s_mu) xSemaphoreGive(s_mu);
}

static uint32_t now_ms(void) { return (uint32_t)(esp_timer_get_time() / 1000); }

static bool linked(void) { return appstate_linked(); }

static void on_answer(void *ctx, int kind, const uint8_t *payload, size_t plen)
{
    sound_core_answer((uint32_t)(uintptr_t)ctx, kind, payload, plen); /* (link task) */
}

static int request(uint16_t method, const uint8_t *payload, size_t n, uint32_t timeout_ms, uint32_t token)
{
    m80_link_t *l = m80_reg_link();
    if (!l) return -1;
    return m80_link_request(l, SOUND_CHAN, method, payload, n, timeout_ms, on_answer, (void *)(uintptr_t)token);
}

/* "<Label> failed: <reason>": the toast takes the box; the level bar leaves through settings-device's show hook
 * (sound_hud.c) in the frame the toast is drawn, so the toast replaces it in place as any other component's does */
static void toast(const char *text) { sd_toast(SD_TOAST_FAILED, text); }

static void lb_ctx(sound_lb_ctx_t *c)
{
    c->panel_open = sound_ui_panel_open();
    switch (power_core_state()) {
    case POWER_DIM: c->display = SOUND_DISPLAY_DIM; break;
    case POWER_OFF: c->display = SOUND_DISPLAY_OFF; break;
    case POWER_AMBIENT: c->display = SOUND_DISPLAY_AMBIENT; break;
    default: c->display = SOUND_DISPLAY_ON; break;
    }
    char screen[24] = "";
    c->pager_started = appstate_get_ui_text("screen", screen, sizeof screen) && screen[0];
}

static const sound_ops_t OPS = {
    .lock = lock,
    .unlock = unlock,
    .now_ms = now_ms,
    .linked = linked,
    .request = request,
    .toast = toast,
    .lb_ctx = lb_ctx,
};

/* ------------------------------------------------------------------------------------------------ hooks */

static void sound_boot(m80_link_t *link)
{
    (void)link;
    s_mu = xSemaphoreCreateMutexStatic(&s_mu_buf);
    sound_core_init(&OPS);
    ESP_LOGI(TAG, "channel 9 ready (capability \"sound\")");
}
M80_INIT(sound_boot, M80_PHASE_SETTINGS, 1000, sound_boot);

/* Every HELLO (a new session, another computer): this computer's state goes (no entry point, no level bar until the
 * next STATE); what waits is dropped and late answers are ignored. The panel closes (sound_ui.c sees the session). */
static void sound_hello(m80_link_t *link, const struct m80_hello_req *req)
{
    (void)link, (void)req;
    sound_core_hello();
}
M80_ON_HELLO(sound_hello, 1000, sound_hello);

/* The link task, at most every M80_TICK_MS: link loss discards the state; 1 s without an answer fails; waiting values
 * go out (per method one in flight). */
static void sound_tick(m80_link_t *link, uint32_t now)
{
    (void)link, (void)now;
    sound_core_tick();
}
M80_TICK(sound_tick, 1000, sound_tick);

/* ------------------------------------------------------------------------------------------------ dbg.sound */

static int get_dbg_sound(void *ctx, const m80_msg_t *m, m80_reply_t *r)
{
    (void)ctx, (void)m;
    sound_core_dbg(&r->w);
    return 0;
}

static bool opt_bool(m80_cbor_item_t map, const char *key, bool *has, bool *v, const char **bad)
{
    m80_cbor_item_t it;
    *has = m80_cbor_map_get(map, key, &it);
    if (!*has) return true;
    if (m80_cbor_get_bool(it, v)) return true;
    *bad = key;
    return false;
}

/* SET dbg.sound {"entry"?: bool, "panel"?: bool, "on_image"?: bool}: the entry point's target alone at its place and/or
 * the panel's content in a widget-panel body at 16, 132, on a full-screen frame on lv_layer_top() (color.bg, or a
 * black backdrop with the on-image look); a tap on the target toggles the panel. */
static int set_dbg_sound(void *ctx, const m80_msg_t *m, m80_cbor_item_t value, m80_reply_t *r)
{
    (void)ctx, (void)m;
    bool he, e = false, hp, p = false, hi, img = false;
    const char *bad = NULL;
    if (m80_cbor_type(value) != M80_CBOR_MAP) {
        r->err_msg = "a map";
        return M80_ERR_BAD_PAYLOAD;
    }
    if (!opt_bool(value, "entry", &he, &e, &bad) || !opt_bool(value, "panel", &hp, &p, &bad) ||
        !opt_bool(value, "on_image", &hi, &img, &bad)) {
        r->err_msg = bad;
        return M80_ERR_BAD_PAYLOAD;
    }
    if (!lvgl_port_lock(1000)) return M80_ERR_BUSY;
    sound_ui_dbg(he, e, hp, p, hi, img);
    lvgl_port_unlock();
    return 0; /* reply {} */
}
M80_SETTING(dbg_sound, .key = "dbg.sound", .get = get_dbg_sound, .set = set_dbg_sound);
