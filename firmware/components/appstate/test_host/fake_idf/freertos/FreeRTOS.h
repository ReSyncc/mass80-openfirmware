/* Host-test fake (appstate's own test binary only, test_host/host.mk): the few FreeRTOS names appstate.c uses. */
#pragma once
#include <stdint.h>

typedef int BaseType_t;
#define pdTRUE 1
#define portMAX_DELAY 0xffffffffu
