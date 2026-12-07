# power -- display sleep (docs/contracts/power/, docs/DESIGN-sleep.md): the device state machine, channel 6, policy
# in NVS, the actuator (backlight via the brightness arbiter, panel sleep, rendering pause) and the touch / USB
# hooks. A self-registering component: nothing outside this directory names it (m80_reg.h).
#
# m80_component() = idf_component_register() + REQUIRES m80reg + WHOLE_ARCHIVE (firmware/cmake/m80_component.cmake).
# Portable (host-tested, test_host/host.mk): power_sm.c power_policy.c power_core.c power_chan.c power_kb.c
# power_unlinked.c (power.unlinked_off_s, docs/contracts/clock/ "Screen off without a computer").
# Device only: power_esp.c, power_rows.c (the Settings rows, SD_ROW: Sleep now, Keep awake, Clear ghosting, Screen off
# and its page).
# Seams it consumes: settings_device (SD_KEY, SD_ROW, SD_ROW_CHOICE, sd_rows_fill, sd_changed, sd_pending, sd_toast),
# appstate (appstate_rx_age_ms, appstate_linked), services (settings_brightness, settings_set_brightness).
include(${CMAKE_CURRENT_LIST_DIR}/../../cmake/m80_component.cmake)
m80_component(
    SRC_DIRS .
    INCLUDE_DIRS include
    REQUIRES m80link protect
    PRIV_REQUIRES services board ui settings_device appstate lvgl__lvgl espressif__esp_lvgl_port nvs_flash esp_timer log
)
