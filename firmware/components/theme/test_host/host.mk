# Portable sources of theme compiled into the host unit tests (firmware/test/host, ASan + UBSan): the theme.cbor
# decoder, the image header check and the core (activation, picks and their report, the neutral-profile theme, the
# picker list and pages, wallpapers, provenance, dbg.theme_act parsing), every side effect behind theme_ops_t.
# theme_esp.c (ESP-IDF: the device's ops, boot hooks, dbg.theme_act) and theme_picker.c (LVGL) are covered by the
# emulator tests (tests/test_m80fw_theme_fw*.py).
HOST_SRC += $(COMPONENT_DIR)/theme_section.c $(COMPONENT_DIR)/theme_image.c $(COMPONENT_DIR)/theme_core.c
HOST_INC += $(COMPONENT_DIR)
# The contract's fixtures as a generated header (theme_fixtures.h). (Only prerequisites are expanded here;
# COMPONENT_DIR changes as the next host.mk is read, so the recipe uses $^.)
$(BUILD)/theme_fixtures.h: $(COMPONENT_DIR)/test_host/gen_theme_fixtures.py \
                           $(wildcard $(REPO)/docs/contracts/theme/fixtures/*.json) | $(BUILD)
	$(PYTHON) $(word 1,$^) $@ $(dir $(word 2,$^))
$(BUILD)/host_tests: $(BUILD)/theme_fixtures.h
