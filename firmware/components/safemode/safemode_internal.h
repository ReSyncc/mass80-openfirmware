/* Shared between safemode_esp.c (decision, record, watchdogs), safemode_ui.c (the safe-mode loop and screen) and
 * safemode_usb.c (the USB connector hand-back, docs/contracts/safemode "USB in safe mode"). */
#pragma once
#include <stdbool.h>
#include <stdint.h>
#include "safemode_core.h"

/** The safe-mode loop (safemode_ui.c); never returns. */
void safemode_run(const sm_result_t *res) __attribute__((noreturn));
/** "Start normally": the next boot skips the triggers (counter 1); restarts. */
void safemode_start_normally(void) __attribute__((noreturn));
/** Feed the RTC watchdog armed by safemode_early(). */
void safemode_rwdt_feed(void);
/** "Start normally" out of a home-hold safe mode started this boot: its home hold needs a lift first. */
bool safemode_lift_first(void);
/** dbg.safemode "home_hold" (key and value), safemode_home.c. */
#include "m80_cbor.h"
void safemode_home_dbg(m80_cbor_writer_t *w);
/* The hold cue (safemode_cue.c, design/components/keyboard/hold-cue.md): the overlay safemode_home.c drives from the
 * touch reads. LVGL task, LVGL lock held. */
void sm_cue_init(void);                 /* build it, hidden (M80_PHASE_UI, with the home hold) */
void sm_cue_set(uint8_t lit);           /* 0: hidden; 1..SM_HOME_CUE_SEGMENTS segments lit */
uint8_t sm_cue_lit(void);               /* segments lit now, 0 = not shown (any task: diagnostics) */
/** This boot's reset, as the decision saw it. */
sm_reset_kind_t safemode_reset_kind(void);
/** Layer (b): restart once through the RTC watchdog's full reset, carrying this boot's decision (flash: the flash-mode
 *  screen is up, the next start lands in flash mode); never returns. */
void safemode_escalate(bool flash) __attribute__((noreturn));

/* ---------------------------------------------------------------------------------------------- USB (safemode_usb.c) */
#define SM_USB_GAP_MS 1000u      /* the connector without a pull-up before the USB-Serial-JTAG is attached again */

typedef enum {
    SM_USB_FOUND_POWER_ON,      /* USJ on the connector, pads on, USB_OTG11 not clocked: as after power-on */
    SM_USB_FOUND_LINK_PORT,     /* LP_SYS.USB_CTRL routes USB_OTG11 (the link port, TinyUSB) to the connector */
    SM_USB_FOUND_HANDED_BACK,   /* USJ routed and padded, but USB_OTG11 still running: an older image's hand-back
                                 * without a disconnect (the host may still hold the link port's address) */
    SM_USB_FOUND_RELEASED,      /* USJ routed, pads off, USB_OTG11 stopped: released before a deliberate restart */
    SM_USB_FOUND_USJ_OFF,       /* USJ routed, pads off, USB_OTG11 still clocked */
} sm_usb_found_t;

typedef struct {
    sm_usb_found_t found;       /* what this boot found (sm_usb_early) */
    uint32_t usb_ctrl;          /* as found: LP_SYS.USB_CTRL [1:0] (sw_hw_usb_phy_sel, sw_usb_phy_sel) */
    uint32_t usj_conf0;         /* as found: USB_SERIAL_JTAG.CONF0 */
    bool otg_clock;             /* as found: USB_OTG11's bus clock was on */
    uint32_t otg_conf, otg_dctl;/* as found: USB_WRAP.OTG_CONF, DWC2 DCTL (0 when its clock was off) */
    bool acted;                 /* this boot released the connector and attaches the USJ again (layer (a)) */
    bool released;              /* released, the USJ not attached yet */
    bool attached;              /* the USJ is on the connector (attached by this boot, or found there) */
    uint32_t release_ms, attach_ms, gap_ms;   /* esp_timer ms; gap = attach - release */
    int32_t host_ms;            /* first bus reset of the USJ after the attach, ms after it; -1 = none yet */
    uint32_t attaches;
} sm_usb_info_t;

/** First thing at every boot: note what the connector looks like and, unless it is in its power-on state, release it
 *  (register writes only). The attach follows after SM_USB_GAP_MS. */
void sm_usb_early(void);
/** ms until the attach may happen (0 if it may happen now or nothing is released). */
uint32_t sm_usb_gap_left_ms(void);
/** Attach the USJ now (if released). */
void sm_usb_attach(void);
/** Wait out the rest of the gap (vTaskDelay), then attach. */
void sm_usb_attach_after_gap(void);
/** Release the connector (before a deliberate restart and layer (b); never returns to safe mode's loop after it). */
void sm_usb_release(void);
/** Whether a host has reset the attached USJ yet (polls INT_RAW; logs the first time). */
bool sm_usb_poll(void);
sm_usb_info_t sm_usb_info(void);
const char *sm_usb_found_id(sm_usb_found_t f);
