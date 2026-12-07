/* Persistent settings in NVS (namespace "m80fw"), and the "brightness" GET/SET key. */
#include "services.h"
#include "appstate.h"
#include "board.h"
#include "hello_codec.h"
#include "m80_reg.h"
#include "esp_check.h"
#include "esp_log.h"
#include "esp_random.h"
#include "nvs.h"
#include "nvs_flash.h"

static const char *TAG = "settings";
#define NS "m80fw"
#define KEY_BRIGHTNESS "brightness"
#define KEY_BOOT_COUNT "boot_count"
#define DEFAULT_BRIGHTNESS 80

static uint8_t s_brightness = DEFAULT_BRIGHTNESS;
static uint32_t s_boot_count;
static uint32_t s_boot_id;

/* PROTOCOL.md "Restart detection": a boot id the host can compare to notice restarts. NVS boot counter (low
 * bits) + hardware RNG (high bits), see m80_boot_id_make(). */
static void init_boot_id(void)
{
    nvs_handle_t h;
    uint32_t n = 0;
    if (nvs_open(NS, NVS_READWRITE, &h) == ESP_OK) {
        nvs_get_u32(h, KEY_BOOT_COUNT, &n);
        n++;
        if (nvs_set_u32(h, KEY_BOOT_COUNT, n) == ESP_OK) nvs_commit(h);
        nvs_close(h);
    } else {
        ESP_LOGW(TAG, "boot counter unavailable; boot id from the RNG only");
    }
    s_boot_count = n;
    s_boot_id = m80_boot_id_make(n, esp_random());
}

esp_err_t settings_init(void)
{
    esp_err_t err = nvs_flash_init();
    if (err == ESP_ERR_NVS_NO_FREE_PAGES || err == ESP_ERR_NVS_NEW_VERSION_FOUND) {
        ESP_LOGW(TAG, "NVS partition needs erase (%s)", esp_err_to_name(err));
        ESP_RETURN_ON_ERROR(nvs_flash_erase(), TAG, "erase");
        err = nvs_flash_init();
    }
    ESP_RETURN_ON_ERROR(err, TAG, "nvs init");

    nvs_handle_t h;
    if (nvs_open(NS, NVS_READONLY, &h) == ESP_OK) {
        uint8_t v;
        if (nvs_get_u8(h, KEY_BRIGHTNESS, &v) == ESP_OK && v <= 100) s_brightness = v;
        nvs_close(h);
    }
    appstate_set_brightness(s_brightness);
    init_boot_id();
    ESP_LOGI(TAG, "brightness %u%%, boot #%lu, boot id 0x%08lx", s_brightness, (unsigned long)s_boot_count,
             (unsigned long)s_boot_id);
    return ESP_OK;
}

uint8_t settings_brightness(void) { return s_brightness; }
uint32_t settings_boot_id(void) { return s_boot_id; }
uint32_t settings_boot_count(void) { return s_boot_count; }

esp_err_t settings_set_brightness(uint8_t pct)
{
    if (pct > 100) return ESP_ERR_INVALID_ARG;
    nvs_handle_t h;
    ESP_RETURN_ON_ERROR(nvs_open(NS, NVS_READWRITE, &h), TAG, "open");
    esp_err_t err = nvs_set_u8(h, KEY_BRIGHTNESS, pct);
    if (err == ESP_OK) err = nvs_commit(h);
    nvs_close(h);
    ESP_RETURN_ON_ERROR(err, TAG, "write");
    s_brightness = pct;
    appstate_set_brightness(pct);
    return ESP_OK;
}

/* ---- GET/SET "brightness" (percent, persisted, applied to the backlight immediately) ---- */
static int get_brightness(void *ctx, const m80_msg_t *m, m80_reply_t *r)
{
    (void)ctx;
    (void)m;
    m80_cbor_put_uint(&r->w, settings_brightness());
    return 0;
}

static int set_brightness(void *ctx, const m80_msg_t *m, m80_cbor_item_t v, m80_reply_t *r)
{
    (void)ctx;
    (void)m;
    uint64_t pct;
    if (!m80_cbor_get_uint(v, &pct) || pct > 100) {
        r->err_msg = "brightness must be 0..100";
        return M80_ERR_BAD_PAYLOAD;
    }
    if (board_backlight_set((uint8_t)pct) != ESP_OK || settings_set_brightness((uint8_t)pct) != ESP_OK)
        return M80_ERR_INTERNAL;
    return 0;
}
M80_SETTING(brightness, .key = "brightness", .get = get_brightness, .set = set_brightness);
