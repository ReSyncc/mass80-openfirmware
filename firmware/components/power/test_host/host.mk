# Portable sources of power compiled into the host unit tests (firmware/test/host, ASan + UBSan): the state
# machine, the policy, the locked core, the channel 6 handler, the settings-device keys power.override and
# power.unlinked_off_s, and power.unlinked_off_s's rules, texts and control key -- the last against
# docs/contracts/clock/fixtures/unlinked_cases.json through a generated header.
# power_esp.c and power_rows.c (ESP-IDF, LVGL) are covered by the emulator tests (tests/test_m80fw_power*.py).
HOST_SRC += $(COMPONENT_DIR)/power_sm.c $(COMPONENT_DIR)/power_policy.c $(COMPONENT_DIR)/power_core.c \
            $(COMPONENT_DIR)/power_chan.c $(COMPONENT_DIR)/power_kb.c $(COMPONENT_DIR)/power_unlinked.c
# (Only prerequisites are expanded here; COMPONENT_DIR changes as the next host.mk is read, so the recipe uses $^.)
$(BUILD)/power_unlinked_fixtures.h: $(COMPONENT_DIR)/test_host/gen_unlinked_fixtures.py \
                                    $(REPO)/docs/contracts/clock/fixtures/unlinked_cases.json | $(BUILD)
	$(PYTHON) $(word 1,$^) $@ $(REPO)
$(BUILD)/host_tests: $(BUILD)/power_unlinked_fixtures.h
