/*
 * Screen protection on the device (docs/DESIGN-sleep.md "Display protection"), driven by the power feature:
 *   pixel shift      the UI drifts on a +-3 px orbit (ui_display_set_offset), one pixel a minute, while lit
 *   chrome auto-hide the dock (ui_chrome_*) hides after PROTECT_CHROME_HIDE_MS without a touch, shows on touch
 *   ambient screen   a full-screen overlay with a dim clock that walks over the screen (protect_core.h)
 *   refresh pass     a few seconds of full-screen moving greys / inversions (before display-off; on request)
 *   static watchdog  samples the panel's frame buffer; nearly unchanged for static_limit_s while ON -> callback
 * The portable logic is protect_core.h (host-tested); this is the LVGL / ESP-IDF side. Overlays live on
 * lv_layer_top() (created at M80_PHASE_UI), the periodic work is an LVGL timer.
 */
#pragma once
#include <stdbool.h>
#include <stdint.h>
#include "protect_core.h"

#ifdef __cplusplus
extern "C" {
#endif

/* display states as power_sm.h numbers them */
enum { PROTECT_DISPLAY_ON = 0, PROTECT_DISPLAY_DIM = 1, PROTECT_DISPLAY_OFF = 2, PROTECT_DISPLAY_AMBIENT = 3 };

#define PROTECT_CHROME_HIDE_MS 10000u
#define PROTECT_WD_SAMPLE_MS 2000u
#define PROTECT_REFRESH_PHASE_MS 125u
#define PROTECT_REFRESH_PHASES 12        /* 1.5 s */

/* ---- any task ---- */
void protect_set_policy(bool pixel_shift, uint32_t static_limit_s);
void protect_set_display(int state);
/** A finger landed or is still down: chrome shows, the watchdog's static spell restarts. */
void protect_note_touch(void);
/** Called on the LVGL task when the static watchdog fires. */
void protect_set_watchdog_cb(void (*cb)(void));
bool protect_refresh_running(void);

/* ---- LVGL lock held ---- */
/** Start a refresh pass (restarts one in progress). The overlay stays up, last phase black, until _stop(). */
void protect_refresh_start(void);
void protect_refresh_stop(void);
void protect_ambient_show(bool show);

typedef struct {
    int32_t offset_x, offset_y;
    uint32_t shift_steps;
    bool chrome_hidden;
    bool ambient;
    int32_t ambient_x, ambient_y;
    char ambient_text[8];
    bool refreshing;
    uint32_t refresh_passes;
    uint16_t wd_permille;
    uint32_t wd_static_ms;
    uint32_t wd_fired;
} protect_info_t;
void protect_info(protect_info_t *out);

#ifdef __cplusplus
}
#endif
