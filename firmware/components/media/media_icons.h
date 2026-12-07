/*
 * The media widget's glyphs (docs/contracts/media/README.md "Glyphs"; design/foundations/icons.md "Alpha-only bitmaps,
 * tinted at draw time"): prev, play, pause, next in the filled variant and the cover placeholder's note, all at 28 px,
 * rasterised from the vendored Lucide icons by icons/gen_icons.py into media_icons.c. Names are
 * design/assets/icons/map.json's.
 *
 * Portable C (no LVGL): media_widget.c wraps a bitmap in an lv_image_dsc_t and tints it at draw time.
 */
#pragma once
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct {
    const char *name;   /* reference glyph name ("play") */
    uint8_t size;       /* px, square */
    const uint8_t *a8;  /* size x size alpha bytes, rows top to bottom */
} media_icon_t;

extern const media_icon_t MEDIA_ICONS[];
extern const size_t MEDIA_ICON_COUNT;

/** The glyph `name` at `size` px, or NULL when it is not compiled in. */
const media_icon_t *media_icon_find(const char *name, int size);

#ifdef __cplusplus
}
#endif
