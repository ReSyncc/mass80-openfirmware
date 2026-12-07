/*
 * The Settings page's LVGL internals, shared by sd_page.c (the screen, its frames, rows and dbg keys), sd_widgets.c
 * (the drawn parts of design/components/keyboard/: icon tile, glyph, switch, slider, pill, buttons, chip, toast)
 * and sd_rows_own.c (Brightness, About, Restart). LVGL task / LVGL lock held unless a function says otherwise.
 *
 * Colours: only theme tokens. Labels and fills use the seam's shared styles (ui_style_*); the drawn parts read the
 * token table when they are drawn (ui_color / ui_switch / ui_radius inside LV_EVENT_DRAW_MAIN), so the page follows
 * every theme, its radius set, tile style and bar style with no restyle code; the radius of styled objects comes
 * from sd_style_radius(), kept in step by a UI_ON_THEME listener.
 */
#pragma once
#include <stdbool.h>
#include <stddef.h>
#include "lvgl.h"
#include "sd_rows.h"
#include "ui_screen.h"

#ifdef __cplusplus
extern "C" {
#endif

/* ------------------------------------------------------------------------------------------------ geometry */
#define SD_X 16                 /* left margin: rows and the header from x 16 */
#define SD_W 448                /* content width */
#define SD_HDR_Y 16             /* header row y 16..40 */
#define SD_LIST_Y 48            /* rows start at y 48 */
#define SD_LIST_H 416           /* to y 464 */
#define SD_BODY_Y 56            /* a contributed sub-page's body: 448 x 408 at (16, 56) */
#define SD_BODY_H 408
#define SD_ROW_H 72
#define SD_ROW_H_KV 56
#define SD_ROW_H_DETAIL 32      /* detail row (list-row.md "Detail"): key and value at y 6 */
#define SD_DETAIL_VALUE_W 320   /* a detail row's value is cut with "..." past this width */
#define SD_ROW_H_SLIDER 104

/* ------------------------------------------------------------------------------------------------ widgets */
/** Shared style: radius = the token radius r of the current radius set (follows the theme). */
lv_style_t *sd_style_radius(ui_radius_t r);
/** A label in a type role and colour token (ui_label). */
lv_obj_t *sd_label(lv_obj_t *parent, ui_type_t role, ui_token_t tk, const char *text);
/** A label in a type role with no colour of its own: it takes its parent's text colour (pressed looks). */
lv_obj_t *sd_label_inherit(lv_obj_t *parent, ui_type_t role, const char *text);
/** Swap a label's colour token. */
void sd_label_tk(lv_obj_t *label, ui_token_t from, ui_token_t to);
/** Width in px of s drawn in role (with the role's tracking). */
int sd_text_w(ui_type_t role, const char *s);
/** A 1 px hairline (color.line) at (x, y), w wide. */
lv_obj_t *sd_hairline(lv_obj_t *parent, int x, int y, int w);

#define SD_TK_PRESSED_TEXT ((ui_token_t)0xFF) /* glyph colour: text while its parent is pressed, else text-2 */
/** A glyph (sd_icons.h) of `size` px in token tk; nothing is drawn if it is not compiled in. */
lv_obj_t *sd_glyph(lv_obj_t *parent, const char *name, int size, ui_token_t tk);
void sd_glyph_tk(lv_obj_t *g, ui_token_t tk);
/** A 40 x 40 row icon tile (list-row.md): tile-style tinted (hue fill, hue edge) or glyph (surface, line). */
lv_obj_t *sd_icon_tile(lv_obj_t *parent, const char *glyph, uint8_t hue);
void sd_icon_tile_disabled(lv_obj_t *t, bool disabled);
/** The confirmation page's 72 x 72 hero tile with a 28 px glyph in text. */
lv_obj_t *sd_hero(lv_obj_t *parent, const char *glyph);
/** A 64 x 36 switch (switch.md). */
lv_obj_t *sd_switch(lv_obj_t *parent);
void sd_switch_set(lv_obj_t *s, bool on, bool disabled);
bool sd_switch_on(lv_obj_t *s);
/** The slider band of a 104 px slider row: 448 x 56, bar and thumb drawn inside (slider.md), lit in hue. */
lv_obj_t *sd_slider(lv_obj_t *parent, uint8_t hue);
/** Show level 0..100; repaints only the changed segments and the old and new thumb. */
void sd_slider_set(lv_obj_t *s, int level, bool disabled);
int sd_slider_level(lv_obj_t *s);
/** A pill button (button.md): label + 32 wide, 40 high, 56 px hit area; returns the clickable pill. */
lv_obj_t *sd_pill(lv_obj_t *parent, const char *text);
void sd_pill_disabled(lv_obj_t *p, bool disabled);
typedef enum { SD_BTN_PRIMARY, SD_BTN_SECONDARY, SD_BTN_PLAIN } sd_btn_kind_t;
/** A full-width confirmation button at (16, y): 448 x 64 (plain: 56). */
lv_obj_t *sd_button(lv_obj_t *parent, sd_btn_kind_t kind, int y, const char *text);

/** Make obj a tap target (button.md "Acts on release inside; moving off before release cancels"): no press lock
 *  (sliding off cancels), and a press that travels more than SD_TAP_SLOP px is a swipe, not a tap -- its pressed
 *  look goes and sd_tap_ok() is false on its CLICKED. */
#define SD_TAP_SLOP 16
void sd_tap_target(lv_obj_t *obj);
/** In a CLICKED handler of a tap target: the press was a tap (it did not travel). */
bool sd_tap_ok(void);

/* ------------------------------------------------------------------------------------------------ chip */
typedef struct {
    lv_obj_t *box, *dot, *label;
    int max_w;          /* text width limit */
    int linked;         /* shown state: -1 unknown */
    char text[48];      /* shown text */
} sd_chip_t;
/** The header chip (chip.md), right edge at x 464 of `parent` (a 480 wide page or frame), y 16. */
void sd_chip_create(sd_chip_t *c, lv_obj_t *parent, int max_w);
void sd_chip_update(sd_chip_t *c);
/** The computer's name as the chip and About show it (profile name, else HELLO host_name, else "Computer"). */
void sd_computer_name(char *buf, size_t n);

/* ------------------------------------------------------------------------------------------------ toast */
/** The toast shown now as it is drawn, after the room rule (toast.md "Room"; any task): false if none is shown or it is
 *  not drawn yet. */
bool sd_toast_drawn(char *out, size_t n);

/** The toast shown now (any task): its text, false if none. */
bool sd_toast_now(char *out, size_t n);

/* ------------------------------------------------------------------------------------------------ own rows */
/** The row opens a confirmation page (full screen, no header) rather than a sub-page (Restart). */
bool sd_own_is_confirm(const sd_row_t *r);

#ifdef __cplusplus
}
#endif
