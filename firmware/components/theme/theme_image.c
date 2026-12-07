/*
 * The device's native image file (docs/contracts/theme/README.md "Image files"): a 12-byte header
 * "M80I" w:u16 h:u16 fmt:u8 rsv:u8 rsv:u16 (little-endian), then the pixels, rows top to bottom. Theme-fw uses it to
 * tell whether a wallpaper entry is usable (480 x 480, fmt 0); the Deck uses the same format for icons. Portable,
 * host-tested (test_host/test_theme_image.c).
 */
#include <string.h>
#include "theme_internal.h"

static uint16_t rd16(const uint8_t *p) { return (uint16_t)(p[0] | (p[1] << 8)); }

static uint64_t pixel_bytes(const theme_image_t *im)
{
    static const uint8_t per_px[3] = {2, 3, 1};
    return (uint64_t)im->w * im->h * per_px[im->fmt];
}

bool theme_image_check(const uint8_t *hdr, size_t hdr_len, uint64_t file_len, theme_image_t *out)
{
    if (!hdr || hdr_len < THEME_IMAGE_HEADER || memcmp(hdr, "M80I", 4) != 0) return false;
    theme_image_t im = {.w = rd16(hdr + 4), .h = rd16(hdr + 6), .fmt = hdr[8]}; /* bytes 9-11 reserved, ignored */
    if (im.w < 1 || im.w > 480 || im.h < 1 || im.h > 480 || im.fmt > 2) return false;
    if (file_len != THEME_IMAGE_HEADER + pixel_bytes(&im)) return false;
    if (out) *out = im;
    return true;
}

bool theme_image_is_wallpaper(const theme_image_t *im)
{
    return im->w == THEME_WALLPAPER_SIZE && im->h == THEME_WALLPAPER_SIZE && im->fmt == 0;
}

bool theme_image_pixel(const uint8_t *file, size_t len, const theme_image_t *im, unsigned x, unsigned y,
                       uint32_t *rgb888, uint8_t *alpha)
{
    if (!file || !im || im->fmt > 2 || x >= im->w || y >= im->h || len != THEME_IMAGE_HEADER + pixel_bytes(im))
        return false;
    const uint8_t *px = file + THEME_IMAGE_HEADER;
    size_t i = (size_t)y * im->w + x, plane = (size_t)im->w * im->h;
    uint32_t c = 0;
    uint8_t a = 255;
    if (im->fmt == 2) {
        a = px[i];
    } else {
        c = ui_rgb565_to_rgb888(rd16(px + 2 * i));
        if (im->fmt == 1) a = px[2 * plane + i];
    }
    if (rgb888) *rgb888 = c;
    if (alpha) *alpha = a;
    return true;
}
