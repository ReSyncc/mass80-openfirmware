# Portable part of clock compiled into the host unit tests (firmware/test/host, ASan + UBSan): the record, the restore
# decision, TIME_SET, the anchors, INFO "clock" and the Settings rows' texts (clock_core.c), against the contract's
# fixtures through a generated header. clock_esp.c (ESP-IDF) and clock_rows.c (LVGL) are covered by the emulator tests
# (tests/test_m80fw_clock*.py).
HOST_SRC += $(COMPONENT_DIR)/clock_core.c
HOST_INC += $(COMPONENT_DIR)
# (Only prerequisites are expanded here; COMPONENT_DIR changes as the next host.mk is read, so the recipe uses $^.)
$(BUILD)/clock_fixtures.h: $(COMPONENT_DIR)/test_host/gen_clock_fixtures.py \
                           $(wildcard $(REPO)/docs/contracts/clock/fixtures/*.json) | $(BUILD)
	$(PYTHON) $(word 1,$^) $@ $(REPO)
$(BUILD)/host_tests: $(BUILD)/clock_fixtures.h
