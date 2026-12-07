# boot -- the start-up screen and the start-up stages (design/screens/keyboard/boot.md, boot-ring.md): the stage
# registry and its signals (include/boot_stage.h, M80_BOOT_STAGE), the screen drawn before the backlight turns on and
# cut to Home when start-up ends (include/boot.h), the restart look, GET dbg.boot.
#
# m80_component() = idf_component_register() + REQUIRES m80reg + WHOLE_ARCHIVE (firmware/cmake/m80_component.cmake).
# Portable (host-tested, test_host/host.mk): boot_core.c, boot_stages.c. Device only: boot_esp.c, boot_screen.c.
# ui: ui_tokens.h (the built-in themes, sizes, motion), ui_theme_builtin(), ui_font_fixed() and the display layer
# (ui_display_set_covered) -- no theme seam state is read or changed. safemode: safemode_restart_t, the mode
# boot_restarting() takes (boot.h; safemode and services call it by weak reference and do not depend on boot).
include(${CMAKE_CURRENT_LIST_DIR}/../../cmake/m80_component.cmake)
m80_component(
    SRC_DIRS .
    INCLUDE_DIRS include
    REQUIRES ui lvgl__lvgl safemode
    PRIV_REQUIRES espressif__esp_lvgl_port esp_timer esp_app_format esp_rom nvs_flash log freertos esp_hw_support
)
