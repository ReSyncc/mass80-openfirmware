# m80_component(<idf_component_register arguments>)
#
# Declares an m80fw component that registers channels, settings, hooks or screens through m80_reg.h /
# ui_screen.h. Same arguments as idf_component_register(); on top of them it
#   - adds m80reg to REQUIRES (the registration macros and the m80_link.h types),
#   - links the component WHOLE_ARCHIVE: its registrations are constructors in objects nothing else references,
#     which the linker would otherwise drop from the static library, and
#   - makes the build re-glob SRC_DIRS (CONFIGURE_DEPENDS), so a source file added later is picked up by the next
#     incremental build instead of silently missing (with its registrations).
#
# Usage, in firmware/components/<name>/CMakeLists.txt:
#
#   include(${CMAKE_CURRENT_LIST_DIR}/../../cmake/m80_component.cmake)
#   m80_component(SRC_DIRS . PRIV_REQUIRES log)
#
# Each component includes this file itself, by relative path: ESP-IDF first evaluates every component's
# CMakeLists.txt in a separate script-mode pass (tools/cmake/scripts/component_get_requirements.cmake) where
# nothing from the project's top-level CMakeLists.txt is defined. A macro (not a function) so that what
# idf_component_register() sets for the caller (COMPONENT_LIB, ...) lands in the component's scope.
macro(m80_component)
    cmake_parse_arguments(_m80c "" "" "REQUIRES;SRC_DIRS" ${ARGN})
    if(NOT CMAKE_SCRIPT_MODE_FILE)
        foreach(_m80c_dir ${_m80c_SRC_DIRS})
            file(GLOB _m80c_unused CONFIGURE_DEPENDS "${CMAKE_CURRENT_LIST_DIR}/${_m80c_dir}/*.c"
                 "${CMAKE_CURRENT_LIST_DIR}/${_m80c_dir}/*.cpp" "${CMAKE_CURRENT_LIST_DIR}/${_m80c_dir}/*.S")
        endforeach()
    endif()
    if(_m80c_SRC_DIRS)
        idf_component_register(${_m80c_UNPARSED_ARGUMENTS} SRC_DIRS ${_m80c_SRC_DIRS}
                               REQUIRES ${_m80c_REQUIRES} m80reg WHOLE_ARCHIVE)
    else()
        idf_component_register(${_m80c_UNPARSED_ARGUMENTS} REQUIRES ${_m80c_REQUIRES} m80reg WHOLE_ARCHIVE)
    endif()
endmacro()
