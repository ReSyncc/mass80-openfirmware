# Portable sources of media compiled into the host unit tests (firmware/test/host, ASan + UBSan). media_esp.c and
# media_widget.c (ESP-IDF, LVGL) are covered by the emulator tests (tests/test_m80fw_media*.py).
HOST_SRC += $(COMPONENT_DIR)/media_core.c $(COMPONENT_DIR)/media_chan.c $(COMPONENT_DIR)/media_icons.c
HOST_INC += $(COMPONENT_DIR)
