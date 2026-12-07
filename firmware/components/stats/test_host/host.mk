# Portable sources of stats compiled into the host unit tests (firmware/test/host, ASan + UBSan): the STATS text
# formatting kept for dbg.ui (stats_fmt.c) and the core (stats_core.c: the stats.cbor reader, the layout store behind
# stats_layout.h, the SUBSCRIBE state, dbg.stats_layout, what each card shows, the bar rules), against the gaps1
# contract's fixtures through a generated header. stats_esp.c (ESP-IDF: PROFILE_SECTION, the tick, the HELLO hook,
# dbg.stats_layout), screen_stats.c (LVGL) and stats_glyphs.c are covered by the emulator tests
# (tests/test_m80fw_stats*.py).
HOST_SRC += $(COMPONENT_DIR)/stats_fmt.c $(COMPONENT_DIR)/stats_core.c
HOST_INC += $(COMPONENT_DIR)
# (Only prerequisites are expanded here; COMPONENT_DIR changes as the next host.mk is read, so the recipe uses $^.)
$(BUILD)/stats_fixtures.h: $(COMPONENT_DIR)/test_host/gen_stats_fixtures.py \
                           $(wildcard $(REPO)/docs/contracts/gaps1/fixtures/stats_section_*.json) | $(BUILD)
	$(PYTHON) $(word 1,$^) $@ $(REPO)
$(BUILD)/host_tests: $(BUILD)/stats_fixtures.h
