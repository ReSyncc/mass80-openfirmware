/*
 * The Stats screen's glyphs (design/foundations/icons.md "Alpha-only bitmaps, tinted at draw time"): Lucide icons
 * rasterised to alpha-only bitmaps (LVGL A8) by glyphs/gen_glyphs.py into stats_glyphs.c -- the network card's `arrup`
 * and `arrdn` (stat.md) and the no-computer hero `monitor` (empty-state.md), at 28 px. Portable C (no LVGL).
 */
#pragma once
#include <stddef.h>
#include <stdint.h>

typedef struct {
    const char *name;   /* reference glyph name (design/assets/icons/map.json) */
    uint8_t size;       /* px, square */
    const uint8_t *a8;  /* size x size alpha bytes, rows top to bottom */
} stats_glyph_t;

extern const stats_glyph_t STATS_GLYPHS[];
extern const size_t STATS_GLYPH_COUNT;

/** The glyph `name` at `size` px, or NULL when it is not compiled in (nothing is drawn then). */
const stats_glyph_t *stats_glyph_find(const char *name, int size);
