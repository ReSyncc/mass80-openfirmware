/* power internals shared by its own sources and host tests (not an interface of the component). */
#pragma once
#include "settings_device.h"

/** The registration of the settings-device key power.override (power_kb.c). */
const sd_key_t *power_kb_key(void);
/** The registration of the keyboard-wide key power.unlinked_off_s (power_kb.c). */
const sd_key_t *power_unlinked_sd_key(void);
/** The Screen off page's caption as drawn now ("" while the page is closed; power_rows.c, device only). */
const char *power_rows_caption(void);

/* Device only (power_esp.c), for the Settings rows (power_rows.c): "clear ghosting" -- one refresh pass while ON, run
 * by the actuator (protect_refresh_start under the LVGL lock, then the overlay is removed), as dbg.power
 * {"refresh": true}. */
void power_refresh_request(void);
/** A refresh pass is requested or running. */
bool power_refresh_busy(void);
