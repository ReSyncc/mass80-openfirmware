/*
 * USB wiring of the MASS80 screen module (CONFIG_M80_BOARD_USB_PHY*, firmware/components/board/Kconfig).
 * Kept apart from board.h so the link transport can use it without the display/touch/LVGL headers.
 */
#pragma once
#include "esp_err.h"

#ifdef __cplusplus
extern "C" {
#endif

/**
 * Route the full-speed OTG core (USB_OTG11, TinyUSB rhport 0) to the FSLS PHY the connector is wired to, the way the
 * stock firmware does it. Call once, before tinyusb_driver_install().
 */
esp_err_t board_usb_phy_select(void);

#ifdef __cplusplus
}
#endif
