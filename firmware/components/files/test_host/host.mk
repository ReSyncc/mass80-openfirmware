# Portable parts of the files component compiled into the host tests (firmware/test/host, ASan + UBSan): the path
# validator and the core (requests, upload state machine, LIST paging, RENAME, retries). files_esp.c and files_fatfs.c are
# ESP-IDF only (covered by tests/test_m80fw_files*.py). The tests run the core over an in-memory FAT-like filesystem
# with fault injection and a reference SHA-256 (files_fakefs.c).
HOST_SRC += $(COMPONENT_DIR)/files_path.c $(COMPONENT_DIR)/files_core.c $(COMPONENT_DIR)/test_host/files_fakefs.c
# The path rules shared with the Rust tests (docs/contracts/files/fixtures/paths.json) as a generated header. (Only
# prerequisites are expanded here; COMPONENT_DIR changes as the next host.mk is read, so the recipe uses $^.)
$(BUILD)/files_path_cases.h: $(COMPONENT_DIR)/test_host/gen_path_cases.py $(REPO)/docs/contracts/files/fixtures/paths.json | $(BUILD)
	$(PYTHON) $(word 1,$^) $@ $(word 2,$^)
# RENAME's case table (docs/contracts/gaps1/fixtures/files_rename_cases.json, shared with m80-sim, m80d and the emulator
# tests), likewise.
$(BUILD)/files_rename_cases.h: $(COMPONENT_DIR)/test_host/gen_rename_cases.py $(REPO)/docs/contracts/gaps1/fixtures/files_rename_cases.json | $(BUILD)
	$(PYTHON) $(word 1,$^) $@ $(word 2,$^)
$(BUILD)/host_tests: $(BUILD)/files_path_cases.h $(BUILD)/files_rename_cases.h
