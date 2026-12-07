/*
 * The Home background on the device (docs/contracts/imaging/README.md "Seams" S3, owner imaging-fw; consumers home-fw,
 * media-fw): one image object behind Home and the image files other components draw (the media cover). The consumer
 * component REQUIRES imaging. Rules: rotation of a WALLPAPER background commits on its own; every other change is
 * committed only by imaging_bg_commit; a request made while another is loading replaces it.
 */
#pragma once
#include <stdbool.h>
#include <stdint.h>
#include "lvgl.h"

typedef enum { IMAGING_BG_NONE = 0, IMAGING_BG_WALLPAPER, IMAGING_BG_ARTWORK } imaging_bg_mode_t;
typedef enum { IMAGING_IDLE = 0, IMAGING_PENDING, IMAGING_READY, IMAGING_FAILED } imaging_status_t;

/** Create the background object as the first child of the Home page (480 x 480 at 0, 0; hidden until an image is
 *  committed). Once, from the Home screen's create(). LVGL task. */
lv_obj_t *imaging_bg_create(lv_obj_t *page);

/** Ask for a background. WALLPAPER: theme-fw's current selection (sha ignored); ARTWORK: /cache/media/<sha>; NONE.
 *  The same request again is a no-op. Starts loading at once (imaging-fw's task) and returns. LVGL task. */
void imaging_bg_request(imaging_bg_mode_t mode, const uint8_t sha[32]);

/** The last request: PENDING while loading; READY when loaded and not yet committed, or committed; FAILED when there is
 *  nothing to draw (NONE, no selection, missing or invalid file, read error, no PSRAM). LVGL task. */
imaging_status_t imaging_bg_status(void);

/** Make the last request the drawn background if it is READY or FAILED (FAILED and NONE hide the image) and
 *  invalidate the page once; nothing if it is PENDING or already drawn. Returns true if the drawn background
 *  changed. LVGL task; home-fw calls it in the same LVGL call as its own layout change. */
bool imaging_bg_commit(void);

/** The drawn background is an image (the on-image set applies). LVGL task. */
bool imaging_bg_on_image(void);

/* ---- image files for other components (the media cover) ---------------------------------------------------- */

typedef struct {
    lv_image_dsc_t dsc;  /* header.w, h, cf (RGB565, RGB565A8 or A8), stride; data -> buf */
    uint8_t *buf;        /* PSRAM, owned by the image; NULL until the first load */
    size_t cap;          /* bytes allocated in buf */
} imaging_img_t;

/** Read the image file at path (absolute, under the SD mount point) into img, reusing img->buf when large enough.
 *  Applies the header rules (theme contract "Image files") and w <= max_w, h <= max_h. false: missing or invalid,
 *  img unchanged. Blocking SD read: any task but the LVGL task for files above 64 KiB. */
bool imaging_file_load(const char *path, uint16_t max_w, uint16_t max_h, imaging_img_t *img);
/** Header and length only: the file is a valid image of exactly w x h in fmt. Any task. */
bool imaging_file_check(const char *path, uint16_t w, uint16_t h, uint8_t fmt);
void imaging_img_free(imaging_img_t *img);
