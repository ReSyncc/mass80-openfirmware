# sound -- the firmware half of the sound feature (docs/contracts/sound/): channel 9 (STATE from the computer;
# SET_VOLUME, SET_MUTE, SET_MIC_MUTE to it; the HELLO capability "sound"), the state and the session, the requests with
# their rate limit and 1 s confirmation, the failed toasts (sd_rows.h), the entry point and the panel's content on Home
# (home seam H3, home_corner.h), the further rows' registry (seam S2, include/sound_panel.h), the level bar, the
# glyphs and their generator (icons/gen_icons.py), dbg.sound. Self-registering: nothing outside this directory names it.
#
# m80_component() = idf_component_register() + REQUIRES m80reg + WHOLE_ARCHIVE (firmware/cmake/m80_component.cmake).
# Portable (host-tested, test_host/host.mk): sound_core.c sound_chan.c sound_icons.c. Device only: sound_esp.c (the
# ops, the hooks, dbg.sound), sound_ui.c (LVGL: the entry point, the panel, dbg.sound's frame), sound_hud.c (the level
# bar), sound_rows.c (the row registry), sound_test.c (test builds only, Kconfig M80_SOUND_TEST).
include(${CMAKE_CURRENT_LIST_DIR}/../../cmake/m80_component.cmake)
m80_component(
    SRC_DIRS .                  # every .c in this directory (not test_host/, not icons/)
    INCLUDE_DIRS include        # sound_panel.h (SOUND_ROW, seam S2; includes lvgl.h and home_widget.h)
    REQUIRES home settings_device power appstate ui m80link
    PRIV_REQUIRES services espressif__esp_lvgl_port esp_timer freertos log
)
