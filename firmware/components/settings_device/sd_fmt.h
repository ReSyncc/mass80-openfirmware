/*
 * Pure helpers of the Settings page (portable C, host-tested): the bar and slider geometry of
 * design/components/keyboard/bar.md and slider.md, the texts of the About rows, the confirmation pages as data, and the
 * toast's room rule. sd_page.c / sd_rows_own.c / sd_widgets.c draw with them.
 */
#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define SD_ROW_W 448              /* list rows span x 16..464 */
#define SD_BAR_SEGMENTS 24        /* the brightness bar */
#define SD_BAR_GAP 4              /* space.1 */
#define SD_THUMB_MIN 6            /* thumb centre clamped to x 6..442 of the row */
#define SD_THUMB_MAX 442
#define SD_BRIGHTNESS_MIN 5       /* the keyboard slider never goes darker (0 % is a dark screen) */

/** Lit segments of an n-segment bar for value / full (bar.md "The 24-segment quantisation rule"). */
int sd_bar_lit(int value, int full, int n);
/** Segment k of n in a bar w wide: x0 included, x1 excluded (bar.md "Segmented"). */
void sd_bar_segment(int k, int n, int w, int *x0, int *x1);
/** Solid bar: the fill width for level 0..100 in a bar w x h (0 for 0, at least h above 0). */
int sd_bar_fill_w(int level, int w, int h);
/** The slider thumb's centre x (relative to the row) for level 0..100, segmented or solid (slider.md). */
int sd_slider_thumb_x(int level, bool solid);
/** The level at row-relative x: round(x / 448 x 100), x clamped to the row, then to [min, 100]. */
int sd_slider_level_at(int x, int min);

/** About, Storage: "<used>\tOF <total> GB" (tenths of 2^30 bytes; the part before the tab is the strong one) or
 *  "NO CARD" when no card is mounted. */
void sd_fmt_storage(char *buf, size_t n, bool mounted, uint64_t total, uint64_t free_bytes);
/** About, Keyboard: "MASS 80 · <last 4 hex digits of the device id, upper case>" (UTF-8 middle dot). */
void sd_fmt_keyboard(char *buf, size_t n, const uint8_t *device_id, size_t len);
/** ASCII upper case of src into dst (other bytes kept), NUL-terminated, cut to n. */
void sd_fmt_upper(char *dst, size_t n, const char *src);
/** The computer's name for the chip and About: the active profile's name, else the HELLO host_name, else
 *  "Computer". */
void sd_fmt_computer(char *dst, size_t n, const char *profile_name, const char *host_name);
/** About, Build: the first 8 characters of the build id as the firmware reports it (control INFO "build",
 *  "<16 hex digits>-<profile>"), with the profile suffix ("e82efec3-hw") or without it ("e82efec3"). NULL or ""
 *  gives "". */
void sd_fmt_build(char *buf, size_t n, const char *build, bool with_profile);
/** About, Built: the app descriptor's build date and time (__DATE__ "Nov 14 2026" / "Nov  4 2026", __TIME__
 *  "09:32:05") as "14 NOV 2026 09:32" (day, month in three capitals, year, 24-hour time); a time it cannot read is
 *  left out; a date it cannot read is copied as given, in upper case; no date gives "". */
void sd_fmt_built(char *buf, size_t n, const char *date, const char *time);

/* ------------------------------------------------------------------------------------------------ toast */
/* The toast's one line (design/components/keyboard/toast.md "Room"; settings-device contract amended 2026-11-15). */
#define SD_TOAST_TEXT_W 384         /* type.text-m, 64..448 of the screen */
#define SD_TOAST_LABEL_MIN_W 126    /* a cut label keeps at least this much (about 12 characters) */
#define SD_TOAST_DOTS "..."         /* what a cut ends with (as LVGL's LV_LABEL_LONG_DOT) */

/** Width in px of the first len bytes of s as drawn (the active type.text-m, its letter spacing included). */
typedef int (*sd_text_width_t)(const char *s, size_t len, void *ctx);

/**
 * The text the toast draws for `text` (out: n bytes, NUL-terminated; returns its length). A text that fits
 * SD_TOAST_TEXT_W is drawn as it is. Otherwise it is split into a label and a tail at the first " failed: " -- or
 * before a final " failed", " finished" or " needs the computer" -- and the label is cut with "..." at its end
 * to the room the tail leaves, never to less than SD_TOAST_LABEL_MIN_W; if the line still does not fit (a reason that
 * is not one of ours), or there is no such tail, the line is cut with "..." at its end. Cuts fall on UTF-8 character
 * boundaries; a label's cut drops the spaces before the "...". NULL is "". Every caller of sd_toast() passes the joined
 * text, so a label that itself contains " failed: " is split there (the line still fits). For texts of up to 150 bytes
 * (the toast keeps 95).
 */
size_t sd_fmt_toast_fit(const char *text, sd_text_width_t width, void *ctx, char *out, size_t n);

/* ------------------------------------------------------------------------------------------------ confirmations */
/* The confirmation pages of About (design/components/keyboard/confirmation-page.md; screen positions, no header):
 * their texts and button positions as data, so the host tests check them and sd_rows_own.c builds every one the same
 * way. */
#define SD_CONFIRM_HERO_X 204       /* hero tile 204, 64, 72 x 72 with the 28 px glyph */
#define SD_CONFIRM_HERO_Y 64
#define SD_CONFIRM_QUESTION_Y 152   /* type.text-m, centred in 16..464 */
#define SD_CONFIRM_CONSEQ_Y 184     /* type.mono-s upper case, 20 px lines, centred */
#define SD_CONFIRM_LINE_H 20
#define SD_CONFIRM_PRIMARY_Y 264    /* 448 x 64 */
#define SD_CONFIRM_SECONDARY_Y 336  /* 448 x 64 (optional; without it 328..408 stays empty) */
#define SD_CONFIRM_CANCEL_Y 408     /* 448 x 56, plain; never moves */

/* The Enter flash mode row's glyph (20 px) and its confirmation's hero (28 px): design/screens/keyboard/settings.md. */
#define SD_GLYPH_FLASH_MODE "download"

typedef enum { SD_CONFIRM_BTN_PRIMARY, SD_CONFIRM_BTN_SECONDARY, SD_CONFIRM_BTN_PLAIN } sd_confirm_btn_kind_t;
typedef enum { SD_CONFIRM_RESTART, SD_CONFIRM_FLASH, SD_CONFIRM_COUNT } sd_confirm_id_t;
/** What a button does (sd_rows_own.c): safemode_restart(NORMAL / SAFE / BOOTLOADER), or back to About. */
typedef enum { SD_ACT_RESTART, SD_ACT_RESTART_SAFE, SD_ACT_FLASH_MODE, SD_ACT_CANCEL } sd_confirm_act_t;

typedef struct {
    sd_confirm_btn_kind_t kind;
    int y;                          /* screen y; x 16, 448 wide */
    const char *label;              /* type.text-m */
    sd_confirm_act_t act;
} sd_confirm_btn_t;

typedef struct {
    const char *glyph;              /* the hero's 28 px glyph (sd_icons.h) */
    const char *question;           /* type.text-m, ends with "?" */
    const char *consequence;        /* type.mono-s, upper case as drawn, lines split by '\n' */
    int lines;                      /* lines of the consequence */
    int nbtn;
    sd_confirm_btn_t btn[3];        /* top to bottom; the last is Cancel */
} sd_confirm_t;

/** The confirmation page `id` (Restart: Restart / Restart in safe mode / Cancel; Enter flash mode: Enter flash mode /
 *  Cancel), or NULL. */
const sd_confirm_t *sd_confirm(sd_confirm_id_t id);

#ifdef __cplusplus
}
#endif
