/*
 * media's device glue (media_esp.c) as the widget (media_widget.c) uses it. Device only (LVGL, ESP-IDF).
 */
#pragma once
#include <stdint.h>
#include "lvgl.h"
#include "media_core.h"

/** The device clocks (monotonic, wall, wall valid). Any task. */
void media_esp_now(media_clock_t *c);
/** The cover loaded into image buffer buf (0 or 1), or NULL. The widget draws from the pinned buffer only
 *  (media_core_take / media_core_pinned). */
const lv_image_dsc_t *media_esp_cover(int buf);
