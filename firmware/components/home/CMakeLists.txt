# home -- the Home screen (docs/contracts/home/): the layouts, the clock, the date, the computer chip, the widget
# registry and its stacking (seam H1, include/home_widget.h), the stats strip, the corner item and its panel (seam H3,
# include/home_corner.h), the profile section home.cbor, the background asked of imaging, dbg.home and dbg.home_act.
# A self-registering component (UI_SCREEN, HOME_WIDGET, PROFILE_SECTION, M80_SETTING, M80_INIT, UI_ON_THEME): nothing
# outside this directory names it; media-fw and sound-fw plug into its seams (REQUIRES home).
#
# m80_component() = idf_component_register() + REQUIRES m80reg + WHOLE_ARCHIVE (firmware/cmake/m80_component.cmake).
# Portable (host-tested, test_host/host.mk): home_core.c. LVGL / ESP-IDF: screen_home.c, home_strip.c, home_esp.c,
# home_test.c (test builds only, Kconfig M80_HOME_TEST) -- emulator tests, tests/test_m80fw_home*.py.
include(${CMAKE_CURRENT_LIST_DIR}/../../cmake/m80_component.cmake)
m80_component(
    SRC_DIRS .
    INCLUDE_DIRS include        # home_widget.h, home_corner.h (include lvgl.h)
    REQUIRES ui appstate imaging profile stats m80link
    PRIV_REQUIRES clock power board espressif__esp_lvgl_port esp_timer freertos vfs log
)
