/*
 * LDO channel 4 (VO4) at a fixed 3.3 V: the SD card's supply and, inferred, the pad supply of GPIO39-48 -- so the
 * M-Panel contacts too (board_pins.h). The vendor's SD init acquires it the same way (esp_ldo_acquire_channel,
 * chan 4, 3300 mV, not adjustable) and never lets go; here the safe-mode decision acquires it first, and the SD card
 * and the pogo reader find it on. The ESP-IDF LDO driver only counts references; a channel acquired as
 * non-adjustable cannot be acquired as adjustable by anyone else -- which is why board_sd.c no longer uses
 * sd_pwr_ctrl (it asks for an adjustable channel), exactly like the vendor.
 */
#include "board.h"
#include "esp_ldo_regulator.h"
#include "freertos/FreeRTOS.h"

static esp_ldo_channel_handle_t s_vo4;
static portMUX_TYPE s_lock = portMUX_INITIALIZER_UNLOCKED;

esp_err_t board_ldo_vo4_acquire(void)
{
    portENTER_CRITICAL(&s_lock);
    const bool have = s_vo4 != NULL;
    portEXIT_CRITICAL(&s_lock);
    if (have) return ESP_OK;
    const esp_ldo_channel_config_t cfg = { .chan_id = BOARD_SD_LDO_CHAN, .voltage_mv = BOARD_SD_LDO_MV };
    esp_ldo_channel_handle_t h = NULL;
    const esp_err_t err = esp_ldo_acquire_channel(&cfg, &h);
    if (err != ESP_OK) return err;
    portENTER_CRITICAL(&s_lock);
    const bool first = s_vo4 == NULL;
    if (first) s_vo4 = h;
    portEXIT_CRITICAL(&s_lock);
    if (!first) esp_ldo_release_channel(h);       /* lost a race: the channel stays on through the other handle */
    return ESP_OK;
}
