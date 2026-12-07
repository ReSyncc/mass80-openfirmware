# Portable parts compiled into the host tests (firmware/test/host): the theme seam's token table / apply logic, the
# type roles' table and the navigation's geometry and touch rules (ui_nav_core.c, with the strip glyphs it looks up).
# Everything else is LVGL code, covered by the emulator tests (tests/, golden screenshots, tests/test_m80fw_theme_seam*.py,
# tests/test_m80fw_type.py, tests/test_m80fw_nav*.py).
HOST_SRC += $(COMPONENT_DIR)/ui_theme_core.c $(COMPONENT_DIR)/ui_type_core.c $(COMPONENT_DIR)/ui_nav_core.c \
            $(COMPONENT_DIR)/ui_nav_icons.c
HOST_INC += $(COMPONENT_DIR)
