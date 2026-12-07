# appstate.c needs FreeRTOS and esp_timer, so its host test is a separate small binary built against fakes of the two
# (test_host/fake_idf/, on this binary's include path only): no other host test sees the fakes, and appstate's symbols
# stay out of host_tests, whose suites may fake appstate functions themselves (power-fw2: appstate_rx_age_ms).
# `make test` builds and runs it before host_tests. Its sources are not named test_*.c, so host_tests skips them.
APPSTATE_DIR := $(COMPONENT_DIR)
APPSTATE_TEST_SRC := $(APPSTATE_DIR)/appstate.c $(APPSTATE_DIR)/test_host/appstate_rx_age_test.c test_main.c
APPSTATE_TEST_DEPS := $(APPSTATE_TEST_SRC) $(APPSTATE_DIR)/include/appstate.h tiny_test.h $(APPSTATE_DIR)/test_host/host.mk \
                      $(wildcard $(APPSTATE_DIR)/test_host/fake_idf/*.h $(APPSTATE_DIR)/test_host/fake_idf/freertos/*.h)

$(BUILD)/appstate_tests: $(APPSTATE_TEST_DEPS) | $(BUILD)
	$(CC) $(CFLAGS) -I$(APPSTATE_DIR)/test_host/fake_idf -I$(APPSTATE_DIR)/include -I$(CURDIR) $(APPSTATE_TEST_SRC) \
	    -o $@ $(LDFLAGS)

.PHONY: appstate_tests
appstate_tests: $(BUILD)/appstate_tests
	ASAN_OPTIONS=detect_leaks=0:abort_on_error=1 UBSAN_OPTIONS=print_stacktrace=1:halt_on_error=1 ./$(BUILD)/appstate_tests

test: appstate_tests
