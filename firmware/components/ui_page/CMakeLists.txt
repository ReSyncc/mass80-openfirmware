# ui_page -- the page the keyboard shows now, for the computer (docs/contracts/gaps1/README.md "Row 3", device side):
# control GET "ui.page" (read-only: SET is ERR 4 "unknown key") and the PAGE_SHOWN EVT (control method 9) within 200 ms
# of a change while a session is live. The value is the appstate UI text "screen" the pager already publishes, so no
# core file changes. Self-registering (M80_SETTING, M80_TICK): nothing outside this directory names it.
#
# m80_component() = idf_component_register() + REQUIRES m80reg + WHOLE_ARCHIVE (firmware/cmake/m80_component.cmake).
# Portable (host-tested, test_host/host.mk): ui_page_core.c. Device: ui_page.c (emulator tests,
# tests/test_m80fw_ui_page*.py).
include(${CMAKE_CURRENT_LIST_DIR}/../../cmake/m80_component.cmake)
m80_component(
    SRC_DIRS .
    PRIV_REQUIRES ui appstate m80link
)
