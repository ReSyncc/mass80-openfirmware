# files -- channel 2 (SD card file transfer), docs/protocol/chan-2-files.md and docs/contracts/files/.
# Self-registering (m80_reg.h): the channel (replacing the services stub, cap "files"), a boot hook, a HELLO hook and
# the dbg.files key. files_path.c / files_core.c are portable and host-tested (test_host/); files_esp.c (worker task)
# and files_fatfs.c (FatFs + mbedTLS backends) are ESP-IDF only.
include(${CMAKE_CURRENT_LIST_DIR}/../../cmake/m80_component.cmake)
m80_component(
    SRC_DIRS .
    INCLUDE_DIRS include
    REQUIRES m80link
    PRIV_REQUIRES board fatfs mbedtls esp_timer esp_hw_support freertos log
)
