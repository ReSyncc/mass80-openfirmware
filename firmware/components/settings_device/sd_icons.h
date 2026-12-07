/*
 * The Settings page's chrome glyphs (design/foundations/icons.md "Alpha-only bitmaps, tinted at draw time"): Lucide
 * icons rasterised to alpha-only bitmaps (LVGL A8, the theme contract's image fmt 2) by icons/gen_icons.py into
 * sd_icons.c. Only what the page draws is compiled in: the row icons of design/screens/keyboard/settings.md (sun,
 * moon, awake, theme, about, ghosting, restart, download, and the clock contract's kbd and clock), the chevron and the
 * back arrow, the toast glyphs (check, x, alert), all at 20 px, and the 28 px heroes of the confirmation pages
 * (restart, download). Names are
 * design/assets/icons/map.json's.
 *
 * Portable C (no LVGL): sd_page.c wraps a bitmap in an lv_image_dsc_t and tints it with a theme token at draw time.
 */
#pragma once
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct {
    const char *name;   /* reference glyph name ("sun") */
    uint8_t size;       /* px, square */
    const uint8_t *a8;  /* size x size alpha bytes, rows top to bottom */
} sd_icon_t;

extern const sd_icon_t SD_ICONS[];
extern const size_t SD_ICON_COUNT;

/** The glyph `name` at `size` px, or NULL when it is not compiled in (the page then draws no glyph). */
const sd_icon_t *sd_icon_find(const char *name, int size);

#ifdef __cplusplus
}
#endif
