/*
 * m80fw -- open firmware for the MW Keys MASS80 screen module (ESP32-P4).
 *
 * Boot order: safe-mode decision (FIRST: before anything that can hang or give up the USB-Serial-JTAG -- see
 *             components/safemode; it also turns on LDO channel 4 for the M-Panel contacts and watches the touch
 *             controller -- reset first unless the boot is a power-on) -> log forwarding for the host link
 *             (services/logfwd.h; normal start-up only), then the start-up stages the start-up screen shows
 *             (components/boot, boot_stage.h):
 *   display   settings (NVS: brightness, the stored theme id) -> backlight PWM (off) -> display (GPIO20 low, LCD reset
 *             pulse on GPIO27) -> touch (reset pulse on GPIO22, unless the finger check left the controller
 *             running) -> LVGL -> the start-up screen drawn -> backlight on
 *   storage   pogo read -> SD card (LDO 4 already on)
 *   settings  M80_PHASE_SETTINGS hooks before the boot activation
 *   profile   the boot activation (profile_boot, M80_PHASE_SETTINGS 900: the profile component signals this stage)
 *   screens   ui_init + M80_PHASE_UI under the start-up screen -> host link (services registered before the link
 *             task starts; the hw profile routes the USB connector to USB_OTG11 here)
 * then the start-up screen holds all twelve segments lit and cuts to Home. The hardware steps keep the order the
 * hardware-alignment contract fixed (display, touch, pogo, SD, USB); what moved is M80_PHASE_SETTINGS and the UI,
 * now after the SD card, and the backlight, now on as soon as the start-up screen is drawn.
 *
 * Features are not named here: each is a component that self-registers (m80_reg.h, ui_screen.h, boot_stage.h). This
 * file only runs the boot phases their M80_INIT hooks attach to (M80_PHASE_SETTINGS / _UI / _LINK), signals the
 * start-up stages and wires the link task's poll to the M80_TICK hooks.
 */
#include "esp_log.h"
#include "esp_lvgl_port.h"
#include "appstate.h"
#include "board.h"
#include "boot.h"
#include "logfwd.h"
#include "m80_link_esp.h"
#include "m80_reg.h"
#include "safemode.h"
#include "services.h"
#include "ui.h"

static const char *TAG = "m80fw";

#define HOME_WAIT_MS 3000   /* the cut comes motion.boot-hold (150 ms) after the last stage, or later, at least */
                            /* motion.boot-min (500 ms) after the backlight; this only bounds a stuck LVGL task */

void app_main(void)
{
    safemode_early(); /* must stay the first statement: returns only if the normal start-up may go on */
    logfwd_start();   /* normal start-up only: from here log lines are also kept for the host link (services/logfwd.h) */
    ESP_LOGI(TAG, "version %s, build %s", services_fw_version(), services_build()); /* which image runs */
    appstate_init();

    boot_stage_start(BOOT_STAGE_DISPLAY);
    ESP_ERROR_CHECK(settings_init());
    ESP_ERROR_CHECK(board_backlight_init());

    esp_lcd_panel_io_handle_t io;
    esp_lcd_panel_handle_t panel;
    SAFEMODE_DEBUG_POINT(SAFEMODE_DBG_BEFORE_DISPLAY); /* test builds only */
    ESP_ERROR_CHECK(board_display_init(&io, &panel));

    esp_lcd_touch_handle_t touch = NULL;
    /* not reset again if the start-up finger check left it running (a reset would make it calibrate afresh) */
    if (board_touch_init_ex(&touch, !safemode_touch_running()) != ESP_OK) {
        ESP_LOGE(TAG, "touch init failed; continuing without touch");
        touch = NULL;
    }

    lv_display_t *disp;
    ESP_ERROR_CHECK(board_lvgl_start(io, panel, touch, &disp));
    boot_screen_show(disp); /* in the frame buffer before the backlight turns on */
    ESP_ERROR_CHECK(board_backlight_set(settings_brightness()));
    ESP_ERROR_CHECK(esp_lcd_panel_disp_on_off(panel, true));
    boot_screen_lit();

    boot_stage_start(BOOT_STAGE_STORAGE);
    uint8_t pogo = board_pogo_read();
    appstate_set_pogo(pogo);
    /* the vendor 0.13.4 rule (re/FINDINGS.md 10.2 (a)): all eight contacts high = no M-Panel, anything else = a panel */
    ESP_LOGI(TAG, "pogo contacts: 0x%02X (%s)", pogo, pogo == BOARD_POGO_NONE ? "M-Panel not detected" : "M-Panel present");
    board_sd_mount(); /* optional: nothing needs the card yet */

    boot_stage_start(BOOT_STAGE_SETTINGS);
    m80_reg_run_init(M80_PHASE_SETTINGS, NULL); /* the profile component signals BOOT_STAGE_PROFILE (profile_boot) */

    boot_stage_start(BOOT_STAGE_SCREENS);
    if (lvgl_port_lock(0)) {
        boot_screen_cover(true); /* built under the start-up screen: not drawn until the cut */
        ui_init(disp);
        m80_reg_run_init(M80_PHASE_UI, NULL);
        boot_screen_cover(false);
        lvgl_port_unlock();
    }

    m80_link_t *link;
    ESP_ERROR_CHECK(m80_link_esp_create(m80_transport_default(), services_on_rx, NULL, &link));
    SAFEMODE_DEBUG_POINT(SAFEMODE_DBG_AFTER_USB); /* test builds only: the hw transport has switched the USB PHY */
    services_register(link);                                /* every registered channel */
    m80_reg_run_init(M80_PHASE_LINK, link);
    m80_link_esp_set_poll_hook(link, services_poll, NULL);  /* M80_TICK hooks, on the link task */
    ESP_ERROR_CHECK(m80_link_esp_run(link));

    boot_finish();                 /* every stage complete: all twelve lit, then the cut to Home */
    boot_wait_home(HOME_WAIT_MS);  /* start-up ends with Home on the panel */
    ESP_LOGI(TAG, "ready");
}
