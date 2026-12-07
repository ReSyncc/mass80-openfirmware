/*
 * What sound's device files share (LVGL and ESP-IDF; not host-compiled). The portable rules are sound_core.h; the seam
 * other components plug into is include/sound_panel.h (S2).
 *
 *   sound_esp.c    the ops under sound_core (the lock, the clock, the link, the toast, the level bar's context), the
 *                  HELLO hook, the link tick, GET / SET dbg.sound
 *   sound_ui.c     the entry point (Home's corner item, seam H3: home_corner.h) and the panel's content; dbg.sound's
 *                  frame (the entry point and the panel alone on lv_layer_top())
 *   sound_hud.c    the level bar on lv_layer_top(), in the toast's box
 *   sound_rows.c   the further rows' registry (SOUND_ROW, seam S2)
 *   sound_test.c   test builds only (CONFIG_M80_SOUND_TEST): a further row (Screen brightness) and dbg.sound_test
 */
#pragma once
#include <stdbool.h>
#include <stdint.h>
#include "lvgl.h"
#include "home_widget.h"
#include "sound_core.h"
#include "sound_panel.h"
#include "ui_screen.h"

/* ---- the further rows (sound_rows.c) ---- */
/** The registered rows in (order, id) order (registration ran before app_main). */
sound_row_t *sound_rows_head(void);

/* ---- the panel and the entry point (sound_ui.c), LVGL task / LVGL lock held ---- */
/** The panel is open now: Home's corner panel or dbg.sound's. Any task. */
bool sound_ui_panel_open(void);
/** SET dbg.sound: build or remove the entry point / the panel alone in the test frame (has_* false: unchanged). */
void sound_ui_dbg(bool has_entry, bool entry, bool has_panel, bool panel, bool has_img, bool on_image);
/** The level bar's value text while it is shown, "" otherwise (sound_hud.c); for the UI diagnostics. */
const char *sound_hud_value(void);
/** Publish what is drawn now (panel, row, level bar) to dbg.sound. */
void sound_ui_diag_flush(void);

/* ---- drawing helpers (sound_ui.c), shared with the level bar and the test row ---- */
typedef struct {
    ui_token_t tk;
    uint32_t rgb;
    uint8_t opa;            /* 0: the theme token; else an on-image colour with this opacity */
} sound_paint_t;
#define SOUND_TK(t) ((sound_paint_t){.tk = (t), .opa = 0})
#define SOUND_IMG(n) ((sound_paint_t){.rgb = UI_IMAGE_##n##_RGB888, .opa = UI_IMAGE_##n##_OPA})
lv_color_t sound_paint_color(sound_paint_t p);
lv_opa_t sound_paint_opa(sound_paint_t p);
/** A rounded rectangle at a (screen coordinates), with a 1 px rim when rim is not NULL. */
void sound_fill(lv_layer_t *layer, const lv_area_t *a, sound_paint_t p, int radius, const sound_paint_t *rim);
/** The glyph `name` at `size` px, tinted, centred in box. */
void sound_glyph(lv_layer_t *layer, const char *name, int size, const lv_area_t *box, sound_paint_t p);
/** A bar w x h at its top left (screen x, y): segmented (24, gap 4) or solid per bar-style; lit v percent. */
void sound_bar(lv_layer_t *layer, int x, int y, int w, int h, int v, bool has_value, sound_paint_t lit,
               sound_paint_t track);
/** The slider's thumb centred on cx, its top at y: 12 x 36, a 6 x 30 bar with a 3 px ring (slider.md). */
void sound_thumb(lv_layer_t *layer, int cx, int y, sound_paint_t bar, sound_paint_t ring);
/** Text in a role's face at (x, y) of the screen, w wide, aligned. */
void sound_text(lv_layer_t *layer, const char *text, ui_type_t role, sound_paint_t p, int x, int y, int w,
                lv_text_align_t align);
/** The width of text in a role's face with its tracking. */
int sound_text_w(const char *text, ui_type_t role);
/** bar-style is solid. */
bool sound_solid(void);
/** The area of obj (screen) offset by x, y, w x h. */
lv_area_t sound_at(lv_obj_t *obj, int x, int y, int w, int h);
