# Portable sources of imaging compiled into the host unit tests (firmware/test/host, ASan + UBSan): the image file
# rules and reads (imaging_file.c) and the Home background's state machine with dbg.imaging (imaging_core.c), every
# side effect behind imaging_ops_t. imaging_esp.c (ESP-IDF, LVGL: the device's ops, the loader task, the image
# object) is covered by the emulator tests (tests/test_m80fw_imaging*.py).
HOST_SRC += $(COMPONENT_DIR)/imaging_file.c $(COMPONENT_DIR)/imaging_core.c
HOST_INC += $(COMPONENT_DIR)
# The theme contract's image file fixtures (docs/contracts/theme/fixtures/image_fmt*.json) as a generated header,
# imaging_fixtures.h. (Only prerequisites are expanded here; COMPONENT_DIR changes as the next host.mk is read, so the
# recipe uses $^.)
$(BUILD)/imaging_fixtures.h: $(COMPONENT_DIR)/test_host/gen_imaging_fixtures.py \
                             $(wildcard $(REPO)/docs/contracts/theme/fixtures/image_fmt*.json) | $(BUILD)
	$(PYTHON) $(word 1,$^) $@ $(wordlist 2,$(words $^),$^)
$(BUILD)/host_tests: $(BUILD)/imaging_fixtures.h
