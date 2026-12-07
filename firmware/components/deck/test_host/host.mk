# Portable sources of deck compiled into the host unit tests (firmware/test/host, ASan + UBSan): the deck.cbor decoder,
# the grid geometry, icon files and looks, text, the channel 5 payloads, the core (layout, live state, pages, presses,
# acknowledgements, dbg.deck), the icon clean-up's state machine and the icon cache with its loader hand-off, every
# side effect behind deck_ops_t / deck_fs_t. deck_esp.c
# (ESP-IDF: the device's ops, PROFILE_SECTION, channel 5, dbg.deck, dbg.deck_act), deck_screen.c (LVGL) and
# deck_glyphs.c are covered by the emulator tests (tests/test_m80fw_deck*.py). The tests use the files component's
# reference SHA-256 (files_fakefs.h) and load the contract's fixtures through a generated header.
HOST_SRC += $(COMPONENT_DIR)/deck_section.c $(COMPONENT_DIR)/deck_geom.c $(COMPONENT_DIR)/deck_image.c \
            $(COMPONENT_DIR)/deck_text.c $(COMPONENT_DIR)/deck_msg.c $(COMPONENT_DIR)/deck_core.c \
            $(COMPONENT_DIR)/deck_gc.c $(COMPONENT_DIR)/deck_icons.c
HOST_INC += $(COMPONENT_DIR) $(COMPONENT_DIR)/../files/test_host
# (Only prerequisites are expanded here; COMPONENT_DIR changes as the next host.mk is read, so the recipe uses $^.)
$(BUILD)/deck_fixtures.h: $(COMPONENT_DIR)/test_host/gen_deck_fixtures.py $(COMPONENT_DIR)/test_host/section_cases.py \
                          $(wildcard $(REPO)/docs/contracts/deck/fixtures/*.json) \
                          $(wildcard $(REPO)/docs/contracts/theme/fixtures/image_fmt*.json) | $(BUILD)
	$(PYTHON) $(word 1,$^) $@ $(REPO)
$(BUILD)/host_tests: $(BUILD)/deck_fixtures.h
