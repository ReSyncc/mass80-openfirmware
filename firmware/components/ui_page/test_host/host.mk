# Portable part of ui_page compiled into the host unit tests (firmware/test/host, ASan + UBSan): the PAGE_SHOWN decision
# and payload (ui_page_core.c), against the gaps1 golden frames (vectors.h). ui_page.c (the GET key and the tick on the
# device) is covered by the emulator tests (tests/test_m80fw_ui_page*.py).
HOST_SRC += $(COMPONENT_DIR)/ui_page_core.c
HOST_INC += $(COMPONENT_DIR)
