/*
 * Home's corner item and its panel (docs/contracts/home/README.md "Seams" H3, owner home-fw; consumer sound-fw,
 * docs/contracts/sound/). The consumer component REQUIRES home and is linked whole-archive. Rules 1 to 8: the home
 * contract (one corner item; the target, its clear zone, a tap opens and closes the panel; what closes it).
 */
#pragma once
#include <stdbool.h>
#include <stdint.h>
#include "lvgl.h"
#include "m80_reg.h"
#include "home_widget.h"            /* home_look_t, HOME_PANEL_W */

/* The corner item's target, screen pixels, the same in both Home layouts (design sound-entry.md). */
#define HOME_CORNER_X 392
#define HOME_CORNER_Y 10
#define HOME_CORNER_W 72
#define HOME_CORNER_H 56
/* Nothing else of Home's enters x HOME_CORNER_CLEAR_X..463, y 10..65 (the target plus an 8 px gap). */
#define HOME_CORNER_CLEAR_X 384
/* While the corner item is visible, the idle layout's chip is cut with "..." at this width (centred: x 96..383). */
#define HOME_CHIP_IDLE_MAX_W_CORNER 288
/* The corner item's panel replaces every widget, from this y (x 16, HOME_PANEL_W wide). */
#define HOME_CORNER_PANEL_Y 132

typedef struct home_corner {
    struct home_corner *next;   /* registry use */
    const char *id;             /* set by the macro */
    /** LVGL task, every UI_REFRESH_MS: show the target now? Never shown in Home's no-computer state. */
    bool (*visible)(void *ctx);
    /** LVGL task: fill `target` (HOME_CORNER_W x HOME_CORNER_H at its place; transparent, clickable, LV_STATE_PRESSED
     *  while a finger is on it); at every build of Home's layout or look. */
    void (*build)(void *ctx, lv_obj_t *target, const home_look_t *look);
    /** LVGL task, every UI_REFRESH_MS while built: update inner parts only. */
    void (*refresh)(void *ctx, const home_look_t *look, bool panel_open);
    /** LVGL task: the target and its children are about to be deleted. Optional. */
    void (*release)(void *ctx);
    /** LVGL task, when the panel opens: its height (it must end by y 464). */
    int (*panel_height)(void *ctx);
    /** LVGL task: fill `panel` (HOME_PANEL_W x height at 16, HOME_CORNER_PANEL_Y; fill, rim, corners are home-fw's). */
    void (*panel_build)(void *ctx, lv_obj_t *panel, const home_look_t *look);
    /** LVGL task, every UI_REFRESH_MS while open: update inner boxes only. */
    void (*panel_refresh)(void *ctx, const home_look_t *look);
    /** LVGL task: the panel is closing; it and its children are about to be deleted. Optional. */
    void (*panel_release)(void *ctx);
    /** No touch on the panel for this long closes it (sound: UI_MOTION_SOUND_CLOSE_MS); 0 = never. */
    uint32_t panel_close_ms;
    void *ctx;
} home_corner_t;

/*   HOME_CORNER(sound_entry, .visible = se_visible, .build = se_build, .refresh = se_refresh,
 *               .panel_height = sp_height, .panel_build = sp_build, .panel_refresh = sp_refresh,
 *               .panel_release = sp_release, .panel_close_ms = UI_MOTION_SOUND_CLOSE_MS);           */
#define HOME_CORNER(id_, ...)                                                                          \
    static home_corner_t home_corner_##id_;                                                           \
    M80_REG_CTOR(home_corner_##id_##_ctor) { home_corner_register(&home_corner_##id_); }              \
    static home_corner_t home_corner_##id_ = { .id = #id_, __VA_ARGS__ }

void home_corner_register(home_corner_t *c);
/** The corner item's panel is open now. Any task. */
bool home_corner_panel_open(void);
/** Close the panel if it is open (one full repaint). LVGL task. */
void home_corner_panel_close(void);
