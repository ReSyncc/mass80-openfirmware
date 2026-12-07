/*
 * Backlight PWM + the brightness arbiter: the duty is min(user level, limit). The user level is the `brightness`
 * setting (board_backlight_set); the limit belongs to the power feature (dim / off / ramps). Any task.
 */
#include "board.h"
#include "driver/ledc.h"
#include "esp_check.h"
#include "freertos/FreeRTOS.h"
#include "freertos/semphr.h"

static const char *TAG = "board.bl";
#define BL_MAX_DUTY ((1u << BOARD_BL_DUTY_BITS) - 1)

static uint32_t s_duty;
static uint8_t s_user, s_limit = 100;
static SemaphoreHandle_t s_mu;

esp_err_t board_backlight_init(void)
{
    const ledc_timer_config_t timer = {
        .speed_mode = LEDC_LOW_SPEED_MODE,
        .duty_resolution = (ledc_timer_bit_t)BOARD_BL_DUTY_BITS,
        .timer_num = (ledc_timer_t)BOARD_BL_LEDC_TIMER,
        .freq_hz = BOARD_BL_FREQ_HZ,
        .clk_cfg = LEDC_AUTO_CLK,
    };
    ESP_RETURN_ON_ERROR(ledc_timer_config(&timer), TAG, "timer");
    const ledc_channel_config_t ch = {
        .gpio_num = BOARD_BL_GPIO,
        .speed_mode = LEDC_LOW_SPEED_MODE,
        .channel = (ledc_channel_t)BOARD_BL_LEDC_CHANNEL,
        .timer_sel = (ledc_timer_t)BOARD_BL_LEDC_TIMER,
        .duty = 0,
        .hpoint = 0,
    };
    ESP_RETURN_ON_ERROR(ledc_channel_config(&ch), TAG, "channel");
    s_duty = 0;
    if (!s_mu) s_mu = xSemaphoreCreateMutex();
    ESP_RETURN_ON_FALSE(s_mu, ESP_ERR_NO_MEM, TAG, "mutex");
    return ESP_OK;
}

/* min(user, limit) -> LEDC; called with s_mu held */
static esp_err_t apply(void)
{
    const uint8_t percent = s_user < s_limit ? s_user : s_limit;
    const uint32_t duty = (BL_MAX_DUTY * percent + 50) / 100;
    ESP_RETURN_ON_ERROR(ledc_set_duty(LEDC_LOW_SPEED_MODE, (ledc_channel_t)BOARD_BL_LEDC_CHANNEL, duty), TAG, "duty");
    ESP_RETURN_ON_ERROR(ledc_update_duty(LEDC_LOW_SPEED_MODE, (ledc_channel_t)BOARD_BL_LEDC_CHANNEL), TAG, "update");
    s_duty = duty;
    return ESP_OK;
}

static esp_err_t set_level(uint8_t *level, uint8_t percent)
{
    if (percent > 100) percent = 100;
    if (s_mu) xSemaphoreTake(s_mu, portMAX_DELAY);
    *level = percent;
    esp_err_t err = apply();
    if (s_mu) xSemaphoreGive(s_mu);
    return err;
}

esp_err_t board_backlight_set(uint8_t percent) { return set_level(&s_user, percent); }
esp_err_t board_backlight_set_limit(uint8_t percent) { return set_level(&s_limit, percent); }
uint8_t board_backlight_limit(void) { return s_limit; }
uint32_t board_backlight_duty(void) { return s_duty; }
