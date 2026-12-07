/* Test builds only (CONFIG_M80_SD_TEST_ROWS): what sd_test_rows.c and sd_test_dup.c share, so the duplicate
 * registrations in sd_test_dup.c are identical to the originals whichever of the two the registry keeps. */
#pragma once
#include "sd_rows.h"
#include "settings_device.h"
#include "ui_tokens.h"

bool sd_test_encode(void *ctx, m80_cbor_writer_t *w);
void sd_test_outcome(void *ctx, sd_outcome_t o, const char *reason);
void sd_test_press(void *ctx);

#define SD_TEST_BUTTON_FIELDS                                                                                      \
    .page = SD_PAGE_MAIN, .order = 250, .kind = SD_ROW_BUTTON, .label = "Test button", .glyph = "moon",           \
    .hue = UI_HUE_PURPLE, .button = "Press", .on_press = sd_test_press
