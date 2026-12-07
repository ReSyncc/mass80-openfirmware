/*
 * Safe mode (flash fail-safe, docs/contracts/safemode): a build of ours can never leave the keyboard unable to
 * reach the chip's ROM download mode.
 *
 *   safemode_early()      THE first statement of app_main(): releases the USB connector if a previous boot left it
 *                         with USB_OTG11 (and attaches the USB-Serial-JTAG again after a visible disconnect), arms the
 *                         RTC watchdog, keeps the boot counter (RTC no-init memory) and runs the triggers
 *                         (safemode_core.h). If one fires it never returns: the safe-mode loop runs (USB-Serial-JTAG
 *                         console, best-effort screen, no SD/link/NVS). Otherwise the normal start-up continues and
 *                         this component confirms the boot after 30 s of healthy running.
 *   safemode_restart()    every restart the firmware itself makes (control.REBOOT normal / safe / bootloader); it
 *                         releases the USB connector first.
 *   safemode_boot_count() / safemode_reset_reason()   control.INFO "boot_count" / "reset_reason".
 *   safemode_info_panel() control.INFO "panel": the M-Panel trigger's early / late samples, the stored panel id and
 *                         whether the trigger is armed (docs/contracts/hw-align "M-Panel trigger").
 *
 * Watchdogs (hw profile, sdkconfig.hw): the task watchdog panics; this component subscribes the UI (LVGL) task and
 * the link task to it and feeds the RTC watchdog, so a hang becomes a reset the boot counter sees.
 */
#pragma once
#include <stdint.h>
#include "sdkconfig.h"
#include "m80_cbor.h"

#ifdef __cplusplus
extern "C" {
#endif

typedef enum {
    SAFEMODE_RESTART_NORMAL,       /* plain restart (not counted as a failed start) */
    SAFEMODE_RESTART_SAFE,         /* restart into safe mode */
    SAFEMODE_RESTART_BOOTLOADER,   /* restart into flash mode: safe mode showing the flash-mode screen, the
                                    * USB-Serial-JTAG on the connector, the flashing tool resets the chip into the ROM
                                    * downloader over it (the force-download flag does not work on esp_restart(), a CPU
                                    * reset) */
    SAFEMODE_RESTART_HOME_HOLD,    /* restart into safe mode for the home hold (trigger 5, safemode_home.c): reason
                                    * "home_hold" */
} safemode_restart_t;

/** First statement of app_main(). Returns only if the normal start-up may continue. */
void safemode_early(void);

/** Restart the chip on purpose; never returns. Releases the USB connector first (the next boot attaches the
 *  USB-Serial-JTAG). */
void safemode_restart(safemode_restart_t mode) __attribute__((noreturn));

/** The start-up finger check left the touch controller running: it gave a valid report and was not lost. The touch
 *  driver then does not reset it again (a reset makes it calibrate afresh -- ~1.6 s on the unit, blind meanwhile --
 *  and a finger resting on it then may never be reported). main.c and the safe-mode screen. */
bool safemode_touch_running(void);

/** Consecutive unconfirmed boots, including this one while it is unconfirmed (0 once confirmed). */
uint32_t safemode_boot_count(void);

/** Why the chip last reset: "poweron", "sw", "panic", "int_wdt", "task_wdt", "wdt", "brownout", "usb", ... */
const char *safemode_reset_reason(void);

/** Print safemode_early()'s two start-up lines again (the decision and the M-Panel samples), for the host link's log
 *  capture (services/logfwd.c), which can only start after the decision. Normal start-up, main task, once. */
void safemode_log_boot_lines(void);

/** Write the control.INFO entry "panel": {"early": uint|null, "late": uint|null, "seen": uint|null, "armed": bool}
 *  (key and value) into an open map. Link task. */
void safemode_info_panel(m80_cbor_writer_t *w);

/* Test builds only (CONFIG_M80_SAFEMODE_DEBUG, firmware/build.sh test): crash/hang injection at start-up stages,
 * armed by the emulator harness (emu/harness.py Mass80.inject) through RTC memory. Stage numbers are shared with it. */
enum {
    SAFEMODE_DBG_BEFORE_DISPLAY = 1,
    SAFEMODE_DBG_SD_MOUNT = 2,
    SAFEMODE_DBG_AFTER_USB = 3,
    SAFEMODE_DBG_LINK_TASK = 4,
    SAFEMODE_DBG_UI_TASK = 5,
    SAFEMODE_DBG_SAFE_MODE = 6,
};
#if CONFIG_M80_SAFEMODE_DEBUG
void safemode_debug_point(int stage);
#define SAFEMODE_DEBUG_POINT(stage) safemode_debug_point(stage)
#else
#define SAFEMODE_DEBUG_POINT(stage) ((void)0)
#endif

#ifdef __cplusplus
}
#endif
