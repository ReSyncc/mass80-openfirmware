/*
 * USB PHY routing (CONFIG_M80_BOARD_USB_PHY*). The ESP32-P4 has two full-speed (FSLS) PHYs: by default
 * USB-Serial-JTAG uses PHY 0 (GPIO24 D-, GPIO25 D+) and USB_OTG11 PHY 1 (GPIO26 D-, GPIO27 D+).
 *
 * The MASS80 board's connector is on PHY 0 -- INFERRED from the stock firmware, not verified on hardware: its "Start
 * USB CDC" path (re/FINDINGS.md section 8, traced in emu/) does, right before tinyusb_driver_install():
 *     LP_SYS.USB_CTRL |= 1      sw_hw_usb_phy_sel = 1  (software controls the PHY mux)
 *     LP_SYS.USB_CTRL |= 2      sw_usb_phy_sel    = 1  (USB-Serial-JTAG -> PHY 1, USB_WRAP/USB_OTG11 -> PHY 0)
 *     USB_SERIAL_JTAG.CONF0 &= ~(1 << 14)              usb_pad_enable = 0 (USJ's pad function off)
 * and its JTAG start mode does the opposite, while the app drives GPIO27 (PHY 1 D+) as a plain GPIO.
 *
 * IDF v5.5.1 API: usb_new_phy() (esp_private/usb_phy.h, used by esp_tinyusb) has no FSLS PHY index -- it assumes the
 * default mapping (its 40 mA pad drive setting goes to GPIO26/27) -- and the HAL's usb_wrap_ll_phy_select(hw, 0) falls
 * through from case 0 into case 1 and ends with sw_usb_phy_sel = 0, i.e. PHY 1. The USB-Serial-JTAG side of the same
 * mux, usb_serial_jtag_ll_phy_select(1) + usb_serial_jtag_ll_phy_enable_pad(false), produces exactly the stock
 * register writes above, so those HAL calls are used. GPIO24/25 keep their default drive strength, as in stock.
 */
#include "board_usb.h"
#include "sdkconfig.h"
#include "esp_log.h"
#include "hal/usb_serial_jtag_ll.h"

static const char *TAG = "board.usb";

esp_err_t board_usb_phy_select(void)
{
#if CONFIG_M80_BOARD_USB_PHY0
    usb_serial_jtag_ll_phy_select(1);           /* USJ -> FSLS PHY 1, therefore USB_OTG11 -> FSLS PHY 0 */
    usb_serial_jtag_ll_phy_enable_pad(false);   /* USJ off the pads entirely */
    ESP_LOGI(TAG, "USB_OTG11 -> FSLS PHY 0 (GPIO24/25), USB-Serial-JTAG pads off");
#else
    ESP_LOGI(TAG, "USB_OTG11 -> FSLS PHY 1 (GPIO26/27, chip default)");
#endif
    return ESP_OK;
}
