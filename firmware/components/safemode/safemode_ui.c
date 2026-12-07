/*
 * The safe-mode loop and its one screen (docs/contracts/safemode "Safe mode behaviour").
 *
 * USB: TinyUSB is never started and the connector stays with the USB-Serial-JTAG that safemode_early() put there
 * (safemode_usb.c): the flashing tool's own reset reaches the ROM downloader, and the console (UART0 + the
 * USB-Serial-JTAG secondary console in the hw profile) carries the log. This loop watches for the host's bus reset of
 * the console (the USB line on the screen says whether one came), and if this boot had to take the connector back
 * from the link port and none comes within SM_USB_HOST_WAIT_MS it restarts once through the RTC watchdog's full reset
 * (layer (b), safemode_escalate()). No SD card, no link, no plugins, no NVS, no sleep logic.
 *
 * Watchdogs stay on: this loop is subscribed to the task watchdog and feeds it and the RTC watchdog.
 *
 * Display: best effort, on its own task pinned to core 1 at the idle priority. A missing or dead panel can make the
 * DSI driver spin forever (its read and FIFO waits are unbounded busy loops); that only stalls that task -- it is
 * time-sliced with core 1's idle task, which keeps feeding the task watchdog -- and after DISPLAY_BUDGET_MS the loop
 * suspends it (safe mode goes on over USB; core 1 is free again). If the panel comes up: the reason, the firmware
 * version, the USB line and two buttons -- "Start normally" (restart once without the checks) and "Flash mode" (the
 * flash-mode screen, nothing else: the console stays on the connector; the flashing tool resets the chip into the
 * ROM downloader over it). Flash mode (REBOOT "bootloader", Settings' "Enter flash mode", that button)
 * shows design/components/keyboard/flash-mode-screen.md: "Ready to install firmware" and, if touch works, "Leave
 * flash mode" (a normal restart). Safe mode never times out into a normal start.
 */
#include <ctype.h>
#include <stdio.h>
#include <string.h>
#include "safemode.h"
#include "safemode_copy.h"
#include "safemode_internal.h"
#include "board.h"
#include "esp_app_desc.h"
#include "esp_lcd_panel_ops.h"
#include "esp_log.h"
#include "esp_lvgl_port.h"
#include "esp_task_wdt.h"
#include "esp_timer.h"
#include "freertos/FreeRTOS.h"
#include "freertos/task.h"
#include "lvgl.h"
#include "ui_fonts.h"  /* ui_font_fixed(): the compiled-in Geist fonts, plain constants (no ui code runs in safe mode) */
#include "ui_tokens.h" /* UI_FIXED_* colours, UI_SIZE_* / UI_SPACE_*: constants */

static const char *TAG = "safemode";

/* Screen geometry (design/components/keyboard/safe-mode-screen.md "Anatomy"; 480 x 480): everything left-aligned at
 * x 16, square corners, no icons. tests/test_m80fw_safemode*.py taps the button centres. */
#define SM_X UI_SIZE_MARGIN                             /* 16 */
#define SM_W (UI_SIZE_CANVAS - 2 * UI_SIZE_MARGIN)      /* 448 */
#define HDR_Y 16                                        /* the header row, 24 px: label and version centred in it */
#define HDR_H 24
#define USB_Y (HDR_Y + HDR_H + UI_SPACE_2)              /* 48: the USB line, type.text-s (20), muted */
#define TITLE_Y 196                                     /* the reason, type.text-m (24) */
#define LINES_Y (TITLE_Y + UI_TYPE_LINE_TEXT_M + UI_SPACE_2) /* 228: three type.text-s lines (20 each), touching */
#define BTN_H 72
#define BTN_START_Y 312                                 /* "Start normally": centre (240, 348) */
#define BTN_FLASH_Y (BTN_START_Y + BTN_H + UI_SPACE_2)  /* "Flash mode":     centre (240, 428) */
/* the flash-mode screen (design/components/keyboard/flash-mode-screen.md): the same header, the text block moved down
 * above its one button, which takes the lower safe-mode button's box */
#define FL_TITLE_Y 276                                  /* "Ready to install firmware", type.text-m (24) */
#define FL_LINES_Y (FL_TITLE_Y + UI_TYPE_LINE_TEXT_M + UI_SPACE_2) /* 308: three type.text-s lines, touching */
#define BTN_LEAVE_Y BTN_FLASH_Y                         /* "Leave flash mode": centre (240, 428) */
#define BTN_OUTLINE 2                                   /* drawn inside the box */
#define BTN_PAD UI_SPACE_6                              /* label at x 40 */
#define BACKLIGHT_PCT 60

/* Fixed, theme-independent colours (design/components/keyboard/safe-mode-screen.md): safe mode looks the same whatever
 * theme was active and never reads one -- no token table, no profile, no SD card -- so only the generated UI_FIXED_*
 * constants (ui_tokens.h), and only the compiled-in Geist faces (never the Alexandria of the typeface switch).
 * Rectangles only: flat fills and outlines, no gradients, shadows, radius or alpha. */
#define SM_C_BG    UI_FIXED_BG_RGB888      /* background, pressed label */
#define SM_C_TEXT  UI_FIXED_TEXT_RGB888    /* label, title, outlines, pressed fill */
#define SM_C_MUTED UI_FIXED_MUTED_RGB888   /* version, the three lines */
#define DISPLAY_BUDGET_MS 2000   /* the normal bring-up takes a few hundred ms */

enum { ACTION_NONE, ACTION_START, ACTION_FLASH, ACTION_LEAVE };
#define REPRINT_AFTER_HOST_MS 1000u    /* the start-up lines again on the console, this long after a host reset it */
static volatile int s_action;
static volatile bool s_flash_screen;     /* the flash-mode screen instead of the safe-mode one */
static volatile bool s_has_touch;        /* the touch controller came up: a button can really be pressed */
static volatile bool s_screen_built;     /* the display task built the first screen */
static volatile bool s_display_done;     /* the display task finished (screen up or gave up by itself) */
static char s_why[40];
static sm_copy_t s_copy;                 /* the screen's words for this cause */
static lv_obj_t *volatile s_usb_label;   /* the USB line (set once the screen is built) */
static char s_usb_text[SM_USB_LINE_MAX]; /* what it shows (safe-mode loop; drawn under the LVGL lock) */
static const sm_result_t *s_res;

/* A button acts on release inside (safe-mode-screen.md "Behaviour"). LVGL keeps a press locked to the button it began
 * on and would click it on release anywhere: a finger that slides off cancels the press instead (the button lets go
 * of its pressed look at once, and the release does nothing). */
static void on_button(lv_event_t *e)
{
    lv_obj_t *b = lv_event_get_current_target(e);
    if (lv_event_get_code(e) == LV_EVENT_PRESSING) {
        lv_indev_t *indev = lv_event_get_indev(e);
        lv_point_t p;
        lv_area_t a;
        lv_indev_get_point(indev, &p);
        lv_obj_get_coords(b, &a);
        if (p.x < a.x1 || p.x > a.x2 || p.y < a.y1 || p.y > a.y2) {
            lv_obj_remove_state(b, LV_STATE_PRESSED);
            lv_indev_wait_release(indev);
        }
        return;
    }
    s_action = (int)(intptr_t)lv_event_get_user_data(e);     /* acted on by the safe-mode loop, not here */
}

/* A one-line label of a type role in Geist (ui_font_fixed), left-aligned at (x, y), never wrapped (cut with "..."
 * at w, which the copy is written not to reach). */
static lv_obj_t *label(lv_obj_t *parent, ui_type_t role, uint32_t rgb, int32_t x, int32_t y, int32_t w,
                       const char *text)
{
    lv_obj_t *l = lv_label_create(parent);
    lv_obj_remove_style_all(l);
    lv_obj_set_style_text_font(l, ui_font_fixed(role), 0);
    lv_obj_set_style_text_letter_space(l, ui_type_info(role)->tracking, 0);
    lv_obj_set_style_text_color(l, lv_color_hex(rgb), 0);
    lv_label_set_long_mode(l, LV_LABEL_LONG_DOT);
    if (w > 0) lv_obj_set_width(l, w);
    lv_label_set_text(l, text);
    lv_obj_set_pos(l, x, y);
    return l;
}

/* 448 x 72, a 2 px outline inside the box, no fill; pressed: filled with the text colour, label inverted. The label
 * (type.text-m) sits 24 px in, vertically centred, and takes its colour from the button's state. */
static void button(lv_obj_t *parent, const char *text, int32_t y, int action)
{
    lv_obj_t *b = lv_button_create(parent);
    lv_obj_remove_style_all(b);              /* none of the theme's radius / shadow / pressed filter */
    lv_obj_set_pos(b, SM_X, y);
    lv_obj_set_size(b, SM_W, BTN_H);
    lv_obj_set_style_bg_opa(b, LV_OPA_TRANSP, 0);
    lv_obj_set_style_bg_opa(b, LV_OPA_COVER, LV_STATE_PRESSED);
    lv_obj_set_style_bg_color(b, lv_color_hex(SM_C_TEXT), LV_STATE_PRESSED);
    lv_obj_set_style_border_width(b, BTN_OUTLINE, 0);
    lv_obj_set_style_border_color(b, lv_color_hex(SM_C_TEXT), 0);
    lv_obj_set_style_border_opa(b, LV_OPA_COVER, 0);
    lv_obj_set_style_radius(b, 0, 0);
    lv_obj_set_style_text_color(b, lv_color_hex(SM_C_TEXT), 0);
    lv_obj_set_style_text_color(b, lv_color_hex(SM_C_BG), LV_STATE_PRESSED);
    lv_obj_add_event_cb(b, on_button, LV_EVENT_CLICKED, (void *)(intptr_t)action);
    lv_obj_add_event_cb(b, on_button, LV_EVENT_PRESSING, (void *)(intptr_t)action);
    lv_obj_t *l = lv_label_create(b);
    lv_obj_remove_style_all(l);              /* the colour is inherited from the button's state */
    lv_obj_set_style_text_font(l, ui_font_fixed(UI_TYPE_TEXT_M), 0);
    lv_label_set_text(l, text);
    lv_obj_align(l, LV_ALIGN_LEFT_MID, BTN_PAD - BTN_OUTLINE, 0); /* (LVGL aligns inside the border) */
}

/* A blank screen with the header row: `name` left, the firmware version right (type.mono-s, uppercase, its 20 px line
 * centred in the 24 px row). */
static lv_obj_t *screen_with_header(const char *name)
{
    lv_obj_t *scr = lv_screen_active();
    s_usb_label = NULL;
    lv_obj_clean(scr);
    lv_obj_set_style_bg_color(scr, lv_color_hex(SM_C_BG), 0);
    lv_obj_set_style_bg_opa(scr, LV_OPA_COVER, 0);
    lv_obj_remove_flag(scr, LV_OBJ_FLAG_SCROLLABLE);
    const int32_t hdr_y = HDR_Y + (HDR_H - UI_TYPE_LINE_MONO_S) / 2;
    label(scr, UI_TYPE_MONO_S, SM_C_TEXT, SM_X, hdr_y, 0, name);
    char ver[40];
    snprintf(ver, sizeof ver, "M80FW %s", esp_app_get_description()->version);
    for (char *c = ver; *c; c++) *c = (char)toupper((unsigned char)*c);
    lv_obj_t *v = label(scr, UI_TYPE_MONO_S, SM_C_MUTED, 0, hdr_y, 0, ver);
    /* right edge at 464; the browser keeps the trailing tracking inside the box, LVGL drops it: keep it here too, or
     * the last glyph's ink would overhang the margin */
    lv_obj_align(v, LV_ALIGN_TOP_RIGHT, -(UI_SIZE_MARGIN + ui_type_info(UI_TYPE_MONO_S)->tracking), hdr_y);
    return scr;
}

/* The flash-mode screen: "Ready to install firmware", what the keyboard is doing and how to leave, and -- only if a
 * touch on it really restarts the keyboard -- the "Leave flash mode" button (a normal restart). Never dims. */
static void build_flash_screen(void)
{
    lv_obj_t *scr = screen_with_header("FLASH MODE");
    sm_copy_t c;
    sm_flash_copy(s_has_touch, &c);
    label(scr, UI_TYPE_TEXT_M, SM_C_TEXT, SM_X, FL_TITLE_Y, SM_W, c.title);
    for (int i = 0; i < SM_COPY_LINES; i++)
        label(scr, UI_TYPE_TEXT_S, SM_C_MUTED, SM_X, FL_LINES_Y + i * UI_TYPE_LINE_TEXT_S, SM_W, c.line[i]);
    if (s_has_touch) button(scr, "Leave flash mode", BTN_LEAVE_Y, ACTION_LEAVE);
    for (lv_indev_t *i = lv_indev_get_next(NULL); i; i = lv_indev_get_next(i)) lv_indev_wait_release(i);
}

static void build_safe_screen(void)
{
    lv_obj_t *scr = screen_with_header("SAFE MODE");

    /* the USB line: whether the console is on the bus and what this boot did to put it there */
    s_usb_label = label(scr, UI_TYPE_TEXT_S, SM_C_MUTED, SM_X, USB_Y, SM_W, s_usb_text);

    /* the reason and what the two ways out do, directly above the buttons */
    label(scr, UI_TYPE_TEXT_M, SM_C_TEXT, SM_X, TITLE_Y, SM_W, s_copy.title);
    for (int i = 0; i < SM_COPY_LINES; i++)
        label(scr, UI_TYPE_TEXT_S, SM_C_MUTED, SM_X, LINES_Y + i * UI_TYPE_LINE_TEXT_S, SM_W, s_copy.line[i]);

    button(scr, "Start normally", BTN_START_Y, ACTION_START);
    button(scr, "Flash mode", BTN_FLASH_Y, ACTION_FLASH);
    /* "finger held" puts us here with the finger still down: lifting it must not click whatever button it is on */
    for (lv_indev_t *i = lv_indev_get_next(NULL); i; i = lv_indev_get_next(i)) lv_indev_wait_release(i);
}

static void build_screen(void)
{
    if (s_flash_screen) build_flash_screen();
    else build_safe_screen();
}

/* Ends by suspending itself rather than deleting itself, so the safe-mode loop may suspend it at any time. */
static void __attribute__((noreturn)) display_done(void)
{
    s_display_done = true;
    for (;;) vTaskSuspend(NULL);
}

static void display_task(void *arg)
{
    (void)arg;
    esp_err_t err = board_backlight_init();
    if (err != ESP_OK) ESP_LOGW(TAG, "safe mode: backlight unavailable (%s)", esp_err_to_name(err));
    esp_lcd_panel_io_handle_t io;
    esp_lcd_panel_handle_t panel;
    err = board_display_init(&io, &panel);
    if (err != ESP_OK) {
        ESP_LOGW(TAG, "safe mode: no display (%s); safe mode continues over USB", esp_err_to_name(err));
        display_done();
    }
    esp_lcd_touch_handle_t touch = NULL;
    /* not reset again if the finger check has just done so: a finger still down from "finger held" must be seen at
     * once, so that the screen's lv_indev_wait_release() holds it off the buttons until it is lifted */
    if (board_touch_init_ex(&touch, !safemode_touch_running()) != ESP_OK) {
        ESP_LOGW(TAG, "safe mode: no touch; the buttons cannot be used");
        touch = NULL;
    }
    s_has_touch = touch != NULL;
    lv_display_t *disp;
    err = board_lvgl_start(io, panel, touch, &disp);
    if (err != ESP_OK) {
        ESP_LOGW(TAG, "safe mode: no LVGL (%s)", esp_err_to_name(err));
        display_done();
    }
    if (lvgl_port_lock(1000)) {
        build_screen();
        s_screen_built = true;
        lvgl_port_unlock();
    }
    board_backlight_set(BACKLIGHT_PCT);
    esp_lcd_panel_disp_on_off(panel, true);
    ESP_LOGI(TAG, "%s screen up%s", s_flash_screen ? "flash mode" : "safe mode", touch ? "" : " (no touch)");
    display_done();
}

/* The USB line's words for the console's state now. */
static void usb_text(char *buf, size_t n)
{
    const sm_usb_info_t u = sm_usb_info();
    const sm_usb_view_t v = { .host = u.host_ms >= 0, .acted = u.acted, .full_reset = s_res->escalated,
                              .gap_ms = u.gap_ms };
    sm_usb_line(&v, buf, n);
}

/* Redraw the USB line if its words changed (the safe-mode loop, every 50 ms). */
static void usb_line_update(void)
{
    char t[SM_USB_LINE_MAX];
    usb_text(t, sizeof t);
    if (strcmp(t, s_usb_text) == 0) return;
    lv_obj_t *l = s_usb_label;                 /* (the flash-mode screen has no USB line: the log still says it) */
    if (l && !lvgl_port_lock(100)) return;
    snprintf(s_usb_text, sizeof s_usb_text, "%s", t);
    if (l) {
        lv_label_set_text(l, s_usb_text);
        lvgl_port_unlock();
    }
    ESP_LOGI(TAG, "safe mode: %s", s_usb_text);
}

static void log_safe_line(void)
{
    ESP_LOGW(TAG, "SAFE MODE (%s%s): USB-Serial-JTAG on the connector, no SD / link / NVS. Flash with the "
                  "flashing tool now, or use the screen: Start normally / Flash mode", s_why,
             s_res->flash ? ", flash mode" : "");
}

void safemode_run(const sm_result_t *res)
{
    s_res = res;
    s_flash_screen = res->flash;               /* REBOOT "bootloader", Settings, or carried through layer (b) */
    sm_reason_text(res->reason, res->failed_starts, s_why, sizeof s_why);
    sm_screen_copy(res->reason, res->failed_starts, &s_copy);   /* (unused with the flash flag: the flash-mode screen) */
    usb_text(s_usb_text, sizeof s_usb_text);
    log_safe_line();
    ESP_LOGI(TAG, "safe mode: %s", s_usb_text);   /* (and again whenever it changes: usb_line_update) */

    /* watchdogs: this loop feeds the task watchdog (the idle tasks are watched as always) and the RTC watchdog */
    esp_task_wdt_add(NULL);
    TaskHandle_t display = NULL;
    if (xTaskCreatePinnedToCore(display_task, "sm_display", 6144, NULL, tskIDLE_PRIORITY, &display, 1) != pdPASS) {
        ESP_LOGW(TAG, "safe mode: no display task");
        display = NULL;
    }

    bool reprinted = false;
    for (uint32_t n = 0;; n++) {
        esp_task_wdt_reset();
        safemode_rwdt_feed();
        SAFEMODE_DEBUG_POINT(SAFEMODE_DBG_SAFE_MODE);
        /* USB: watch for the host, layer (b) if none comes */
        const bool host = sm_usb_poll();
        const sm_usb_info_t u = sm_usb_info();
        /* the console was off the bus while they were printed: once more, REPRINT_AFTER_HOST_MS after the host reset
         * it -- at the reset itself the host is still enumerating it, nothing drains the FIFO yet and the console
         * driver drops what does not fit (0.1.1 printed them at once: the unit's console showed none of them) */
        if (host && !reprinted && u.acted &&
            (uint32_t)(esp_timer_get_time() / 1000) - u.attach_ms - (uint32_t)u.host_ms >= REPRINT_AFTER_HOST_MS) {
            reprinted = true;
            safemode_log_boot_lines();
            log_safe_line();
        }
        if (!u.released && sm_usb_should_escalate(safemode_reset_kind(), res, u.acted, host,
                                                  (uint32_t)(esp_timer_get_time() / 1000) - u.attach_ms))
            safemode_escalate(s_flash_screen);
        usb_line_update();
        if (display && !s_display_done && n * 50 >= DISPLAY_BUDGET_MS) {
            vTaskSuspend(display);           /* stuck in the panel driver: give up on the screen */
            display = NULL;
            ESP_LOGW(TAG, "safe mode: the display did not come up within %d ms; continuing without it",
                     DISPLAY_BUDGET_MS);
        }
        if (s_action == ACTION_START) safemode_start_normally();
        if (s_action == ACTION_FLASH) {         /* safe mode's "Flash mode": the flash-mode screen, nothing else */
            s_action = ACTION_NONE;
            /* The console stays as it is: in safe mode it is already on the connector. 0.1.1 took it off the bus for
             * a second here (USJ pad off) and waited for the host to reset it again; on the unit the pad going off
             * does not drop the USJ's D+ pull-up, so the host never saw a disconnect, never reset the USJ, and layer
             * (b) restarted 3 s later (into safe mode, not flash mode). If no host has the console yet, the boot's own
             * layer (b) watch goes on as before -- now carrying flash mode. */
            ESP_LOGW(TAG, "Flash mode: the flash-mode screen; USB console unchanged (%s)",
                     sm_usb_poll() ? "a host has it" : "no host yet");
            s_flash_screen = true;
            if (s_screen_built && lvgl_port_lock(1000)) {
                build_screen();
                lvgl_port_unlock();
                ESP_LOGI(TAG, "flash mode screen up");
            }
        }
        if (s_action == ACTION_LEAVE) {         /* "Leave flash mode": a normal restart (the start-up checks run) */
            ESP_LOGW(TAG, "leave flash mode: restarting normally");
            safemode_restart(SAFEMODE_RESTART_NORMAL);
        }
        if (n % 200 == 199) ESP_LOGI(TAG, "safe mode (%s): waiting for the flashing tool or a button", s_why);
        vTaskDelay(pdMS_TO_TICKS(50));
    }
}
