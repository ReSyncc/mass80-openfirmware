# @name@ -- firmware side of the @name@ feature (docs/contracts/@name@/). A self-registering component: its channel,
# GET/SET keys, hooks and screens register themselves (m80_reg.h, ui_screen.h); nothing outside this directory
# names it, and firmware/CMakeLists.txt builds every directory under components/.
#
# m80_component() = idf_component_register() + REQUIRES m80reg + WHOLE_ARCHIVE (firmware/cmake/m80_component.cmake).
include(${CMAKE_CURRENT_LIST_DIR}/../../cmake/m80_component.cmake)
m80_component(
    SRC_DIRS .                  # every .c in this directory (not test_host/); re-run the build after adding files
    # INCLUDE_DIRS include      # public headers, if another component uses this one
    # REQUIRES ui               # UI_SCREEN, ui_screen.h
    # PRIV_REQUIRES services appstate board log esp_timer   # hello_codec.h (M80_ON_HELLO), appstate, ESP_LOGx, ...
)
