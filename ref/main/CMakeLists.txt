idf_component_register(SRCS "main.c"
    INCLUDE_DIRS "."
    REQUIRES esp_lcd esp_driver_jpeg esp_driver_ledc esp_driver_i2c driver esp_driver_gpio
             esp_driver_uart esp_driver_usb_serial_jtag esp_driver_sdmmc sdmmc fatfs vfs
             nvs_flash esp_psram espcoredump app_update json mbedtls esp_timer pthread
             esp_hw_support esp_mm usb esp_ringbuf esp_partition spi_flash heap log
             lvgl__lvgl espressif__esp_lvgl_port espressif__esp_tinyusb espressif__tinyusb
             espressif__esp_lcd_st7701 espressif__esp_lcd_touch_ft5x06 espressif__esp_lcd_touch)
# Force-link a broad list of API symbols (missing names are silently ignored by ld).
set(UNDEFS "${CMAKE_CURRENT_LIST_DIR}/undefs.txt")
if(NOT "$ENV{REF_UNDEFS}" STREQUAL "")
    set(UNDEFS "$ENV{REF_UNDEFS}")
endif()
target_link_options(${COMPONENT_LIB} INTERFACE "-Wl,@${UNDEFS}")
