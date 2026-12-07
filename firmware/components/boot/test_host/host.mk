# Portable part of the start-up screen compiled into the host unit tests (firmware/test/host, ASan + UBSan): the stage
# registry, the signals and the view (boot_core.c) and the built-in stage list (boot_stages.c). boot_esp.c and
# boot_screen.c (ESP-IDF, LVGL) are covered by the emulator tests (tests/test_m80fw_boot*.py).
HOST_SRC += $(COMPONENT_DIR)/boot_core.c $(COMPONENT_DIR)/boot_stages.c
