/*
 * Icons and looks: the image file format (docs/contracts/theme/README.md "Image files"; README "Icons"), loading an
 * icon from /cache/icons/<hh>/<hex>, and what a tile draws in each look (design/components/keyboard/tile.md "States",
 * "Layers": body, rim, content colour, label colour, badge and progress). Portable C (host-tested:
 * test_host/test_deck_image.c).
 */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "deck_internal.h"

bool deck_image_check(const uint8_t *hdr, size_t hdr_len, uint64_t file_len, deck_image_t *out)
{
    if (!hdr || hdr_len < DECK_IMAGE_HEADER || memcmp(hdr, "M80I", 4) != 0) return false;
    uint16_t w = (uint16_t)(hdr[4] | hdr[5] << 8), h = (uint16_t)(hdr[6] | hdr[7] << 8);
    uint8_t fmt = hdr[8];
    if (w < 1 || w > 480 || h < 1 || h > 480 || fmt > 2) return false;
    static const uint8_t BPP[3] = {2, 3, 1};
    if (file_len != DECK_IMAGE_HEADER + (uint64_t)w * h * BPP[fmt]) return false;
    if (out) {
        out->w = w;
        out->h = h;
        out->fmt = fmt;
    }
    return true;
}

bool deck_image_pixel(const uint8_t *file, size_t len, const deck_image_t *im, unsigned x, unsigned y,
                      uint32_t *rgb888, uint8_t *alpha)
{
    if (!file || x >= im->w || y >= im->h) return false;
    const size_t px = (size_t)im->w * im->h, i = (size_t)y * im->w + x;
    const uint8_t *d = file + DECK_IMAGE_HEADER;
    *rgb888 = 0;
    *alpha = 255;
    if (im->fmt == 2) {
        if (DECK_IMAGE_HEADER + px > len) return false;
        *alpha = d[i];
        return true;
    }
    if (DECK_IMAGE_HEADER + px * (im->fmt == 1 ? 3 : 2) > len) return false;
    uint16_t c = (uint16_t)(d[2 * i] | d[2 * i + 1] << 8); /* little-endian RGB565 */
    uint32_t r5 = c >> 11, g6 = (c >> 5) & 63, b5 = c & 31;
    *rgb888 = ((r5 << 3) | (r5 >> 2)) << 16 | ((g6 << 2) | (g6 >> 4)) << 8 | ((b5 << 3) | (b5 >> 2));
    if (im->fmt == 1) *alpha = d[2 * px + i];
    return true;
}

void deck_icon_path(char *out, size_t n, const uint8_t sha[DECK_SHA_LEN])
{
    static const char D[] = "0123456789abcdef";
    char hex[2 * DECK_SHA_LEN + 1];
    for (int i = 0; i < DECK_SHA_LEN; i++) {
        hex[2 * i] = D[sha[i] >> 4];
        hex[2 * i + 1] = D[sha[i] & 15];
    }
    hex[2 * DECK_SHA_LEN] = '\0';
    snprintf(out, n, "%s/%.2s/%s", DECK_ICONS_DIR, hex, hex); /* 13 + 3 + 64 = 80 bytes with the NUL */
}

static void *fs_alloc(const deck_fs_t *fs, size_t n) { return fs->alloc ? fs->alloc(n) : malloc(n); }
static void fs_free(const deck_fs_t *fs, void *p)
{
    if (fs->free) fs->free(p);
    else free(p);
}

int deck_fs_read_file(const deck_fs_t *fs, const char *path, size_t min, size_t max, uint8_t **buf, size_t *len,
                      bool (*cancelled)(void *ctx), void *cctx)
{
    *buf = NULL;
    *len = 0;
    if (!fs || !fs->open || !fs->read) return DECK_READ_ABSENT;
    long size = 0;
    int err = DECK_FS_ERROR;
    void *f = fs->open(fs->ctx, path, &size, &err);
    if (!f) return err == DECK_FS_ABSENT ? DECK_READ_ABSENT : DECK_READ_ERROR;
    int res = DECK_READ_OK;
    uint8_t *b = NULL;
    if (size < 0 || (size_t)size < min || (size_t)size > max) res = DECK_READ_SIZE;
    else if (!(b = fs_alloc(fs, size ? (size_t)size : 1))) res = DECK_READ_NOMEM;
    size_t got = 0;
    while (res == DECK_READ_OK && got < (size_t)size) {
        size_t want = (size_t)size - got;
        if (fs->chunk && want > fs->chunk) want = fs->chunk;
        long r = fs->read(fs->ctx, f, b + got, want);
        if (r <= 0) res = DECK_READ_ERROR; /* (0: the file ended early -- it changed under us) */
        else got += (size_t)r;
        if (res == DECK_READ_OK && got < (size_t)size && cancelled && cancelled(cctx)) res = DECK_READ_CANCELLED;
    }
    if (fs->close) fs->close(fs->ctx, f);
    if (res != DECK_READ_OK) {
        if (b) fs_free(fs, b);
        return res;
    }
    *buf = b;
    *len = got;
    return DECK_READ_OK;
}

bool deck_icon_load(const deck_fs_t *fs, const uint8_t sha[DECK_SHA_LEN], deck_icon_t *out)
{
    memset(out, 0, sizeof *out);
    char path[96];
    deck_icon_path(path, sizeof path, sha);
    uint8_t *buf;
    size_t n;
    /* one open (one path walk), then the whole file in fs->chunk reads; the largest valid file: 480 x 480 x 3 + 12 */
    if (deck_fs_read_file(fs, path, DECK_IMAGE_HEADER, DECK_IMAGE_HEADER + 480u * 480 * 3, &buf, &n, NULL, NULL) !=
        DECK_READ_OK)
        return false;
    if (!deck_image_check(buf, n, (uint64_t)n, &out->im)) {
        fs_free(fs, buf);
        memset(out, 0, sizeof *out);
        return false;
    }
    out->data = buf;
    out->len = n;
    return true;
}

void deck_icon_free(const deck_fs_t *fs, deck_icon_t *ic)
{
    if (ic->data) fs_free(fs, ic->data);
    memset(ic, 0, sizeof *ic);
}

/* ------------------------------------------------------------------------------------------------ looks */

uint16_t deck_rgb565(uint32_t rgb)
{
    const uint32_t r = (rgb >> 16) & 0xFF, g = (rgb >> 8) & 0xFF, b = rgb & 0xFF;
    return (uint16_t)(((62 * r + 255) / 510) << 11 | ((126 * g + 255) / 510) << 5 | ((62 * b + 255) / 510));
}

ui_token_t deck_hue_tk(uint8_t h, int p)
{
    if (h >= 1 && h <= 8) return (ui_token_t)(UI_TK_HUE_FIRST + (h - 1) * UI_TK_HUE_STRIDE + (p & 3));
    static const ui_token_t NEUTRAL[4] = {UI_TK_HUE_NEUTRAL, UI_TK_HUE_NEUTRAL_FILL, UI_TK_HUE_NEUTRAL_EDGE,
                                          UI_TK_HUE_NEUTRAL_ON};
    return NEUTRAL[p & 3];
}

static deck_color_t TK(ui_token_t t) { return (deck_color_t){DECK_COLOR_TOKEN, (uint32_t)t}; }
static deck_color_t RGB(uint32_t v) { return (deck_color_t){DECK_COLOR_RGB, v & 0xFFFFFF}; }
static const deck_color_t NONE = {DECK_COLOR_NONE, 0};

const char *deck_look_name(uint8_t look)
{
    static const char *const N[DECK_LOOK_COUNT] = {"idle", "pressed", "long", "on", "off", "back", "ack_ok",
                                                    "ack_failed", "unavailable", "custom"};
    return look < DECK_LOOK_COUNT ? N[look] : "idle";
}

const char *deck_tile_kind_name(uint8_t kind)
{
    static const char *const N[] = {"push", "toggle", "folder", "back"};
    return kind < 4 ? N[kind] : "push";
}

void deck_paint(uint8_t look, uint8_t kind, uint8_t hue, bool has_bg, uint32_t bg, bool has_fg, uint32_t fg,
                uint8_t tile_style, deck_paint_t *o)
{
    const bool tinted = tile_style == UI_TILE_STYLE_TINTED;
    if (hue > 8) hue = 0;
    memset(o, 0, sizeof *o);
    o->glyph = DECK_GLYPH_ICON;
    o->image = true;
    o->badge = true;
    o->progress = kind == DECK_TILE_PUSH;
    /* progress: track color.track (tinted idle: hue.edge, the track would vanish into hue.fill), fill hue */
    o->track = TK(UI_TK_TRACK);
    o->bar = TK(deck_hue_tk(hue, 0));
    switch (look) {
    case DECK_LOOK_PRESSED:
    case DECK_LOOK_LONG:
        o->body = TK(UI_TK_RAISE);
        o->rim = NONE;
        o->content = o->label = TK(UI_TK_TEXT);
        o->ring = look == DECK_LOOK_LONG;
        o->image = false; /* pressed and acknowledged looks replace a full-colour image while they last */
        o->badge = o->progress = false;
        if (kind == DECK_TILE_BACK) o->glyph = DECK_GLYPH_BACK;
        break;
    case DECK_LOOK_ON:
        o->body = TK(deck_hue_tk(hue, 0));
        o->rim = NONE;
        o->content = o->label = TK(deck_hue_tk(hue, 3));
        break;
    case DECK_LOOK_OFF:
        o->body = TK(UI_TK_SURFACE);
        o->rim = TK(UI_TK_LINE);
        o->content = TK(UI_TK_OFF);
        o->label = TK(UI_TK_MUTED);
        break;
    case DECK_LOOK_BACK:
        o->body = TK(UI_TK_SURFACE_2);
        o->rim = TK(UI_TK_LINE);
        o->content = o->label = TK(UI_TK_TEXT_2);
        o->glyph = DECK_GLYPH_BACK;
        o->badge = o->progress = false;
        break;
    case DECK_LOOK_ACK_OK:
    case DECK_LOOK_ACK_FAILED:
        o->body = TK(UI_TK_SURFACE_2);
        o->rim = TK(UI_TK_LINE);
        o->content = TK(look == DECK_LOOK_ACK_OK ? UI_TK_OK : UI_TK_ERROR);
        o->label = TK(UI_TK_TEXT_2);
        o->glyph = look == DECK_LOOK_ACK_OK ? DECK_GLYPH_CHECK : DECK_GLYPH_X;
        o->image = false;
        o->badge = o->progress = false;
        break;
    case DECK_LOOK_UNAVAILABLE:
        o->body = TK(UI_TK_SURFACE);
        o->rim = TK(UI_TK_LINE);
        o->content = TK(UI_TK_OFF);
        o->label = TK(UI_TK_MUTED);
        o->badge = o->progress = false;
        break;
    case DECK_LOOK_CUSTOM: /* own colours: the idle look (and a toggle's on look) */
        if (has_bg) {
            o->body = RGB(bg);
            o->rim = NONE;
        } else if (tinted) {
            o->body = TK(deck_hue_tk(hue, 1));
            o->rim = TK(deck_hue_tk(hue, 2));
            o->track = TK(deck_hue_tk(hue, 2));
        } else {
            o->body = TK(UI_TK_SURFACE);
            o->rim = TK(UI_TK_LINE);
        }
        o->content = o->label = has_fg ? RGB(fg) : TK(UI_TK_TEXT);
        break;
    case DECK_LOOK_IDLE:
    default:
        if (tinted) {
            o->body = TK(deck_hue_tk(hue, 1));
            o->rim = TK(deck_hue_tk(hue, 2));
            o->track = TK(deck_hue_tk(hue, 2));
        } else {
            o->body = TK(UI_TK_SURFACE);
            o->rim = TK(UI_TK_LINE);
        }
        o->content = TK(deck_hue_tk(hue, 0));
        o->label = TK(UI_TK_TEXT_2);
        break;
    }
}
