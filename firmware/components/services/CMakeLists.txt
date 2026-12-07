# Built-in channels (control, system, files/plugins stubs), GET/SET keys and the device log over the link (logfwd.c), all
# self-registered (m80_reg.h). stats_codec.c, hello_codec.c and logfwd_core.c are pure C and also compiled by
# firmware/test/host (test_host/host.mk).
include(${CMAKE_CURRENT_LIST_DIR}/../../cmake/m80_component.cmake)
m80_component(
    SRCS services.c svc_control.c settings.c stats_codec.c hello_codec.c logfwd.c logfwd_core.c
    INCLUDE_DIRS include
    REQUIRES m80link appstate
    PRIV_REQUIRES board safemode nvs_flash esp_timer esp_app_format esp_hw_support log
)
