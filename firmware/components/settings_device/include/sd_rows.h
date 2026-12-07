/*
 * Rows of the keyboard's Settings page, the LVGL seam of the settings-device feature
 * (docs/contracts/settings-device/README.md "Seams", "Firmware: rows"). Owner: the settings-device-fw lane;
 * consumers: theme-fw (the Theme row and its sub-page), power-fw2 (Sleep now, Keep awake, Clear ghosting).
 *
 * A consumer registers a row with SD_ROW from its own component (which REQUIRES settings_device and is declared with
 * m80_component(), i.e. linked whole-archive). Rows appear in (page, order, id) order; the row's id is also its name
 * in dbg.settings (GET "rows", SET {"open": "<row id>"}).
 *
 * The signatures below are fixed by the contract; settings-device-fw replaces the bodies (sd_page_stub.c, committed
 * by the maintainer before the wave-2 lanes branched: no Settings page, dbg.settings opens a LINK row's sub-page
 * in a plain full-screen container on lv_layer_top()) and keeps them.
 */
#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include "lvgl.h"
#include "m80_reg.h"

#ifdef __cplusplus
extern "C" {
#endif

/* SD_PAGE_KEYBOARD, SD_PAGE_SCREEN_OFF (appended by docs/contracts/clock/ seam CK3): the Keyboard row's sub-page and its
 * Screen off sub-page; a LINK row's build_subpage fills them with sd_rows_fill, as About is filled. */
typedef enum { SD_PAGE_MAIN = 0, SD_PAGE_ABOUT = 1, SD_PAGE_KEYBOARD = 2, SD_PAGE_SCREEN_OFF = 3 } sd_page_t;
/* SD_ROW_DETAIL (amended 2026-11-14, appended): a fact that is read, not tapped, in a block of facts (About): a 32 px
 * detail row (list-row.md "Detail") -- the label as a key in mono caps, muted, the value as INFO's, cut with "..." past
 * 320 px. SD_ROW_INFO stays the 56 px key-value row (with a glyph, a 72 px row).
 * SD_ROW_CHOICE (appended; the maintainer's pre-commit for docs/contracts/clock/ "Settings (C11)", design C-D2): one
 * choice among the CHOICE rows of a list (list-row.md "Choice"; the Screen off page) -- a 72 px row with no icon tile,
 * the title at x 0, the `check` glyph at the right in accent on the row in force. `level` returns 1 for the row in force
 * and 0 otherwise; a tap on another row picks it on release: on_level(ctx, 1, true), and the check moves at once. A tap
 * on the row in force does nothing. */
typedef enum { SD_ROW_SLIDER, SD_ROW_BUTTON, SD_ROW_SWITCH, SD_ROW_LINK, SD_ROW_ACTION, SD_ROW_INFO,
               SD_ROW_DETAIL, SD_ROW_CHOICE } sd_row_kind_t;

typedef struct sd_row {
    struct sd_row *next;        /* registry use */
    const char *id;             /* set by the macro; also the dbg.settings name of the row */
    sd_page_t page;
    int order;                  /* ascending within the page, ties by id */
    sd_row_kind_t kind;
    const char *label;          /* "Brightness" */
    const char *caption;        /* optional second line in mono caps ("FOR 1 HOUR"), or NULL */
    const char *glyph;          /* icon name from design/assets/icons/map.json ("sun"), or NULL */
    uint8_t hue;                /* hue index 0-8 of the row icon */
    const char *button;         /* BUTTON / ACTION: the pill text ("Sleep", "Run") */
    /* polled every UI_REFRESH_MS on the LVGL task (cheap; unchanged values cause no redraw): */
    int (*level)(void *ctx);                              /* SLIDER 0-100, SWITCH 0/1, CHOICE 1 = in force */
    void (*value)(void *ctx, char *buf, size_t n);        /* LINK / INFO / DETAIL: the value at the right, or NULL */
    bool (*enabled)(void *ctx);                           /* NULL = always */
    /* actions, LVGL task: */
    void (*on_level)(void *ctx, int level, bool released); /* SLIDER drag step / release; SWITCH toggle (released true);
                                                             CHOICE picked (level 1, released true) */
    void (*on_press)(void *ctx);                          /* BUTTON, ACTION */
    void (*build_subpage)(void *ctx, lv_obj_t *body);     /* LINK: fill the sub-page body (448 x 408 at 16, 56); the
                                                             frame, header and Back are the page's */
    void *ctx;
} sd_row_t;

/*   SD_ROW(theme_row, .page = SD_PAGE_MAIN, .order = 400, .kind = SD_ROW_LINK, .label = "Theme",
 *          .glyph = "theme", .hue = 8, .value = theme_row_value, .build_subpage = theme_build_picker);   */
#define SD_ROW(id_, ...)                                                                            \
    static sd_row_t sd_row_##id_;                                                                  \
    M80_REG_CTOR(sd_row_##id_##_ctor) { sd_row_register(&sd_row_##id_); }                         \
    static sd_row_t sd_row_##id_ = { .id = #id_, __VA_ARGS__ }

void sd_row_register(sd_row_t *r);
/** Fill a LINK row's sub-page body with the registered rows of `page`, in (order, id) order, as About is filled
 *  (list-row.md; the body scrolls if they do not fit). For build_subpage callbacks; LVGL task. */
void sd_rows_fill(lv_obj_t *body, sd_page_t page);
/** Leave the open sub-page (e.g. right after a pick); LVGL task. */
void sd_subpage_close(void);

typedef enum { SD_TOAST_FINISHED, SD_TOAST_FAILED, SD_TOAST_INFO } sd_toast_kind_t;
/** The design's toast over any page; any task (marshalled to the LVGL task). */
void sd_toast(sd_toast_kind_t kind, const char *text);

/** The toast's box is shared with the sound level bar (design level-bar.md): one of them at a time. */
/** Hide a shown toast now (no-op without one). LVGL task. */
void sd_toast_dismiss(void);
/** `hook` runs on the LVGL task right before any toast is shown, so another user of the box leaves it first.
 *  One hook; a second call replaces it; NULL removes it. */
void sd_toast_set_show_hook(void (*hook)(void));

#ifdef __cplusplus
}
#endif
