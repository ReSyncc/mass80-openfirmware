/*
 * boot -- the start-up screen and the start-up stages (design/screens/keyboard/boot.md, design/components/keyboard/
 * boot-ring.md, design/screens/keyboard/navigation.md "Life of the device").
 *
 * Stages: boot_stage.h (registry, signals). The screen, for main.c, in this order on the main task:
 *
 *   boot_stage_start(BOOT_STAGE_DISPLAY);      NVS, backlight PWM, panel, touch, LVGL ...
 *   boot_screen_show(disp);                    draws the start-up screen in the stored built-in theme, flushed to the
 *                                              panel's frame buffer, before the backlight is on
 *   board_backlight_set(...); boot_screen_lit();   the backlight only now; the minimum time starts
 *   boot_stage_start(...) ...                  the ring follows the stages
 *   boot_screen_cover(true); ui_init(); M80_PHASE_UI; boot_screen_cover(false);   (LVGL lock held) what is built is
 *                                              not drawn behind the start-up screen, and stays hidden under it
 *   boot_finish(); boot_wait_home(...);        all twelve lit for motion.boot-hold, at least motion.boot-min on
 *                                              screen, then Home as a cut (one full repaint)
 *
 * The screen is LVGL objects on lv_layer_sys() above everything (rectangles and the compiled-in Geist Mono roles
 * only: no SD card, no image, no theme seam, no ui_init needed); colours and corner radius come from the built-in
 * theme whose id is stored in NVS (theme contract, "Themes on the keyboard"), Graphite when none or an unknown one is
 * stored. It is not part of the pager: no pixel shift (the shift moves the pager and the dock only), no page
 * indicator, and a press on it does nothing. Safe mode never shows it: safemode_early() decides before anything is
 * drawn and never returns into the normal start-up.
 *
 * Restarts: boot_restarting() shows the restart look of the restart's mode -- "RESTARTING" (normal), "RESTARTING IN
 * SAFE MODE" (safe, and the home hold) or "RESTARTING IN FLASH MODE" (bootloader: Enter flash mode, REBOOT
 * "bootloader"); control.REBOOT and safemode_restart() call it through weak references.
 *
 * GET dbg.boot (diagnostics, tests): {"look", "theme", "stored", "lit", "stage", "shown_ms", "lit_ms",
 * "finished_ms", "home_ms", "stages": [{"id", "name", "order", "start", "done"}]} -- times in ms since reset, null
 * when not reached.
 */
#pragma once
#include <stdbool.h>
#include <stdint.h>
#include "lvgl.h"
#include "boot_stage.h"
#include "safemode.h"   /* safemode_restart_t: the restart boot_restarting() shows */

#ifdef __cplusplus
extern "C" {
#endif

/** LVGL is running and the backlight is still off: build and draw the start-up screen (main task, takes the LVGL
 *  lock). Returns once its pixels are in the frame buffer. Reads the stored theme id from NVS (nvs_flash_init done). */
void boot_screen_show(lv_display_t *disp);
/** The backlight has just been turned on: the start-up screen is visible from now. */
void boot_screen_lit(void);
/** Around ui_init() and M80_PHASE_UI, LVGL lock held: true before, false after. */
void boot_screen_cover(bool begin);
/** After boot_finish(): wait until Home has been drawn (the cut), at most timeout_ms. False on timeout. */
bool boot_wait_home(uint32_t timeout_ms);

/**
 * A restart the firmware makes on purpose (control.REBOOT, safemode_restart()): show the restart look for `mode`
 * (SAFEMODE_RESTART_NORMAL "RESTARTING"; _SAFE and _HOME_HOLD "RESTARTING IN SAFE MODE"; _BOOTLOADER "RESTARTING IN
 * FLASH MODE"; the first request stands), then wait up to wait_ms for it to be on the panel (0: do not wait). Any
 * task, never an ISR. Bounded: it never takes the LVGL lock for more than 100 ms and returns at once when there is no
 * start-up screen to show (safe mode, before the display).
 */
void boot_restarting(safemode_restart_t mode, uint32_t wait_ms);

/** The id of the theme the start-up screen is drawn in ("" before boot_screen_show). */
const char *boot_theme_id(void);

#ifdef __cplusplus
}
#endif
