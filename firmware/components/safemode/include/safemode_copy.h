/*
 * The words of the safe-mode screen (design/components/keyboard/safe-mode-screen.md "Copy"): per cause, a title (the
 * reason, sentence case, no full stop) and three one-line explanations -- the state the keyboard is in, what Start
 * normally does, what Flash mode does. Latin-1 only; each line fits 448 px at its type role (title type.text-m, lines
 * type.text-s) and never wraps. The copy describes what the keyboard detected and what the two buttons do: it never
 * tells the reader how to enter safe mode and never presents removing the M-Panel as a step ("M-Panel removed" is
 * only ever a reason the firmware reports).
 *
 * The USB line (one muted line under the header): what safe mode knows about its USB console -- whether a host has
 * reset it since it was put on the connector, and what this boot did to get it there (docs/contracts/safemode "USB in
 * safe mode"), so one look tells whether the console should be on the bus.
 *
 * Portable C (host-tested, test_host/test_safemode_copy.c); drawn by safemode_ui.c.
 */
#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include "safemode_core.h"

#ifdef __cplusplus
extern "C" {
#endif

#define SM_COPY_LINES 3
#define SM_COPY_TITLE_MAX 64
#define SM_USB_LINE_MAX 72

typedef struct {
    char title[SM_COPY_TITLE_MAX];       /* the reason */
    const char *line[SM_COPY_LINES];     /* state, Start normally, Flash mode */
} sm_copy_t;

/** The screen's words for a cause (failed_starts: the boot loop's count, as the decision saw it). A reason this
 *  firmware does not know gets a generic title. A start with the flash flag (REBOOT "bootloader", Enter flash mode, or
 *  layer (b) on the way to flash mode) shows the flash-mode screen (sm_flash_copy), never this one, so no row here
 *  depends on it. */
void sm_screen_copy(sm_reason_t reason, unsigned failed_starts, sm_copy_t *out);

/** The flash-mode screen's words (design/components/keyboard/flash-mode-screen.md "Copy"): title and three lines, in
 *  the form with the "Leave flash mode" button (button) or without it (no touch: nothing on the screen can restart). */
void sm_flash_copy(bool button, sm_copy_t *out);

/* What the USB line reports. */
typedef struct {
    bool host;           /* a host has reset the USB-Serial-JTAG since it was attached: it is enumerated */
    bool acted;          /* this boot took the connector back from the link port (layer (a) re-attach) */
    bool full_reset;     /* this boot follows layer (b)'s full reset */
    uint32_t gap_ms;     /* how long the USJ was off the bus (pad off) before the attach (acted) */
} sm_usb_view_t;

/** The USB line, e.g. "USB console: back on the cable after 1.0 s off, host connected"; an off time that rounds to
 *  100.0 s or more reads ">99" ("... after >99 s off, ..."). */
const char *sm_usb_line(const sm_usb_view_t *v, char *buf, size_t n);

#ifdef __cplusplus
}
#endif
