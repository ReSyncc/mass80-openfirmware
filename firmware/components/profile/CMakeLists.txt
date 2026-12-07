# profile -- firmware side of the multi-computer profiles feature (docs/contracts/profiles/): the per-computer profile
# store on the SD card (atomic replacement, boot recovery, eviction), activation and the PROFILE_SECTION seam
# (include/profile.h: consumers REQUIRES profile), channel 7 (cap "profile") and dbg.profile. Self-registering
# (m80_reg.h); nothing outside this directory names it.
#
# profile.c, profile_chan.c and profile_store.c are portable and host-tested (test_host/); profile_esp.c (FatFs,
# mbedTLS, clock, lock) is ESP-IDF only. The store uses the files component's filesystem interface (files_core.h).
include(${CMAKE_CURRENT_LIST_DIR}/../../cmake/m80_component.cmake)
m80_component(
    SRC_DIRS .
    INCLUDE_DIRS include
    PRIV_REQUIRES files services appstate board boot fatfs mbedtls esp_timer freertos log
)
