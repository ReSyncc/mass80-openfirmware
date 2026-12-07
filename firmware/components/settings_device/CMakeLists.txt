# settings_device -- the keyboard's Settings page and the report of a setting changed on the keyboard
# (docs/contracts/settings-device/; files: settings_device.c). Self-registering: its screen, rows, keys, hooks and GET/SET
# keys register themselves (m80_reg.h, ui_screen.h, sd_rows.h, settings_device.h); nothing outside this directory names it.
#
# m80_component() = idf_component_register() + REQUIRES m80reg + WHOLE_ARCHIVE (firmware/cmake/m80_component.cmake).
# Consumers of the seams (SD_ROW, SD_KEY) REQUIRES settings_device; this component therefore depends on nothing that
# may require it back (the power feature, the theme feature).
include(${CMAKE_CURRENT_LIST_DIR}/../../cmake/m80_component.cmake)
m80_component(
    SRC_DIRS .                  # every .c in this directory (not test_host/, not icons/)
    INCLUDE_DIRS include        # settings_device.h (SD_KEY, portable), sd_rows.h (SD_ROW, LVGL)
    REQUIRES lvgl__lvgl         # sd_rows.h includes lvgl.h
    PRIV_REQUIRES ui appstate services board profile safemode espressif__esp_lvgl_port esp_app_format esp_hw_support
                  esp_timer freertos log
)
