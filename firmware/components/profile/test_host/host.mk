# Portable sources of profile compiled into the host tests (firmware/test/host, ASan + UBSan): the store, the
# activation core with the seam functions and the channel. profile_esp.c is ESP-IDF only (tests/test_m80fw_profile*.py).
# The tests run the store over the files component's in-memory filesystem (files_fakefs.c, already in HOST_SRC) with a
# power-loss / fault wrapper of their own (profile_testfs.c, shared setup in profile_testkit.c), and load the contract's
# fixtures through a generated header.
HOST_SRC += $(COMPONENT_DIR)/profile.c $(COMPONENT_DIR)/profile_chan.c $(COMPONENT_DIR)/profile_store.c \
            $(COMPONENT_DIR)/test_host/profile_testfs.c $(COMPONENT_DIR)/test_host/profile_testkit.c
HOST_INC += $(COMPONENT_DIR) $(COMPONENT_DIR)/test_host $(COMPONENT_DIR)/../files/test_host
# (Only prerequisites are expanded here; COMPONENT_DIR changes as the next host.mk is read, so the recipe uses $^.)
$(BUILD)/profile_fixtures.h: $(COMPONENT_DIR)/test_host/gen_profile_fixtures.py \
                             $(wildcard $(REPO)/docs/contracts/theme/fixtures/section_*.json) \
                             $(wildcard $(REPO)/docs/contracts/profiles/fixtures/*.json) | $(BUILD)
	$(PYTHON) $(word 1,$^) $@ $(REPO)
$(BUILD)/host_tests: $(BUILD)/profile_fixtures.h
