/* Host-test fake (appstate's own test binary only, test_host/host.mk): a single-threaded mutex that aborts on a
 * nested take or an unbalanced give, so a locking mistake in appstate.c fails the test instead of passing silently. */
#pragma once
#include <stdlib.h>
#include "freertos/FreeRTOS.h"

typedef struct fake_mutex { int held; } *SemaphoreHandle_t;

static inline SemaphoreHandle_t xSemaphoreCreateMutex(void)
{
    static struct fake_mutex m;
    return &m;
}
static inline BaseType_t fake_mutex_take(SemaphoreHandle_t m)
{
    if (!m || m->held) abort();
    m->held = 1;
    return pdTRUE;
}
static inline BaseType_t fake_mutex_give(SemaphoreHandle_t m)
{
    if (!m || !m->held) abort();
    m->held = 0;
    return pdTRUE;
}
#define xSemaphoreTake(m, ticks) ((void)(ticks), fake_mutex_take(m))
#define xSemaphoreGive(m) fake_mutex_give(m)
