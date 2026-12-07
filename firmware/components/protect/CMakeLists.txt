# protect -- screen protection (docs/DESIGN-sleep.md "Display protection"): pixel shift, chrome auto-hide, the
# ambient clock screen, the refresh pass and the static-content watchdog. Driven by the power component.
#
# Portable (host-tested, test_host/host.mk): protect_core.c. Device only (LVGL): protect_ui.c.
include(${CMAKE_CURRENT_LIST_DIR}/../../cmake/m80_component.cmake)
m80_component(
    SRC_DIRS .
    INCLUDE_DIRS include
    PRIV_REQUIRES ui board appstate clock lvgl__lvgl esp_mm esp_timer log
)
