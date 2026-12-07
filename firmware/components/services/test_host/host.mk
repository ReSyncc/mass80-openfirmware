# Portable parts compiled into the host tests (firmware/test/host): the STATS and HELLO codecs and the log forwarding
# core. The handlers (services.c, svc_control.c, settings.c, logfwd.c) use ESP-IDF APIs and are covered by the
# emulator tests (tests/).
HOST_SRC += $(COMPONENT_DIR)/stats_codec.c $(COMPONENT_DIR)/hello_codec.c $(COMPONENT_DIR)/logfwd_core.c
