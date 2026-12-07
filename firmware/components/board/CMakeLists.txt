idf_component_register(
    SRCS board_display.c board_backlight.c board_touch.c board_lvgl.c board_sd.c board_pogo.c board_usb.c board_ldo.c
    INCLUDE_DIRS include
    REQUIRES esp_lcd lvgl__lvgl espressif__esp_lcd_touch
    PRIV_REQUIRES driver esp_driver_gpio esp_driver_ledc esp_driver_sdmmc sdmmc fatfs vfs esp_hw_support esp_rom
                  espressif__esp_lcd_st7701 espressif__esp_lcd_touch_ft5x06 espressif__esp_lvgl_port
)
