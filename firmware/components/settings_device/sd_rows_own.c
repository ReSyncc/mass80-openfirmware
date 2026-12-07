/*
 * The Settings page's own rows (docs/contracts/settings-device/README.md, the table of "The Settings page"):
 *   main   Brightness (slider, 100) with its report key `brightness`
 *   keyboard  About (link, 900: the Keyboard page's last row, docs/contracts/clock/ C-D1; the page is the clock's)
 *   about  Firmware (100), Build (110), Built (120), Keyboard (200), Storage (300), Computer (400): detail rows;
 *          Restart (link, 900) to the confirmation page: "Restart" (safemode_restart NORMAL), "Restart in safe mode"
 *          (SAFE), "Cancel"; Enter flash mode (link, 910) to its confirmation page: "Enter flash mode"
 *          (safemode_restart BOOTLOADER, the entry point of control REBOOT {"mode": "bootloader"}), "Cancel".
 *          The confirmation pages are data (sd_confirm(), sd_fmt.c), built the same way here.
 * About's layout and the flash-mode strings: design/screens/keyboard/settings.md (approved by the owner, 2026-11-14).
 * The rows of other features register themselves from their own components (theme-fw: Theme; power-fw2: Sleep now,
 * Keep awake, Clear ghosting).
 */
#include <stdio.h>
#include <string.h>
#include "appstate.h"
#include "board.h"
#include "esp_app_desc.h"
#include "esp_log.h"
#include "esp_mac.h"
#include "esp_timer.h"
#include "safemode.h"
#include "sd_fmt.h"
#include "sd_internal.h"
#include "sd_ui.h"
#include "services.h"
#include "settings_device.h"

static const char *TAG = "settings_device";

/* ------------------------------------------------------------------------------------------------ Brightness */
/* Dragging sets the backlight live (board_backlight_set: the user's level under the power feature's cap); release
 * stores it (settings_set_brightness, NVS) and reports it (CHANGED "brightness"). Nobody owns brightness in v1: the
 * service answers ERR 4 and the keyboard keeps its value (README "Brightness in v1"). With no computer attached the
 * value is applied and stored only. */
static volatile int s_drag = -1;        /* the level while a finger drags (LVGL task), -1 otherwise */
static volatile uint8_t s_delivered;    /* the level before the first unanswered keyboard change: a refusal's revert */

static int clamp_level(int v) { return v < SD_BRIGHTNESS_MIN ? SD_BRIGHTNESS_MIN : v > 100 ? 100 : v; }

static int bright_level(void *ctx)
{
    (void)ctx;
    int d = s_drag;
    return d >= 0 ? d : settings_brightness();
}

static void bright_on_level(void *ctx, int level, bool released)
{
    (void)ctx;
    level = clamp_level(level);
    board_backlight_set((uint8_t)level); /* live */
    if (!released) {
        s_drag = level;
        return;
    }
    uint8_t before = settings_brightness();
    if (!sd_pending("brightness")) s_delivered = before;
    if (settings_set_brightness((uint8_t)level) != ESP_OK) ESP_LOGW(TAG, "brightness %d not stored", level);
    s_drag = -1;
    if (level != before) {
        bool reported = sd_changed("brightness"); /* false: no computer attached -- it stays on the keyboard */
        ESP_LOGI(TAG, "brightness %d%% set on the keyboard (%s)", level, reported ? "reported" : "not reported");
    }
}

static bool bright_encode(void *ctx, m80_cbor_writer_t *w)
{
    (void)ctx;
    m80_cbor_put_uint(w, settings_brightness());
    return true;
}

static void bright_outcome(void *ctx, sd_outcome_t o, const char *reason)
{
    (void)ctx;
    if (o == SD_OUTCOME_REJECTED) { /* the computer refused it: back to the value it last delivered */
        uint8_t v = s_delivered;
        ESP_LOGI(TAG, "brightness refused (%s): back to %u%%", reason ? reason : "", v);
        board_backlight_set(v);
        settings_set_brightness(v);
    }
    /* OK: the normal path brings the state; DROPPED (ERR 4 in v1, ERR 1, another computer): the local value stays */
}

SD_KEY(brightness_key, .key = "brightness", .label = "Brightness", .encode = bright_encode, .outcome = bright_outcome);
SD_ROW(brightness, .page = SD_PAGE_MAIN, .order = 100, .kind = SD_ROW_SLIDER, .label = "Brightness", .glyph = "sun",
       .hue = UI_HUE_YELLOW, .level = bright_level, .on_level = bright_on_level);

/* Seed the revert value at boot (NVS loaded). */
static void bright_boot(m80_link_t *link)
{
    (void)link;
    s_delivered = settings_brightness();
}
M80_INIT(settings_device_brightness, M80_PHASE_SETTINGS, 1000, bright_boot);

/* ------------------------------------------------------------------------------------------------ About */
/* the firmware version: PROJECT_VER of firmware/CMakeLists.txt, its one source, through the app descriptor */
static const char *fw_version(void) { return esp_app_get_description()->version; }

static void firmware_value(void *ctx, char *buf, size_t n)
{
    (void)ctx;
    snprintf(buf, n, M80FW_NAME " %s", fw_version());
}

static void about_fill(void *ctx, lv_obj_t *body)
{
    (void)ctx;
    lv_obj_set_pos(body, SD_X, SD_LIST_Y); /* a list sub-page: its rows start at y 48 like the main page's */
    lv_obj_set_size(body, SD_W, SD_LIST_H);
    sd_rows_fill(body, SD_PAGE_ABOUT);
}

SD_ROW(about, .page = SD_PAGE_KEYBOARD, .order = 900, .kind = SD_ROW_LINK, .label = "About", .glyph = "about",
       .hue = UI_HUE_BLUE, .value = firmware_value, .build_subpage = about_fill);

static void keyboard_value(void *ctx, char *buf, size_t n)
{
    (void)ctx;
    static uint8_t mac[6];
    static bool have;
    if (!have) have = esp_read_mac(mac, ESP_MAC_BASE) == ESP_OK; /* the HELLO device_id */
    sd_fmt_keyboard(buf, n, have ? mac : NULL, sizeof mac);
}

/* The SD card's usage: measured when About opens and every 5 s while it shows (a FAT free-space query is not for
 * every refresh). */
static void storage_value(void *ctx, char *buf, size_t n)
{
    (void)ctx;
    static char s_text[40];
    static int64_t s_at;
    int64_t now = esp_timer_get_time();
    if (!s_text[0] || now - s_at > 5000000 || now - s_at < 0) {
        uint64_t total = 0, free_bytes = 0;
        bool mounted = board_sd_mounted();
        if (mounted) board_sd_usage(&total, &free_bytes);
        char v[40];
        sd_fmt_storage(v, sizeof v, mounted, total, free_bytes);
        if (strcmp(v, "NO CARD") == 0) snprintf(s_text, sizeof s_text, "\tNO CARD"); /* a state: muted */
        else snprintf(s_text, sizeof s_text, "%s", v);
        s_at = now;
    }
    snprintf(buf, n, "%s", s_text);
}

static void computer_value(void *ctx, char *buf, size_t n)
{
    (void)ctx;
    if (appstate_linked()) {
        char name[48];
        sd_computer_name(name, sizeof name);
        snprintf(buf, n, "\1%s", name); /* the ok dot and the name as written */
    } else {
        snprintf(buf, n, "\2\tNO COMPUTER"); /* the off dot, muted */
    }
}

/* Build: the first 8 characters of the build id control INFO / HELLO "build" report (services_build(): "<16 hex
 * digits>-<profile>") with the profile suffix ("e82efec3-hw"), or without it if that does not fit the detail row's
 * 320 px (it always does). */
static void build_value(void *ctx, char *buf, size_t n)
{
    (void)ctx;
    static char s_text[32];
    if (!s_text[0]) {
        sd_fmt_build(s_text, sizeof s_text, services_build(), true);
        if (sd_text_w(UI_TYPE_MONO_S, s_text) > SD_DETAIL_VALUE_W)
            sd_fmt_build(s_text, sizeof s_text, services_build(), false);
    }
    snprintf(buf, n, "%s", s_text);
}

/* Built: the app descriptor's build date and time, "14 NOV 2026 09:32". (ESP-IDF stamps them when esp_app_desc.c is
 * compiled: a version bump or a clean build renews them, an incremental build may keep the earlier ones.) */
static void built_value(void *ctx, char *buf, size_t n)
{
    (void)ctx;
    const esp_app_desc_t *d = esp_app_get_description();
    char t[32];
    sd_fmt_built(t, sizeof t, d->date, d->time);
    if (t[0]) snprintf(buf, n, "%s", t);
    else snprintf(buf, n, "\tNOT RECORDED"); /* (a build without the stamp: a state, muted) */
}

SD_ROW(about_firmware, .page = SD_PAGE_ABOUT, .order = 100, .kind = SD_ROW_DETAIL, .label = "Firmware",
       .value = firmware_value);
SD_ROW(about_build, .page = SD_PAGE_ABOUT, .order = 110, .kind = SD_ROW_DETAIL, .label = "Build", .value = build_value);
SD_ROW(about_built, .page = SD_PAGE_ABOUT, .order = 120, .kind = SD_ROW_DETAIL, .label = "Built", .value = built_value);
SD_ROW(about_keyboard, .page = SD_PAGE_ABOUT, .order = 200, .kind = SD_ROW_DETAIL, .label = "Keyboard",
       .value = keyboard_value);
SD_ROW(about_storage, .page = SD_PAGE_ABOUT, .order = 300, .kind = SD_ROW_DETAIL, .label = "Storage",
       .value = storage_value);
SD_ROW(about_computer, .page = SD_PAGE_ABOUT, .order = 400, .kind = SD_ROW_DETAIL, .label = "Computer",
       .value = computer_value);

/* ------------------------------------------------------------------------------------------------ confirmations */
/* Restart and Enter flash mode open a confirmation page (confirmation-page.md: screen positions, no header, no chip);
 * its texts and buttons are sd_confirm()'s. Each button acts on release inside (a tap, not a swipe). */
static void confirm_pressed(lv_event_t *e)
{
    sd_confirm_act_t act = (sd_confirm_act_t)(uintptr_t)lv_event_get_user_data(e);
    if (!sd_tap_ok()) return;
    switch (act) {
    case SD_ACT_RESTART:
        ESP_LOGW(TAG, "restart chosen on the keyboard (normal)");
        safemode_restart(SAFEMODE_RESTART_NORMAL); /* marks the restart as the firmware's own, then restarts */
        break;                                     /* (never returns) */
    case SD_ACT_RESTART_SAFE:
        ESP_LOGW(TAG, "restart chosen on the keyboard (safe mode)");
        safemode_restart(SAFEMODE_RESTART_SAFE);
        break;
    case SD_ACT_FLASH_MODE:
        /* The one entry point control REBOOT {"mode": "bootloader"} calls, and nothing else: how the chip reaches the
         * ROM downloader is safemode's. A local action: it works with no computer attached; with one, the link drops
         * as a consequence and nothing is reported first (there is no report key for it). */
        ESP_LOGW(TAG, "flash mode chosen on the keyboard");
        safemode_restart(SAFEMODE_RESTART_BOOTLOADER);
        break;
    case SD_ACT_CANCEL:
    default:
        sd_subpage_close(); /* back to the page it came from, unchanged */
        break;
    }
}

static const sd_btn_kind_t BTN_KIND[] = {
    [SD_CONFIRM_BTN_PRIMARY] = SD_BTN_PRIMARY, [SD_CONFIRM_BTN_SECONDARY] = SD_BTN_SECONDARY,
    [SD_CONFIRM_BTN_PLAIN] = SD_BTN_PLAIN,
};

static void confirm_build(lv_obj_t *page, sd_confirm_id_t id)
{
    const sd_confirm_t *c = sd_confirm(id);
    lv_obj_t *hero = sd_hero(page, c->glyph);
    lv_obj_set_pos(hero, SD_CONFIRM_HERO_X, SD_CONFIRM_HERO_Y);
    lv_obj_t *q = sd_label(page, UI_TYPE_TEXT_M, UI_TK_TEXT, c->question);
    lv_obj_set_pos(q, SD_X, SD_CONFIRM_QUESTION_Y);
    lv_obj_set_width(q, SD_W);
    lv_obj_set_style_text_align(q, LV_TEXT_ALIGN_CENTER, 0);
    lv_obj_t *t = sd_label(page, UI_TYPE_MONO_S, UI_TK_MUTED, c->consequence);
    lv_obj_set_pos(t, SD_X, SD_CONFIRM_CONSEQ_Y);
    lv_obj_set_width(t, SD_W);
    lv_obj_set_style_text_align(t, LV_TEXT_ALIGN_CENTER, 0);
    for (int i = 0; i < c->nbtn; i++)
        lv_obj_add_event_cb(sd_button(page, BTN_KIND[c->btn[i].kind], c->btn[i].y, c->btn[i].label), confirm_pressed,
                            LV_EVENT_CLICKED, (void *)(uintptr_t)c->btn[i].act);
}

/* ------------------------------------------------------------------------------------------------ Restart */
static void restart_build(void *ctx, lv_obj_t *page)
{
    (void)ctx;
    confirm_build(page, SD_CONFIRM_RESTART);
}

SD_ROW(restart, .page = SD_PAGE_ABOUT, .order = 900, .kind = SD_ROW_LINK, .label = "Restart", .glyph = "restart",
       .hue = UI_HUE_RED, .build_subpage = restart_build);

/* ------------------------------------------------------------------------------------------------ Enter flash mode */
/* Its own row after Restart: `download`, hue orange, "TO INSTALL FIRMWARE", chevron; not a third full-width button
 * on the Restart page (confirmation-page.md: a confirmation holds two actions and Cancel). */
static void flash_build(void *ctx, lv_obj_t *page)
{
    (void)ctx;
    confirm_build(page, SD_CONFIRM_FLASH);
}

SD_ROW(flash_mode, .page = SD_PAGE_ABOUT, .order = 910, .kind = SD_ROW_LINK, .label = "Enter flash mode",
       .caption = "To install firmware", .glyph = SD_GLYPH_FLASH_MODE, .hue = UI_HUE_ORANGE,
       .build_subpage = flash_build);

bool sd_own_is_confirm(const sd_row_t *r) { return r == &sd_row_restart || r == &sd_row_flash_mode; }
