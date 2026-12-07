#include "board.h"
#include "esp_check.h"
#include "esp_lvgl_port.h"

static const char *TAG = "board.lvgl";

esp_err_t board_lvgl_start(esp_lcd_panel_io_handle_t io, esp_lcd_panel_handle_t panel,
                           esp_lcd_touch_handle_t touch, lv_display_t **out)
{
    lvgl_port_cfg_t port_cfg = ESP_LVGL_PORT_INIT_CONFIG();
    port_cfg.task_stack = 8192;
    port_cfg.task_priority = 4;
    ESP_RETURN_ON_ERROR(lvgl_port_init(&port_cfg), TAG, "lvgl port");

    const lvgl_port_display_cfg_t disp_cfg = {
        .io_handle = io,
        .panel_handle = panel,
        .buffer_size = BOARD_LCD_H_RES * 60,      /* 60-line partial buffers in internal RAM */
        .double_buffer = true,
        .hres = BOARD_LCD_H_RES,
        .vres = BOARD_LCD_V_RES,
        .monochrome = false,
        .color_format = LV_COLOR_FORMAT_RGB565,
        .rotation = { .swap_xy = false, .mirror_x = false, .mirror_y = false },
        .flags = { .buff_dma = true, .buff_spiram = false, .sw_rotate = false, .swap_bytes = false },
    };
    const lvgl_port_display_dsi_cfg_t dsi_cfg = { .flags.avoid_tearing = false };
    lv_display_t *disp = lvgl_port_add_disp_dsi(&disp_cfg, &dsi_cfg);
    ESP_RETURN_ON_FALSE(disp, ESP_FAIL, TAG, "add display");

    if (touch) {
        const lvgl_port_touch_cfg_t touch_cfg = { .disp = disp, .handle = touch };
        ESP_RETURN_ON_FALSE(lvgl_port_add_touch(&touch_cfg), ESP_FAIL, TAG, "add touch");
    }
    *out = disp;
    return ESP_OK;
}
