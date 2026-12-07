# imaging -- the Home background on the device (docs/contracts/imaging/ "On the device: the Home background"):
# imaging.h (seam S3: the background object behind Home, image files for the media cover), the loader task reading the
# card into two PSRAM buffers, commits, theme-fw's wallpaper selection followed every 250 ms, and dbg.imaging.
# A self-registering component: nothing outside this directory names it (consumers REQUIRES imaging).
#
# m80_component() = idf_component_register() + REQUIRES m80reg + WHOLE_ARCHIVE (firmware/cmake/m80_component.cmake).
# Portable (host-tested, test_host/host.mk): imaging_file.c imaging_core.c. Device only: imaging_esp.c (the ops, the
# loader task, the LVGL image object and timer, imaging.h, dbg.imaging's registration).
include(${CMAKE_CURRENT_LIST_DIR}/../../cmake/m80_component.cmake)
m80_component(
    SRC_DIRS .
    INCLUDE_DIRS include        # imaging.h (includes lvgl.h)
    REQUIRES ui                 # lvgl.h, UI_REFRESH_MS (ui_screen.h)
    PRIV_REQUIRES theme board espressif__esp_lvgl_port heap freertos esp_timer log vfs
)
