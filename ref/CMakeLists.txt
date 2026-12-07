cmake_minimum_required(VERSION 3.16)
# Reference project used only to obtain symbolised code for matching against
# the stripped smartKeyboard firmware.  Never meant to be flashed.
set(COMPONENTS main)
include($ENV{IDF_PATH}/tools/cmake/project.cmake)
# keep relocations in the linked ELF so tools/symmatch.py can mask address fields exactly
idf_build_set_property(LINK_OPTIONS "-Wl,--emit-relocs" APPEND)
project(smartKeyboard)
