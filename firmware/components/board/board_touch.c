#include "board.h"
#include "driver/i2c.h"              /* legacy driver: the one the stock firmware (and emu/ I2C model) uses */
#include "esp_check.h"
#include "esp_lcd_panel_io.h"
#include "esp_lcd_touch_ft5x06.h"

static const char *TAG = "board.touch";

esp_err_t board_touch_init(esp_lcd_touch_handle_t *out) { return board_touch_init_ex(out, true); }

esp_err_t board_touch_init_ex(esp_lcd_touch_handle_t *out, bool reset)
{
    const i2c_config_t i2c_cfg = {
        .mode = I2C_MODE_MASTER,
        .sda_io_num = BOARD_TOUCH_SDA_GPIO,
        .scl_io_num = BOARD_TOUCH_SCL_GPIO,
        .sda_pullup_en = GPIO_PULLUP_ENABLE,
        .scl_pullup_en = GPIO_PULLUP_ENABLE,
        .master.clk_speed = BOARD_TOUCH_I2C_HZ,
    };
    ESP_RETURN_ON_ERROR(i2c_param_config(BOARD_TOUCH_I2C_PORT, &i2c_cfg), TAG, "i2c config");
    ESP_RETURN_ON_ERROR(i2c_driver_install(BOARD_TOUCH_I2C_PORT, I2C_MODE_MASTER, 0, 0, 0), TAG, "i2c install");

    esp_lcd_panel_io_handle_t io;
    esp_lcd_panel_io_i2c_config_t io_cfg = ESP_LCD_TOUCH_IO_I2C_FT5x06_CONFIG();
    io_cfg.dev_addr = BOARD_TOUCH_I2C_ADDR;
    ESP_RETURN_ON_ERROR(esp_lcd_new_panel_io_i2c((uint32_t)BOARD_TOUCH_I2C_PORT, &io_cfg, &io), TAG, "touch io");

    /* RSTN = GPIO22, active low, as in the vendor build: the driver pulses it (one tick low, one tick before the first
     * register write) before it addresses the controller (FINDINGS 10.2 (b) / (f)) */
    const esp_lcd_touch_config_t tp_cfg = {
        .x_max = BOARD_LCD_H_RES,
        .y_max = BOARD_LCD_V_RES,
        .rst_gpio_num = reset ? BOARD_TOUCH_RST_GPIO : GPIO_NUM_NC,
        .int_gpio_num = -1, /* polled; see BOARD_TOUCH_INT_GPIO */
        .levels = { .reset = 0, .interrupt = 0 },
        .flags = { .swap_xy = 0, .mirror_x = 0, .mirror_y = 0 },
    };
    ESP_RETURN_ON_ERROR(esp_lcd_touch_new_i2c_ft5x06(io, &tp_cfg, out), TAG, "FT5x06");
    return ESP_OK;
}
