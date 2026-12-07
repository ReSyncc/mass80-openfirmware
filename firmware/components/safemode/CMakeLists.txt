# safemode -- flash fail-safe (docs/contracts/safemode/, trigger 3 per docs/contracts/hw-align/): the RTC boot record
# and the start-up decision, the early call at the top of app_main, the safe-mode loop and screen, watchdog
# subscriptions and boot confirmation (with the M-Panel trigger's arming), and every deliberate restart
# (control.REBOOT normal / safe / bootloader).
#
# m80_component() = idf_component_register() + REQUIRES m80reg + WHOLE_ARCHIVE (firmware/cmake/m80_component.cmake).
# Portable (host-tested, test_host/host.mk): safemode_core.c, safemode_nvs.c. Device only: safemode_esp.c,
# safemode_ui.c, safemode_usb.c, safemode_home.c (trigger 5, the home hold, on the normal start's touch input) and
# safemode_cue.c (its cue on Home, design/components/keyboard/hold-cue.md).
# ui: ui_tokens.h, the UI_FIXED_* colours of the safe-mode screen, ui_home_shown() for the home hold and, for its cue,
# the UI core's widgets and shared token styles (ui_box, ui_label, ui_style_*: the only ui code it calls, on the normal
# start). protect: protect_refresh_running() for the home hold.
# esp_partition: the read-only look at the NVS partition early in the boot; nvs_flash: arming at confirmation.
include(${CMAKE_CURRENT_LIST_DIR}/../../cmake/m80_component.cmake)
m80_component(
    SRC_DIRS .
    INCLUDE_DIRS include
    PRIV_REQUIRES board driver esp_driver_gpio esp_lcd lvgl__lvgl espressif__esp_lvgl_port esp_timer esp_hw_support
                  esp_app_format esp_partition nvs_flash hal soc log freertos ui protect
)
