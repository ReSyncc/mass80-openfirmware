/* The safe-mode screen's words, per cause (safemode_copy.h): every row is the design's
 * (design/components/keyboard/safe-mode-screen.md "Copy"), and so is the USB line ("The USB line"). */
#include <stdio.h>
#include "safemode_copy.h"

static const char USB[] = "USB is in flashing mode: the flashing tool can connect.";
/* Flash mode shows the flash-mode screen, hands the connector to the USB-Serial-JTAG again and stays: the flashing
 * tool's own reset reaches the ROM downloader (the force-download restart does not work on this chip:
 * docs/contracts/safemode). */
static const char FLASH[] = "Flash mode gets the keyboard ready for the flashing tool.";
static const char START_CHECKS[] = "Start normally restarts once without these checks.";
static const char START_PLAIN[] = "Start normally restarts once without the start-up checks.";

void sm_screen_copy(sm_reason_t reason, unsigned failed_starts, sm_copy_t *out)
{
    const char *title = "Started in safe mode";
    const char *state = USB, *start = START_PLAIN;
    switch (reason) {
    case SM_REASON_BOOT_LOOP:
        if (failed_starts == 1) title = "The last start did not finish";
        else title = NULL;
        state = "The keyboard stopped trying, so it can still be repaired.";
        start = "Start normally tries once more.";
        break;
    case SM_REASON_PANEL_REMOVED:
        title = "M-Panel removed";
        start = START_CHECKS;
        break;
    case SM_REASON_FINGER_HELD:
        title = "A finger was on the screen at start-up";
        start = START_CHECKS;
        break;
    case SM_REASON_HOME_HOLD:                                 /* trigger 5: after the start-up, on Home */
        title = "A finger was held on the home screen";
        start = "Start normally restarts; a finger left on the screen is ignored.";
        break;
    case SM_REASON_REQUESTED:        /* (with the flash flag that start shows the flash-mode screen, never this one) */
        title = "Asked to start in safe mode";
        break;
    default:
        break;
    }
    if (title) snprintf(out->title, sizeof out->title, "%s", title);
    else snprintf(out->title, sizeof out->title, "The last %u starts did not finish", failed_starts);
    out->line[0] = state;
    out->line[1] = start;
    out->line[2] = FLASH;
}

void sm_flash_copy(bool button, sm_copy_t *out)
{
    snprintf(out->title, sizeof out->title, "%s", "Ready to install firmware");
    out->line[0] = USB;                                       /* the safe-mode screen's sentence for the same state */
    out->line[1] = button ? "Leave flash mode restarts the keyboard normally."
                          : "The screen stays like this until the keyboard restarts.";
    out->line[2] = button ? "Unplugging the keyboard and plugging it in does the same."
                          : "To leave, unplug the keyboard and plug it in again.";
}

/* The off time is written in tenths of a second ("1.0", "12.5") and has at most four characters (the design's rule
 * for the USB line, safe-mode-screen.md "The USB line"): one that rounds to 100.0 s or more, which no real re-attach
 * takes, reads ">99". */
#define OFF_MAX_S10 999u

const char *sm_usb_line(const sm_usb_view_t *v, char *buf, size_t n)
{
    const char *host = v->host ? "host connected" : "no host yet";
    const uint64_t s10 = ((uint64_t)v->gap_ms + 50u) / 100u;      /* tenths of a second */
    const unsigned s = (unsigned)(s10 / 10u), t = (unsigned)(s10 % 10u);
    if (v->full_reset) {
        snprintf(buf, n, "USB console: on the cable after a full reset, %s", host);
    } else if (v->acted) {
        if (s10 <= OFF_MAX_S10) snprintf(buf, n, "USB console: back on the cable after %u.%u s off, %s", s, t, host);
        else snprintf(buf, n, "USB console: back on the cable after >99 s off, %s", host);
    } else {
        snprintf(buf, n, "USB console: on the cable, %s", host);
    }
    return buf;
}
