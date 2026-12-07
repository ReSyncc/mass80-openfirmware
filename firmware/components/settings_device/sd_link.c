/*
 * The device platform under the delivery core (sd_internal.h): the monotonic clock, "linked" and the session's
 * host_id from appstate, CHANGED over the registered link (settings_device.c), the failure toast, and a spinlock
 * for the slot table. Installed at M80_PHASE_SETTINGS, before the UI or the link task can call sd_changed(); also
 * logs the registrations the SD_ROW / SD_KEY registries refused (constructors run before any log).
 */
#include "appstate.h"
#include "esp_log.h"
#include "esp_timer.h"
#include "freertos/FreeRTOS.h"
#include "m80_reg.h"
#include "sd_internal.h"
#include "sd_rows.h"

static const char *TAG = "settings_device";
static portMUX_TYPE s_mux = portMUX_INITIALIZER_UNLOCKED;

static uint32_t now_ms(void *ctx)
{
    (void)ctx;
    return (uint32_t)(esp_timer_get_time() / 1000);
}

static bool linked(void *ctx)
{
    (void)ctx;
    return appstate_linked();
}

static bool host_id(void *ctx, uint8_t out[SD_HOST_ID_LEN])
{
    (void)ctx;
    return appstate_get_host_id(out);
}

static int send(void *ctx, const uint8_t *payload, size_t plen, uint32_t token)
{
    (void)ctx;
    return sd_link_send(NULL, payload, plen, token);
}

static void toast(void *ctx, const char *text)
{
    (void)ctx;
    sd_toast(SD_TOAST_FAILED, text);
}

static void lock(void *ctx)
{
    (void)ctx;
    portENTER_CRITICAL(&s_mux);
}

static void unlock(void *ctx)
{
    (void)ctx;
    portEXIT_CRITICAL(&s_mux);
}

static const sd_ops_t OPS = {
    .now_ms = now_ms, .linked = linked, .host_id = host_id, .send = send, .toast = toast,
    .lock = lock, .unlock = unlock, .ctx = NULL,
};

static void log_conflict(void *ctx, const char *msg)
{
    (void)ctx;
    ESP_LOGE(TAG, "registry conflict: %s", msg);
}

static void settings_device_boot(m80_link_t *link)
{
    (void)link;
    sd_core_set_ops(&OPS);
    sd_conflicts(log_conflict, NULL);
    ESP_LOGI(TAG, "%u report keys", (unsigned)sd_key_count());
}
M80_INIT(settings_device_boot, M80_PHASE_SETTINGS, 100, settings_device_boot);
