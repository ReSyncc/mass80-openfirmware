# Sources of @name@ compiled into the host unit tests (firmware/test/host, ASan + UBSan); COMPONENT_DIR is this
# component's directory and every components/*/include is already on the include path. Default: every .c at the
# component root. Once the component has ESP-IDF- or LVGL-only files, list the portable ones instead, e.g.
#   HOST_SRC += $(COMPONENT_DIR)/@name@.c $(COMPONENT_DIR)/@name@_chan.c
# (extra include directories: HOST_INC += $(COMPONENT_DIR)/include).
HOST_SRC += $(wildcard $(COMPONENT_DIR)/*.c)
