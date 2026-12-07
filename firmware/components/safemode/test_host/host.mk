# Portable part of safemode compiled into the host unit tests (firmware/test/host, ASan + UBSan): the RTC boot
# record and the start-up decision (safemode_core.c), the read-only NVS lookup of the stored panel id
# (safemode_nvs.c) and the safe-mode screen's words (safemode_copy.c). safemode_esp.c / safemode_ui.c (ESP-IDF,
# LVGL) are covered by the emulator tests (tests/test_m80fw_safemode*.py, tests/test_m80fw_hwalign*.py).
HOST_SRC += $(COMPONENT_DIR)/safemode_core.c $(COMPONENT_DIR)/safemode_nvs.c $(COMPONENT_DIR)/safemode_copy.c
