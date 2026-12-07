# Sources of settings_device compiled into the host unit tests (firmware/test/host, ASan + UBSan); COMPONENT_DIR is this
# component's directory and every components/*/include is already on the include path.
# Portable: the key registry and CHANGED delivery (sd_keys.c), the page's geometry and texts and the glyph table
# (sd_fmt.c, sd_icons.c), the toast's slot (sd_toast_q.c), the boot hook (settings_device.c). ESP-IDF / LVGL files
# (sd_link.c, sd_page.c, sd_rows_own.c, sd_test_rows.c, sd_widgets.c) are covered by the emulator:
# tests/test_m80fw_settings_device*.py, and the toast's box shared with the level bar by tests/test_m80fw_sound.py.
HOST_SRC += $(COMPONENT_DIR)/settings_device.c $(COMPONENT_DIR)/sd_keys.c $(COMPONENT_DIR)/sd_fmt.c \
            $(COMPONENT_DIR)/sd_icons.c $(COMPONENT_DIR)/sd_toast_q.c
