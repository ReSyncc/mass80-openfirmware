# theme -- firmware side of the theme feature (docs/contracts/theme/): the theme.cbor decoder with every fallback,
# the activation on every profile activation (PROFILE_SECTION, through the theme seam), the neutral-profile theme in
# NVS, keyboard picks and their report (SD_KEY "theme"), the Theme row and its sub-page (SD_ROW), wallpaper keys
# (selection, rotation, cache clean-up; nothing drawn), dbg.theme's provenance and the test hook dbg.theme_act.
# A self-registering component: nothing outside this directory names it (m80_reg.h).
#
# m80_component() = idf_component_register() + REQUIRES m80reg + WHOLE_ARCHIVE (firmware/cmake/m80_component.cmake).
# Portable (host-tested, test_host/host.mk): theme_section.c theme_image.c theme_core.c.
# Device only: theme_esp.c (ops, hooks, dbg.theme_act), theme_picker.c (LVGL: the row, the picker, dbg.theme_page).
include(${CMAKE_CURRENT_LIST_DIR}/../../cmake/m80_component.cmake)
m80_component(
    SRC_DIRS .
    INCLUDE_DIRS include        # theme_wallpaper.h: the wallpaper selection, for imaging-fw (theme amendment T2)
    REQUIRES m80link profile settings_device ui
    PRIV_REQUIRES power board lvgl__lvgl espressif__esp_lvgl_port nvs_flash vfs log freertos esp_timer
)
