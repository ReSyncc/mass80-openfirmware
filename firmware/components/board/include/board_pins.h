/*
 * MW Keys MASS80 screen module (ESP32-P4) -- every pin and hardware constant in one place.
 *
 * Source: re/FINDINGS.md sections 2 and 10 (10.3 is the table these values were aligned with), i.e. what the vendor
 * firmware -- 0.13.4, the build on the owner's unit, where it differs from the March build -- drives, observed by
 * running it unmodified in emu/. None of this has been checked on a real unit with this firmware yet.
 */
#pragma once

/* ---- LCD: ST7701S, 480x480, MIPI-DSI video (DPI) mode, RGB565, 2 data lanes ---------------------- */
#define BOARD_LCD_H_RES              480
#define BOARD_LCD_V_RES              480
#define BOARD_LCD_BITS_PER_PIXEL     16
/* RESX, active low (FINDINGS 10.2 (b), 10.3 row 1). Pulsed on every boot before the init table, and on the wake path
 * when the panel was put to sleep with DCS. Vendor timing, traced in emu/ (0.13.4, 100 MIPS virtual): the pin is
 * driven low for 11.0 ms (from the driver's gpio_config; 5.8 ms after its explicit "low", which it holds for one
 * 10 ms tick), and the first DSI packet follows 109.2 ms after the release (the driver's tick + the app's
 * vTaskDelay(10)). m80fw holds it low for a fixed 10 ms (a busy wait: never shorter, whatever the tick phase) and
 * waits 120 ms after the release before the first command: the vendor's ~110 ms rounded up to the ST7701S's own
 * "no sleep-out within 120 ms of a reset" (the init table's sleep-out comes right after its first commands). */
#define BOARD_LCD_RST_GPIO           27
#define BOARD_LCD_RST_LOW_MS         10
#define BOARD_LCD_RST_WAIT_MS        120
#define BOARD_LCD_TE_GPIO            17     /* tearing effect, falling edge (0.13.4 no longer uses it; neither do we) */
/* GPIO20: the "refresh monitor" output of Espressif's mipi_dsi example, which both vendor builds configure as a
 * push-pull output at level 0 at the start of app_main and never touch again (FINDINGS 10.2 (b), row 4). Its board
 * function is unknown; held low like the vendor holds it (board_display_init). Nothing else uses it. */
#define BOARD_REFRESH_MON_GPIO       20

#define BOARD_MIPI_DSI_LANES         2
#define BOARD_MIPI_DSI_LANE_MBPS     500    /* matches the DSI host's lane-byte timing the stock firmware programs */
#define BOARD_MIPI_PHY_LDO_CHAN      3      /* internal LDO feeding the MIPI PHY (Espressif mipi_dsi example values) */
#define BOARD_MIPI_PHY_LDO_MV        2500

/* DPI timing, read back from the DSI host/bridge registers while the stock firmware ran */
#define BOARD_DPI_CLK_MHZ            20
#define BOARD_DPI_HSYNC              10
#define BOARD_DPI_HBP                20
#define BOARD_DPI_HFP                30
#define BOARD_DPI_VSYNC              10
#define BOARD_DPI_VBP                30
#define BOARD_DPI_VFP                30

/* ---- Backlight: LEDC low-speed channel 0 (both vendor builds: 13-bit duty, 5 kHz, active high; row 5) ---- */
#define BOARD_BL_GPIO                23
#define BOARD_BL_LEDC_TIMER          0
#define BOARD_BL_LEDC_CHANNEL        0
#define BOARD_BL_DUTY_BITS           13
#define BOARD_BL_FREQ_HZ             5000

/* ---- Touch: FocalTech FT5x06 on I2C0 ---------------------------------------------------------------- */
#define BOARD_TOUCH_I2C_PORT         0
#define BOARD_TOUCH_SDA_GPIO         7
#define BOARD_TOUCH_SCL_GPIO         8
#define BOARD_TOUCH_I2C_HZ           400000
#define BOARD_TOUCH_I2C_ADDR         0x38
#define BOARD_TOUCH_INT_GPIO         21     /* stock: falling-edge interrupt; we poll, so it is left unconfigured */
/* RSTN, active low (FINDINGS 10.2 (b), row 2). esp_lcd_touch_ft5x06 pulses it at init exactly as in the vendor build
 * (low for one tick -- 2.4 ms in the 0.13.4 trace -- then one tick before its first register write). The safe-mode
 * finger-hold check talks to the controller before that driver runs, so it pulses the line itself: low 10 ms, then
 * 10 ms before the first read (the driver's nominal pdMS_TO_TICKS(10) twice, as fixed busy waits). */
#define BOARD_TOUCH_RST_GPIO         22
#define BOARD_TOUCH_RST_LOW_MS       10
#define BOARD_TOUCH_RST_WAIT_MS      10

/* ---- microSD: SDMMC slot 0, 4-bit, powered by internal LDO channel 4 @ 3.3 V ---------------------- */
#define BOARD_SD_CLK_GPIO            43
#define BOARD_SD_CMD_GPIO            44
#define BOARD_SD_D0_GPIO             39
#define BOARD_SD_D1_GPIO             40
#define BOARD_SD_D2_GPIO             41
#define BOARD_SD_D3_GPIO             42
/* LDO channel 4 (VO4) at 3.3 V: the SD card's supply -- and, inferred (FINDINGS 10.2 (a)), the pad supply of GPIO39-48,
 * so also of the M-Panel contacts. Acquired once at a fixed 3300 mV (board_ldo_vo4_acquire(), the way the vendor's
 * SD init calls esp_ldo_acquire_channel) and never released: the safe-mode decision turns it on first thing, the SD
 * card bring-up uses it as it is (row 16). */
#define BOARD_SD_LDO_CHAN            4
#define BOARD_SD_LDO_MV              3300
#define BOARD_SD_MOUNT_POINT         "/sdcard"

/* ---- M-Panel pogo contacts: 8 lines read through a 3-bit analog mux --------------------------------- */
/* Read the way the vendor reads them (FINDINGS 10.2 (a)): selects push-pull outputs, mux data an input with the
 * internal pull-down, LDO channel 4 on. Rule (0.13.4): 0xFF = no M-Panel, any other value = a panel is fitted (bit 5
 * low "dark", bit 4 low "snowMonster"). bit n = contact n. */
#define BOARD_POGO_S0_GPIO           46
#define BOARD_POGO_S1_GPIO           47
#define BOARD_POGO_S2_GPIO           48
#define BOARD_POGO_MUX_GPIO          45
#define BOARD_POGO_NONE              0xFF
#define BOARD_POGO_SETTLE_MS         20     /* after power + pin set-up, before the first read [a guess; see safemode] */

/*
 * USB: the connector is on FSLS PHY 0 (GPIO24/25) [inferred]. FSLS PHY 1 is GPIO26/27, and GPIO27 is the LCD reset
 * above, so CONFIG_M80_BOARD_USB_PHY1 cannot be right for this board (components/board/Kconfig).
 *
 * Host-link UART (emulator / debug only): see CONFIG_M80_LINK_UART_* in components/m80link/Kconfig.
 * GPIO37/38 are UART0 (console) and GPIO34-38 are strapping pins, so they are avoided.
 */
