/*
 * Further rows of the sound panel (docs/contracts/sound/README.md "Seams" S2, owner sound-fw; consumers: later
 * features, first candidates the keyboard's screen brightness and media transport). The consumer component REQUIRES
 * sound and is linked whole-archive. Rules: a row is one action and never scrolls or opens a sub-page (design); a touch
 * in the row restarts the panel's timer (home-fw sees it, H3 rule 6); a second registration of a row id is a registry
 * conflict and ignored.
 */
#pragma once
#include <stdbool.h>
#include "lvgl.h"
#include "m80_reg.h"
#include "home_widget.h"            /* home_look_t */

#define SOUND_ROW_W 416             /* row x 0 = screen x 32 */
#define SOUND_ROW_H 72              /* the hairline at its top is sound-fw's */
#define SOUND_ROWS_MAX 1            /* further rows shown at once in v1: three rows in all (design) */

typedef struct sound_row {
    struct sound_row *next;         /* registry use */
    const char *id;                 /* set by the macro */
    int order;                      /* candidates in (order, id) order; 100 and up */
    /** LVGL task, when the panel opens: offer this row now? The first offering row in (order, id) order is shown. */
    bool (*shown)(void *ctx);
    /** LVGL task: fill `row` (SOUND_ROW_W x SOUND_ROW_H at screen 32, 332): an icon tile with a title, a status line
     *  and at most one pill, or a title, a value and a slider band (design sound-panel.md "Rows", "Slider row"). */
    void (*build)(void *ctx, lv_obj_t *row, const home_look_t *look);
    /** LVGL task, every UI_REFRESH_MS while the panel is open: update inner boxes only. */
    void (*refresh)(void *ctx, const home_look_t *look);
    /** LVGL task: the panel is closing. Optional. */
    void (*release)(void *ctx);
    void *ctx;
} sound_row_t;

/*   SOUND_ROW(screen_brightness, .order = 100, .shown = sb_shown, .build = sb_build, .refresh = sb_refresh);  */
#define SOUND_ROW(id_, ...)                                                                            \
    static sound_row_t sound_row_##id_;                                                               \
    M80_REG_CTOR(sound_row_##id_##_ctor) { sound_row_register(&sound_row_##id_); }                    \
    static sound_row_t sound_row_##id_ = { .id = #id_, __VA_ARGS__ }

void sound_row_register(sound_row_t *r);
