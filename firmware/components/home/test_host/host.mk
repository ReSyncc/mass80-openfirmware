# Portable sources of home compiled into the host unit tests (firmware/test/host, ASan + UBSan): the section reader,
# the stacking rule, the stats strip's columns and values, the chip and the dates (home_core.c), against the home
# contract's fixtures through a generated header. screen_home.c, home_strip.c, home_esp.c and home_test.c (LVGL,
# ESP-IDF) are covered by the emulator tests (tests/test_m80fw_home*.py).
HOST_SRC += $(COMPONENT_DIR)/home_core.c
HOST_INC += $(COMPONENT_DIR)
# (Only prerequisites are expanded here; COMPONENT_DIR changes as the next host.mk is read, so the recipe uses $^.)
$(BUILD)/home_fixtures.h: $(COMPONENT_DIR)/test_host/gen_home_fixtures.py \
                          $(wildcard $(REPO)/docs/contracts/home/fixtures/*.json) | $(BUILD)
	$(PYTHON) $(word 1,$^) $@ $(REPO)
$(BUILD)/host_tests: $(BUILD)/home_fixtures.h
