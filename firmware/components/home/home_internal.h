/*
 * What home's device files share (LVGL and ESP-IDF; not host-compiled). The portable rules are home_core.h; the seams
 * other components plug into are include/home_widget.h (H1) and include/home_corner.h (H3).
 *
 *   home_esp.c       the widget and corner registries, the active section (PROFILE_SECTION "home", dbg.home_act),
 *                    home_media_enabled(), dbg.home (GET; SET: one widget alone on lv_layer_top())
 *   screen_home.c    the Home screen: layouts, clock, date, chip, panels, the background, the corner item and its
 *                    panel, the touch rule while the panel is open
 *   home_strip.c     the stats strip widget (kind "stats")
 *   home_test.c      test builds only (CONFIG_M80_HOME_TEST): a fake media widget and a fake corner item, dbg.home_test
 */
#pragma once
#include <stdbool.h>
#include <stdint.h>
#include "home_core.h"
#include "home_corner.h"
#include "home_widget.h"
#include "m80_cbor.h"

/* ---- registries (home_esp.c) ---- */
/** The widget registered for kind (a test override first), or NULL. */
home_widget_t *home_widget_of(const char *kind);
/** The corner item (a test override first), or NULL. */
home_corner_t *home_corner_item(void);
/** Test builds: put w in front of the registered widget of its kind / c in front of the corner item (NULL: back to
 *  the registered ones). LVGL lock held. */
void home_widget_override(const char *kind, home_widget_t *w);
void home_corner_override(home_corner_t *c);
/** The registered kinds, in registration order (dbg). */
home_widget_t *home_widget_first(void);

/* ---- the active section (home_esp.c) ---- */
/** A copy of the active section; returns its generation (bumped when what Home shows from it changes). Any task. */
uint32_t home_section_get(home_section_t *out);
/** Read and keep an activation's section ("Reading"), as the profile component hands it over. Any task but LVGL's. */
void home_section_activate(home_in_status_t st, const uint8_t *data, size_t len);

/* ---- the screen (screen_home.c), LVGL lock held ---- */
/** GET dbg.home's value. */
void home_screen_dbg(m80_cbor_writer_t *w);
/** The widget-panel look on obj (fill, 1 px rim, radius.frame): color.surface + color.line, or image.panel at its 46 %
 *  + image.line. */
void home_panel_style(lv_obj_t *obj, bool on_image);

/* ---- the stats strip (home_strip.c), LVGL task ---- */
/** Every Home refresh: note when a new STATS sample arrived (the strips' stale rule counts from there). */
void home_strip_observe(void);
/** The strip built in `panel` publishes its values as dbg.ui "strip<slot>" (1..3, Home's strips in order); 0: none. */
void home_strip_set_slot(lv_obj_t *panel, int slot);

/* ---- colours: the on-image set (UI_IMAGE_*) or a theme token, applied only when they change ---- */
typedef struct {
    lv_obj_t *obj;
    int tk;              /* ui_token_t of the shared text style on obj */
    bool image;          /* a local on-image colour overrides it */
    uint32_t rgb;        /* that colour */
} home_ink_t;
/** obj was made with ui_label(..., tk0, ...). */
void home_ink_init(home_ink_t *k, lv_obj_t *obj, int tk0);
/** Draw obj's text in token tk, or, on an image, in rgb (UI_IMAGE_*_RGB888). Nothing when it is already so. */
void home_ink_set(home_ink_t *k, int tk, bool on_image, uint32_t rgb);
