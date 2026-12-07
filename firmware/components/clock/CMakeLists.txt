# clock -- time that survives restarts and the keyboard-wide 12-hour setting (docs/contracts/clock/). A
# self-registering component: its boot hook, control keys and Settings rows register themselves (m80_reg.h,
# sd_rows.h); svc_control.c reaches clock_on_time_set() / clock_info() through weak references (seam CK2), and Home and
# the ambient clock use clock.h (seam CK1).
#
# m80_component() = idf_component_register() + REQUIRES m80reg + WHOLE_ARCHIVE (firmware/cmake/m80_component.cmake).
# Portable (host-tested, test_host/host.mk): clock_core.c. Device only: clock_esp.c (RTC memory, the LP timer, the
# anchor timer, NVS, control keys), clock_rows.c (the Settings rows, LVGL).
include(${CMAKE_CURRENT_LIST_DIR}/../../cmake/m80_component.cmake)
m80_component(
    SRC_DIRS .                  # every .c in this directory (not test_host/)
    INCLUDE_DIRS include        # clock.h (seam CK1; includes m80_cbor.h)
    REQUIRES m80link            # m80_cbor.h in clock.h
    PRIV_REQUIRES appstate safemode settings_device ui lvgl__lvgl nvs_flash esp_timer esp_hw_support esp_rom soc hal
                  log freertos
)
