# Portable part of protect compiled into the host unit tests (firmware/test/host): pixel-shift orbit, static
# watchdog, ambient walk. protect_ui.c (LVGL) is covered by the emulator tests (tests/test_m80fw_power*.py).
HOST_SRC += $(COMPONENT_DIR)/protect_core.c
