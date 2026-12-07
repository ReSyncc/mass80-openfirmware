/*
 * The sound glyphs (docs/contracts/sound/README.md "Glyphs"; design/foundations/icons.md "Alpha-only bitmaps, tinted
 * at draw time"): volu, volx, mic, micoff at 28 and 20 px, and sun at 20 (the test build's further row), rasterised
 * from the vendored Lucide icons by icons/gen_icons.py into sound_icons.c. Names are design/assets/icons/map.json's.
 *
 * Portable C (no LVGL): the drawing code wraps a bitmap in an lv_image_dsc_t and tints it at draw time.
 */
#pragma once
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct {
    const char *name;   /* reference glyph name ("volu") */
    uint8_t size;       /* px, square */
    const uint8_t *a8;  /* size x size alpha bytes, rows top to bottom */
} sound_icon_t;

extern const sound_icon_t SOUND_ICONS[];
extern const size_t SOUND_ICON_COUNT;

/** The glyph `name` at `size` px, or NULL when it is not compiled in. */
const sound_icon_t *sound_icon_find(const char *name, int size);

#ifdef __cplusplus
}
#endif
