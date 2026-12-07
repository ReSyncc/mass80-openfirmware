/*
 * Home's widget registry (docs/contracts/home/README.md "Seams" H1, owner home-fw; consumer media-fw, later strip
 * kinds and plugins). The consumer component REQUIRES home and is linked whole-archive. Rules: kinds are unique (a
 * second registration of a kind is reported as a registry conflict and ignored); callbacks run on the LVGL task with
 * the LVGL lock held and must not block (a widget reads its data from its own thread-safe state).
 */
#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include "lvgl.h"
#include "m80_reg.h"

#define HOME_PANEL_W 448
#define HOME_LARGE_H 220   /* media; 188 transport only */
#define HOME_STRIP_H 84

typedef struct {
    bool on_image;          /* the background is an image: draw with UI_IMAGE_* (theme: accent, on-accent, ok, bar style) */
} home_look_t;

typedef struct home_widget {
    struct home_widget *next;   /* registry use */
    const char *id;             /* set by the macro */
    const char *kind;           /* "media" (pinned first, not a list entry), "stats", later kinds */
    /** LVGL task, every refresh: the panel height wanted now, 0 = not shown. entry/len: the widget's home.cbor map
     *  (valid during the call; NULL / 0 for media). */
    int (*height)(void *ctx, const uint8_t *entry, size_t len);
    /** LVGL task: changes when the widget must be rebuilt (another form); NULL = never. Content changes are the
     *  widget's own, in refresh(). */
    uint32_t (*layout_gen)(void *ctx);
    /** LVGL task: the artwork this widget wants behind Home while shown: true and its SHA-256 (/cache/media/<hex>);
     *  NULL or false = none (Home shows the wallpaper). Asked of the first widget only. */
    bool (*background)(void *ctx, uint8_t sha[32]);
    /** LVGL task: fill `panel` (HOME_PANEL_W x height, at its place; fill, rim and corners are home-fw's). */
    void (*build)(void *ctx, lv_obj_t *panel, const uint8_t *entry, size_t len, const home_look_t *look);
    /** LVGL task, every UI_REFRESH_MS while built: update inner boxes only. */
    void (*refresh)(void *ctx, const home_look_t *look);
    /** LVGL task: the panel and its children are about to be deleted. Optional. */
    void (*release)(void *ctx);
    void *ctx;
} home_widget_t;

/*   HOME_WIDGET(media_widget, .kind = "media", .height = mw_height, .layout_gen = mw_gen, .background = mw_bg,
 *               .build = mw_build, .refresh = mw_refresh, .release = mw_release);                            */
#define HOME_WIDGET(id_, ...)                                                                           \
    static home_widget_t home_widget_##id_;                                                            \
    M80_REG_CTOR(home_widget_##id_##_ctor) { home_widget_register(&home_widget_##id_); }               \
    static home_widget_t home_widget_##id_ = { .id = #id_, __VA_ARGS__ }

void home_widget_register(home_widget_t *w);

/** The active section's `media` (true for the defaults). Any task. */
bool home_media_enabled(void);
