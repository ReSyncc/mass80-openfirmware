/*
 * M-Panel pogo contacts, read the way the vendor firmware reads them (re/FINDINGS.md 10.2 (a)): LDO channel 4 on,
 * selects GPIO46/47/48 push-pull outputs without pulls, mux data GPIO45 an input with its internal pull-down. The
 * vendor only reads seconds after start-up; the first call here waits BOARD_POGO_SETTLE_MS after the set-up.
 * (The safe-mode decision samples the same pins with GPIO register access only: components/safemode.)
 */
#include "board.h"
#include "driver/gpio.h"
#include "esp_log.h"
#include "freertos/FreeRTOS.h"
#include "freertos/task.h"
#include "rom/ets_sys.h"

static const char *TAG = "board.pogo";
static bool s_init;

static void pogo_init(void)
{
    if (board_ldo_vo4_acquire() != ESP_OK) ESP_LOGW(TAG, "LDO 4 unavailable: the contacts may read wrong");
    const gpio_config_t sel = {
        .pin_bit_mask = (1ULL << BOARD_POGO_S0_GPIO) | (1ULL << BOARD_POGO_S1_GPIO) | (1ULL << BOARD_POGO_S2_GPIO),
        .mode = GPIO_MODE_OUTPUT,
    };
    gpio_config(&sel);
    const gpio_config_t in = {
        .pin_bit_mask = 1ULL << BOARD_POGO_MUX_GPIO,
        .mode = GPIO_MODE_INPUT,
        .pull_down_en = GPIO_PULLDOWN_ENABLE,
    };
    gpio_config(&in);
    vTaskDelay(pdMS_TO_TICKS(BOARD_POGO_SETTLE_MS) + 1);
    s_init = true;
}

uint8_t board_pogo_read(void)
{
    if (!s_init) pogo_init();
    uint8_t v = 0;
    for (int ch = 0; ch < 8; ch++) {
        gpio_set_level(BOARD_POGO_S0_GPIO, ch & 1);
        gpio_set_level(BOARD_POGO_S1_GPIO, (ch >> 1) & 1);
        gpio_set_level(BOARD_POGO_S2_GPIO, (ch >> 2) & 1);
        ets_delay_us(20); /* mux settling */
        if (gpio_get_level(BOARD_POGO_MUX_GPIO)) v |= (uint8_t)(1u << ch);
    }
    return v;
}
