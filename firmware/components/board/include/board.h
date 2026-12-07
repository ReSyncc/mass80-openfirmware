/*
 * Board support for the MASS80 screen module: display, backlight, touch, SD card, pogo contacts.
 * Pins and constants: board_pins.h.
 */
#pragma once
#include <stdbool.h>
#include <stdint.h>
#include "esp_err.h"
#include "esp_lcd_types.h"
#include "esp_lcd_touch.h"
#include "lvgl.h"
#include "board_pins.h"

#ifdef __cplusplus
extern "C" {
#endif

/**
 * Hold GPIO20 low (as both vendor builds do), power the MIPI PHY, create the DSI bus + DBI command IO, pulse the
 * panel's reset (GPIO27) and run the ST7701 vendor init sequence.
 */
esp_err_t board_display_init(esp_lcd_panel_io_handle_t *io, esp_lcd_panel_handle_t *panel);
/**
 * The board's display-off path (re/FINDINGS.md 10.2 (d)). By default it does nothing to the panel: "off" is the
 * backlight at duty 0, which the caller (the power feature, through the brightness arbiter) has already set -- the
 * vendor firmware never sleeps the panel either; it keeps refreshing. With the DCS switch on
 * (board_display_set_dcs_sleep(true), control key dbg.panel_sleep) sleep is DCS display off (0x28) + sleep in (0x10)
 * as well, and waking a panel that was put to sleep that way pulses its reset (GPIO27) and sends the whole init
 * sequence again (~270 ms). Blocks; not from the LVGL or link task. The DPI stream and the frame buffer stay as they
 * are.
 */
esp_err_t board_display_sleep(bool sleep);
/** Run-time switch for board_display_sleep()'s DCS path (default off, not persisted). Any task. */
void board_display_set_dcs_sleep(bool on);
bool board_display_dcs_sleep(void);
/** The panel's RGB565 frame buffer (BOARD_LCD_H_RES x BOARD_LCD_V_RES), for observers only; NULL before init. */
const uint16_t *board_display_framebuffer(void);

/**
 * Backlight PWM. Starts at 0 % (off). Brightness arbiter: duty = min(user level, limit). board_backlight_set() is
 * the user's level (the `brightness` setting); board_backlight_set_limit() is the power feature's cap (100 = none;
 * dim, off and ramps). Any task.
 */
esp_err_t board_backlight_init(void);
esp_err_t board_backlight_set(uint8_t percent);   /* 0..100: the user's level */
esp_err_t board_backlight_set_limit(uint8_t percent);
uint8_t board_backlight_limit(void);
uint32_t board_backlight_duty(void);              /* raw LEDC duty currently programmed */

/** I2C0 (legacy driver, as the stock firmware) + FT5x06 controller, reset through GPIO22 by its driver first. */
esp_err_t board_touch_init(esp_lcd_touch_handle_t *touch);
/** The same; reset = false skips the driver's reset pulse -- for safe mode when its finger check has just reset the
 *  controller (it is scanning already: a new reset would hide a finger still on the screen for ~300 ms, and that
 *  finger would then arrive as a fresh press on a button). */
esp_err_t board_touch_init_ex(esp_lcd_touch_handle_t *touch, bool reset);

/** Start esp_lvgl_port with the panel and touch controller; returns the LVGL display. */
esp_err_t board_lvgl_start(esp_lcd_panel_io_handle_t io, esp_lcd_panel_handle_t panel,
                           esp_lcd_touch_handle_t touch, lv_display_t **disp);

/**
 * LDO channel 4 at BOARD_SD_LDO_MV (fixed voltage): the SD card's supply and, inferred, the pogo contacts' pad
 * supply. The first successful call turns it on; it stays on for good. Idempotent and cheap; any task; no driver
 * state besides the LDO driver's -- safe as the first thing of app_main.
 */
esp_err_t board_ldo_vo4_acquire(void);

/** Mount the microSD card (FAT) at BOARD_SD_MOUNT_POINT. Never formats. */
esp_err_t board_sd_mount(void);
bool board_sd_mounted(void);
/** Total / free bytes of the mounted card (0/0 when not mounted). */
void board_sd_usage(uint64_t *total, uint64_t *free_bytes);

/**
 * Read the 8 M-Panel contacts through the mux the vendor's way (LDO channel 4 on, GPIO45 with its pull-down; the
 * first call sets that up and waits BOARD_POGO_SETTLE_MS): bit n = level of contact n. BOARD_POGO_NONE (0xFF) = no
 * M-Panel. A failure to power the pads still reads, so the value may then be meaningless.
 */
uint8_t board_pogo_read(void);

#ifdef __cplusplus
}
#endif
