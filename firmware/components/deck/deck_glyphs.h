/*
 * The Deck's chrome glyphs (design/foundations/icons.md "Alpha-only bitmaps, tinted at draw time"): Lucide icons
 * rasterised to alpha-only bitmaps (LVGL A8, the theme contract's image fmt 2) by glyphs/gen_glyphs.py into
 * deck_glyphs.c -- `back`, `check` and `x` at every grid's glyph size (152, 74, 48, 36, 28, 24) for the Back tile and
 * the acknowledged flashes, `monitor` and `grid` at 28 px for the empty states. Names are design/assets/icons/map.json's.
 *
 * Portable C (no LVGL): deck_screen.c wraps a bitmap in an lv_image_dsc_t and tints it with the look's colour.
 */
#pragma once
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct {
    const char *name;   /* reference glyph name ("back") */
    uint8_t size;       /* px, square */
    const uint8_t *a8;  /* size x size alpha bytes, rows top to bottom */
} deck_glyph_bitmap_t;

extern const deck_glyph_bitmap_t DECK_GLYPHS[];
extern const size_t DECK_GLYPH_COUNT;

/** The glyph `name` at `size` px, or NULL when it is not compiled in (nothing is drawn then). */
const deck_glyph_bitmap_t *deck_glyph_find(const char *name, int size);

#ifdef __cplusplus
}
#endif
