/*
 * The navigation strip's page glyphs (design/components/keyboard/navigation-strip.md; design/foundations/icons.md
 * "Alpha-only bitmaps, tinted at draw time"): home, chart, grid, plug and cog at 28 px, Lucide icons rasterised to
 * alpha-only bitmaps (LVGL A8) by icons/gen_icons.py into ui_nav_icons.c. Names are design/assets/icons/map.json's.
 *
 * Portable C (no LVGL): ui_nav.c wraps a bitmap in an lv_image_dsc_t and tints it with a theme token at draw time.
 */
#pragma once
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct {
    const char *name;   /* reference glyph name ("home") */
    uint8_t size;       /* px, square */
    const uint8_t *a8;  /* size x size alpha bytes, rows top to bottom */
} ui_nav_icon_t;

extern const ui_nav_icon_t UI_NAV_ICONS[];
extern const size_t UI_NAV_ICON_COUNT;

/** The glyph `name` at `size` px, or NULL when it is not compiled in (the strip then draws no glyph). */
const ui_nav_icon_t *ui_nav_icon_find(const char *name, int size);

#ifdef __cplusplus
}
#endif
