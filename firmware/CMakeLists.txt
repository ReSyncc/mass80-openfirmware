cmake_minimum_required(VERSION 3.16)

# Third-party components -- LVGL 9.2.2, esp_lvgl_port 2.7.0, esp_lcd_st7701 1.1.5, esp_lcd_touch 1.2.1,
# esp_lcd_touch_ft5x06 1.1.0, esp_tinyusb 1.7.6, tinyusb 0.19 -- are the versions the stock firmware was matched
# against (re/FINDINGS.md). They are vendored once under ref/components and shared, so builds are offline.
set(EXTRA_COMPONENT_DIRS "${CMAKE_CURRENT_LIST_DIR}/../ref/components")

# Build main plus every component directory under components/ (a feature is one such directory, see
# cmake/m80_component.cmake); of everything else -- ESP-IDF and ref/components -- only what those require.
# CONFIGURE_DEPENDS: a directory added later (a merged feature) makes the next build re-run CMake by itself.
file(GLOB _m80_component_dirs LIST_DIRECTORIES true CONFIGURE_DEPENDS "${CMAKE_CURRENT_LIST_DIR}/components/*")
set(COMPONENTS main)
foreach(_dir ${_m80_component_dirs})
    if(EXISTS "${_dir}/CMakeLists.txt")
        get_filename_component(_name "${_dir}" NAME)
        list(APPEND COMPONENTS ${_name})
    endif()
endforeach()

# The firmware version, MAJOR.MINOR.PATCH (docs/ARCHITECTURE.md "Firmware versions"): THE one place it is set. The app
# descriptor carries it, and everything that shows or reports it reads it from there (esp_app_get_description()):
# HELLO / INFO "fw_ver", the first start-up line, the start-up and safe-mode screens, Settings > About. PATCH up for an
# image flashed to hardware that only fixes things, MINOR for one that adds features (a wave), MAJOR 0 until 1.0.
set(PROJECT_VER "0.4.0")

include($ENV{IDF_PATH}/tools/cmake/project.cmake)
project(m80fw)

# The real unit has 8 MB of flash and the vendor partition table (docs/contracts/safemode "Flash geometry"). An
# sdkconfig generated before sdkconfig.defaults said so keeps its old value: refuse to build an image with a wrong
# flash-size header rather than produce one silently.
if(NOT CONFIG_ESPTOOLPY_FLASHSIZE STREQUAL "8MB")
    message(FATAL_ERROR "flash size is ${CONFIG_ESPTOOLPY_FLASHSIZE}, the MASS80 has 8MB: this sdkconfig predates "
                        "sdkconfig.defaults' setting -- delete it (firmware/sdkconfig or build-*/sdkconfig) and rebuild")
endif()
