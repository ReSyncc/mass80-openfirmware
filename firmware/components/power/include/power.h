/*
 * power -- display sleep and screen protection on the device (docs/contracts/power/, docs/DESIGN-sleep.md).
 *
 * The feature self-registers (channel 6, hooks, dbg.power); nothing needs to call it, except the USB transport,
 * which reports bus suspend/resume. That call is optional at link time, so the transport does not depend on this
 * component:
 *
 *     extern void power_usb_bus_event(bool suspended) __attribute__((weak));
 *     void tud_suspend_cb(bool remote_wakeup_en) { if (power_usb_bus_event) power_usb_bus_event(true); }
 *     void tud_resume_cb(void) { if (power_usb_bus_event) power_usb_bus_event(false); }
 */
#pragma once
#include <stdbool.h>

#ifdef __cplusplus
extern "C" {
#endif

/** USB bus suspended (true) / resumed (false). Any task (TinyUSB's callbacks), not from an ISR. */
void power_usb_bus_event(bool suspended);

#ifdef __cplusplus
}
#endif
