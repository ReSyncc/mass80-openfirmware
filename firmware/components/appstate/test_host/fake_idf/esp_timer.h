/* Host-test fake (appstate's own test binary only, test_host/host.mk): the clock, defined by the test. */
#pragma once
#include <stdint.h>

int64_t esp_timer_get_time(void);
