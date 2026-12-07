/*
 * The image file header check (theme_image.c, contract "Image files") against fixtures/image_fmt0/1/2.json.
 */
#include <string.h>
#include "tiny_test.h"
#include "theme_test_util.h"

static uint8_t g_file[THEME_IMAGE_HEADER + 480 * 480 * 3 + 8];

static void test_image_fixtures_decode(void)
{
    CHECK_EQ_INT(THEME_FX_IMAGE_COUNT, 3);
    for (int i = 0; i < THEME_FX_IMAGE_COUNT; i++) {
        const theme_fx_image_t *f = &THEME_FX_IMAGES[i];
        theme_image_t im;
        CHECK(theme_image_check(f->file, f->len, f->len, &im));
        CHECK_EQ_INT(im.w, f->w);
        CHECK_EQ_INT(im.h, f->h);
        CHECK_EQ_INT(im.fmt, f->fmt);
        CHECK_EQ_INT(im.fmt, i);
        CHECK(!theme_image_is_wallpaper(&im));
        CHECK_EQ_INT(f->has_rgb, f->fmt != 2);
        CHECK_EQ_INT(f->has_alpha, f->fmt != 0);
        for (unsigned y = 0; y < im.h; y++)
            for (unsigned x = 0; x < im.w; x++) {
                uint32_t rgb;
                uint8_t a;
                CHECK(theme_image_pixel(f->file, f->len, &im, x, y, &rgb, &a));
                if (f->has_rgb) CHECK_EQ_INT(rgb, f->rgb888[y * im.w + x]);
                CHECK_EQ_INT(a, f->has_alpha ? f->alpha[y * im.w + x] : 255);
            }
        CHECK(!theme_image_pixel(f->file, f->len, &im, im.w, 0, NULL, NULL));
        CHECK(!theme_image_pixel(f->file, f->len, &im, 0, im.h, NULL, NULL));
    }
}

static void test_image_rejections(void)
{
    const theme_fx_image_t *f = &THEME_FX_IMAGES[1];
    uint8_t b[64];
    memcpy(b, f->file, f->len);
    theme_image_t im;
    CHECK(theme_image_check(b, f->len, f->len, &im));
    CHECK(!theme_image_check(b, f->len, f->len - 1, &im)); /* wrong size */
    CHECK(!theme_image_check(b, f->len, f->len + 1, &im));
    CHECK(!theme_image_check(b, 11, f->len, &im));         /* not even a header */
    CHECK(!theme_image_check(NULL, 0, 0, &im));
    b[0] = 'm'; /* wrong magic */
    CHECK(!theme_image_check(b, f->len, f->len, &im));
    memcpy(b, f->file, f->len);
    b[8] = 3; /* fmt 3 */
    CHECK(!theme_image_check(b, f->len, f->len, &im));
    memcpy(b, f->file, f->len);
    b[4] = 0, b[5] = 0; /* w 0 */
    CHECK(!theme_image_check(b, 12, 12, &im));
    b[4] = 0xe1, b[5] = 0x01; /* w 481 (h 4, fmt 1) */
    CHECK(!theme_image_check(b, 12, 12 + 481 * 4 * 3, &im));
    b[4] = 0xe0, b[5] = 0x01; /* w 480: fine at the right size */
    CHECK(theme_image_check(b, 12, 12 + 480 * 4 * 3, &im));
    b[6] = 0, b[7] = 0; /* h 0 */
    CHECK(!theme_image_check(b, 12, 12, &im));
    memcpy(b, f->file, f->len);
    b[9] = 0xaa, b[10] = 0xbb, b[11] = 0xcc; /* reserved bytes are ignored */
    CHECK(theme_image_check(b, f->len, f->len, &im));
}

static void test_wallpaper_shape(void)
{
    memset(g_file, 0, sizeof g_file);
    memcpy(g_file, "M80I\xe0\x01\xe0\x01\x00\x00\x00\x00", 12);
    const size_t len = THEME_IMAGE_HEADER + 480 * 480 * 2;
    theme_image_t im;
    CHECK(theme_image_check(g_file, len, len, &im));
    CHECK(theme_image_is_wallpaper(&im));
    g_file[12 + 2 * (480 * 479 + 479)] = 0x1f; /* the last pixel: blue */
    uint32_t rgb;
    CHECK(theme_image_pixel(g_file, len, &im, 479, 479, &rgb, NULL));
    CHECK_EQ_INT(rgb, 0x0000ff);
    g_file[8] = 1; /* fmt 1 is not a wallpaper (and needs the alpha plane) */
    CHECK(!theme_image_check(g_file, len, len, &im));
    CHECK(theme_image_check(g_file, 12, len + 480 * 480, &im));
    CHECK(!theme_image_is_wallpaper(&im));
    g_file[8] = 0;
    g_file[4] = 0xdf; /* 479 wide */
    CHECK(theme_image_check(g_file, 12, 12 + 479 * 480 * 2, &im));
    CHECK(!theme_image_is_wallpaper(&im));
}

TT_SUITE(run_theme_image_tests, 1000)
{
    RUN(test_image_fixtures_decode);
    RUN(test_image_rejections);
    RUN(test_wallpaper_shape);
}
