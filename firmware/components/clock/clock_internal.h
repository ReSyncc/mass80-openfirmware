/*
 * Shared between the clock's device files: clock_esp.c (the record, the restore, the anchors, NVS, control keys) and
 * clock_rows.c (the Settings rows). Not a seam: other components use clock.h.
 */
#pragma once
#include <stdbool.h>
#include <stdint.h>

/** The keyboard-wide 12-hour setting changed on the keyboard or by control SET: applied at once, stored in NVS
 *  (clock/h12) when it changes. Returns true if it changed. Any task. */
bool clock_set_h12(bool h12);
/** The time the last TIME_SET set (Unix ms), if known (state synced or kept). Any task. */
bool clock_last_sync_ms(int64_t *ms);
