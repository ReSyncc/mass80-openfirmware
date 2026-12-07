/*
 * The media widget (docs/contracts/media/README.md "On the device: the media widget"; design/components/keyboard/
 * media-widget.md, design/patterns/home-widgets.md "Media widget"), plugged into Home's widget registry
 * (home_widget.h, seam H1): kind "media", 220 high for full and no_artwork, 188 for transport, 0 for absent (or with
 * the state discarded, the link lost, media off for this computer).
 *
 * Positions, relative to the panel's outer top left (media-widget.md "Anatomy"; the transport row and the
 * transport-only app name as the reference renders them -- design/reference/keyboard/kb.css: the row centred, previous
 * at 68, play or pause at 164, next at 296; the app name centred on the 84 px head, y 46):
 *
 *   cover or placeholder  16, 16, 84 x 84, corners radius.control (the cover's rounded by clip_corner)
 *   title / artist / source  116, 22 / 46 / 74, 316 wide (text-m 24 / text-s 20 / mono-s 20), cut with "..."
 *   app (transport only)  116, 46, 316 x 24
 *   elapsed, bar, total   16, 116, tw x 20 | 16 + tw + 12, 122, 416 - 2 tw - 24 x 8 | 432 - tw, 116, tw x 20
 *   previous, play or pause, next  68 / 164 / 296, 148 (transport only: 116), 84 / 120 / 84 x 56, corners radius.tile
 *
 * Repaint (README "Between updates"): the widget invalidates only what changed -- the elapsed box once a second while
 * the rate is above 0, one segment when the lit count changes (solid: the span between the ends), the play or pause
 * button when playing changes, each button whose enabled state changed, a button pressed and released, the head and
 * progress row on a new track in the same form. Every text sits in a box of its own size, which clips the label's
 * invalidation (LVGL adds a quarter line around a label). A change of the form drawn, or of the background while full,
 * changes layout_gen: Home's one full repaint rebuilds the widget (until then refresh() leaves the old one as it is).
 *
 * Instances: H1 has no instance argument -- a kind is built once per panel (Home's media panel, dbg.home's test frame,
 * both at once) and refreshed once per tick. Each build makes an instance rooted in a box filling its panel; the
 * instance ends when that root is deleted with its panel (LV_EVENT_DELETE), so release() has nothing to do; refresh()
 * updates every live instance. The state is one for all of them.
 *
 * The cover: every instance draws from one image buffer only, the pinned one (media_core_take); s_cover_dsc names its
 * pixels. LVGL task only, as every callback of the registry.
 */
#include <stdio.h>
#include <string.h>
#include "appstate.h"
#include "esp_log.h"
#include "home_widget.h"
#include "media_core.h"
#include "media_esp.h"
#include "media_icons.h"
#include "ui_screen.h"

static const char *TAG = "media";

#define PANEL_FULL_H HOME_LARGE_H /* 220 */
#define PANEL_TRANSPORT_H 188
#define PAD 16
#define COVER 84
#define HEAD_X 116
#define HEAD_W 316
#define TITLE_Y 22
#define ARTIST_Y 46
#define SOURCE_Y 74
#define APP_Y 46
#define ROW_Y 116
#define BAR_Y 122
#define BAR_H 8
#define BTN_Y 148
#define BTN_Y_TRANSPORT 116
#define BTN_H 56
#define GLYPH 28
#define INSTANCES 3              /* Home's panel, dbg.home's frame, one spare */

static const int BTN_X[MEDIA_CMD_COUNT] = {68, 164, 296};
static const int BTN_W[MEDIA_CMD_COUNT] = {84, 120, 84};

/* A colour: a theme token without an image, a fixed on-image colour (UI_IMAGE_*) with its opacity on one. */
typedef struct {
    ui_token_t tk;
    uint32_t rgb;
    uint8_t opa;
} paint_t;
#define TK(t) ((paint_t){.tk = (t), .opa = 0})
#define IMG(n) ((paint_t){.rgb = UI_IMAGE_##n##_RGB888, .opa = UI_IMAGE_##n##_OPA})

static lv_color_t paint_color(paint_t p) { return p.opa ? lv_color_hex(p.rgb) : ui_color(p.tk); }
static lv_opa_t paint_opa(paint_t p) { return p.opa ? p.opa : LV_OPA_COVER; }

/* One widget as built in one panel. */
typedef struct {
    lv_obj_t *root;             /* NULL: free; a box filling the panel from its outer top left */
    lv_obj_t *cover, *cover_img, *title, *artist, *source, *app, *elapsed, *bar, *total, *btn[MEDIA_CMD_COUNT];
    home_look_t look;
    uint8_t built_shown;
    uint8_t built_bg[MEDIA_HASH];
    uint32_t applied_gen, serial;
    /* what it draws */
    char d_title[MEDIA_TITLE_MAX + 1], d_artist[MEDIA_ARTIST_MAX + 1], d_source[MEDIA_SOURCE_MAX + 1];
    char d_app[MEDIA_APP_MAX + 1], d_elapsed[24], d_total[24];
    bool d_cover_image, d_has_pos, d_pause;
    uint8_t d_cover[MEDIA_HASH];
    uint8_t enabled;
    int8_t pressed;
    int tw, bar_w, lit, fill;
    media_ticker_t ticker;
} inst_t;

static inst_t s_inst[INSTANCES];

static struct {
    /* the published state as last taken (height() takes) and Home's layout of it */
    media_state_t st;
    uint32_t st_gen;
    uint32_t layout_gen;
    uint8_t last_shown;
    uint8_t last_bg[MEDIA_HASH];
    uint32_t serial;
    media_ui_diag_t diag;
    bool dirty;
} W;

static lv_image_dsc_t s_cover_dsc; /* the pinned buffer's pixels (84 x 84 RGB565) */
static lv_image_dsc_t s_glyph_dsc[6];

static void diag_flush(void);
static bool solid(void) { return ui_switch(UI_SWITCH_BAR_STYLE) == UI_BAR_STYLE_SOLID; }

/* ------------------------------------------------------------------------------------------------ the state */

static void cache_drop(const lv_image_dsc_t *d)
{
    if (d->data && (lv_image_cache_is_enabled() || lv_image_header_cache_is_enabled())) lv_image_cache_drop(d);
}

/* The newest published state, when there is one; the pinned buffer's pixels become the cover's. */
static void sync(void)
{
    if (!media_core_take(&W.st, &W.st_gen)) return;
    const lv_image_dsc_t *d = media_esp_cover(media_core_pinned());
    if (d && d->data != s_cover_dsc.data) { /* no invalidation here: drawn with the new layout or by refresh() */
        cache_drop(&s_cover_dsc);
        s_cover_dsc = *d;
    }
    const bool full = W.st.shown == MEDIA_FORM_FULL;
    if (W.st.shown != W.last_shown || (full && memcmp(W.st.bg, W.last_bg, MEDIA_HASH) != 0)) W.layout_gen++;
    W.last_shown = W.st.shown;
    if (full) memcpy(W.last_bg, W.st.bg, MEDIA_HASH);
    W.dirty = true;
    diag_flush();
}

static int mw_height(void *ctx, const uint8_t *entry, size_t len)
{
    (void)ctx, (void)entry, (void)len;
    sync();
    if (!appstate_linked() || !home_media_enabled()) return 0; /* (the link task discards the state at its tick) */
    switch (W.st.shown) {
    case MEDIA_FORM_FULL:
    case MEDIA_FORM_NO_ARTWORK: return PANEL_FULL_H;
    case MEDIA_FORM_TRANSPORT: return PANEL_TRANSPORT_H;
    default: return 0;
    }
}

static uint32_t mw_gen(void *ctx)
{
    (void)ctx;
    return W.layout_gen;
}

static bool mw_background(void *ctx, uint8_t sha[32])
{
    (void)ctx;
    if (W.st.shown != MEDIA_FORM_FULL) return false;
    memcpy(sha, W.st.bg, MEDIA_HASH);
    return true;
}

/* ------------------------------------------------------------------------------------------------ drawing */

static lv_area_t at(const lv_area_t *b, int x, int y, int w, int h)
{
    lv_area_t a = {b->x1 + x, b->y1 + y, b->x1 + x + w - 1, b->y1 + y + h - 1};
    return a;
}

static void fill(lv_layer_t *layer, const lv_area_t *a, paint_t p, int radius, const paint_t *rim)
{
    lv_draw_rect_dsc_t d;
    lv_draw_rect_dsc_init(&d);
    d.bg_color = paint_color(p);
    d.bg_opa = paint_opa(p);
    d.radius = radius;
    if (rim) {
        d.border_width = UI_SIZE_HAIRLINE;
        d.border_color = paint_color(*rim);
        d.border_opa = paint_opa(*rim);
    }
    lv_draw_rect(layer, &d, a);
}

static const lv_image_dsc_t *glyph(const char *name)
{
    const media_icon_t *g = media_icon_find(name, GLYPH);
    if (!g) return NULL;
    lv_image_dsc_t *d = &s_glyph_dsc[(size_t)(g - MEDIA_ICONS) % 6]; /* static: LVGL may key caches by pointer */
    if (!d->data) {
        d->header.magic = LV_IMAGE_HEADER_MAGIC;
        d->header.cf = LV_COLOR_FORMAT_A8;
        d->header.w = g->size;
        d->header.h = g->size;
        d->header.stride = g->size;
        d->data_size = (uint32_t)g->size * g->size;
        d->data = g->a8;
    }
    return d;
}

/* One flat shape in one colour: the A8 glyph tinted, its opacity applied once (an on-image colour). */
static void draw_glyph(lv_layer_t *layer, const char *name, const lv_area_t *box, paint_t p)
{
    const lv_image_dsc_t *d = glyph(name);
    if (!d) return;
    const int s = d->header.w;
    lv_area_t g = at(box, (lv_area_get_width(box) - s) / 2, (lv_area_get_height(box) - s) / 2, s, s);
    lv_draw_image_dsc_t img;
    lv_draw_image_dsc_init(&img);
    img.src = d;
    img.recolor = paint_color(p);
    img.recolor_opa = LV_OPA_COVER;
    img.opa = paint_opa(p);
    lv_draw_image(layer, &img, &g);
}

/* The placeholder tile (no cover): surface-2 with a line rim and the note in hue-pink; on an image, image.control with
 * no rim and the note in image.hue-pink. Nothing while the cover image is shown (the child draws it). */
static void cover_draw(lv_event_t *e)
{
    const inst_t *I = lv_event_get_user_data(e);
    if (!I->root || I->d_cover_image) return;
    lv_layer_t *layer = lv_event_get_layer(e);
    lv_area_t a;
    lv_obj_get_coords(lv_event_get_current_target(e), &a);
    const int r = ui_radius(UI_RADIUS_CONTROL);
    if (I->look.on_image) {
        fill(layer, &a, IMG(CONTROL), r, NULL);
        draw_glyph(layer, "note", &a, IMG(HUE_PINK));
    } else {
        const paint_t rim = TK(UI_TK_LINE);
        fill(layer, &a, TK(UI_TK_SURFACE_2), r, &rim);
        draw_glyph(layer, "note", &a, TK(UI_TK_HUE_PINK));
    }
}

/* bar.md: segmented (24, gap 4, square ends) or solid (track and fill, radius.badge capped at half the height); lit in
 * accent, the track in color.track (on an image image.track). */
static void bar_draw(lv_event_t *e)
{
    const inst_t *I = lv_event_get_user_data(e);
    if (!I->root) return;
    lv_layer_t *layer = lv_event_get_layer(e);
    lv_area_t a;
    lv_obj_get_coords(lv_event_get_current_target(e), &a);
    const int w = lv_area_get_width(&a);
    const paint_t track = I->look.on_image ? IMG(TRACK) : TK(UI_TK_TRACK), lit = TK(UI_TK_ACCENT);
    if (solid()) {
        int r = ui_radius(UI_RADIUS_BADGE);
        if (r > BAR_H / 2) r = BAR_H / 2;
        lv_area_t t = at(&a, 0, 0, w, BAR_H);
        fill(layer, &t, track, r, NULL);
        if (I->fill > 0) {
            lv_area_t f = at(&a, 0, 0, I->fill, BAR_H);
            fill(layer, &f, lit, r, NULL);
        }
        return;
    }
    for (int k = 0; k < MEDIA_SEGMENTS; k++) {
        int x0, x1;
        media_bar_segment(k, MEDIA_SEGMENTS, w, &x0, &x1);
        lv_area_t s = at(&a, x0, 0, x1 - x0, BAR_H);
        fill(layer, &s, k < I->lit ? lit : track, 0, NULL);
    }
}

static bool enabled(const inst_t *I, int i) { return (I->enabled >> i) & 1u; }

/* media-widget.md "Anatomy" and "States": rest, pressed (while held), disabled (not in `can`). */
static void btn_draw(lv_event_t *e)
{
    const inst_t *I = lv_event_get_user_data(e);
    if (!I->root) return;
    lv_obj_t *o = lv_event_get_current_target(e);
    const int i = (int)(intptr_t)lv_obj_get_user_data(o);
    lv_layer_t *layer = lv_event_get_layer(e);
    lv_area_t a;
    lv_obj_get_coords(o, &a);
    const int r = ui_radius(UI_RADIUS_TILE);
    const char *name = i == MEDIA_CMD_PREVIOUS ? "prev" : i == MEDIA_CMD_NEXT ? "next" : I->d_pause ? "pause" : "play";
    const bool img = I->look.on_image;
    const paint_t line = TK(UI_TK_LINE);
    if (!enabled(I, i)) {
        if (img) fill(layer, &a, IMG(CONTROL), r, NULL);
        else fill(layer, &a, TK(UI_TK_SURFACE_2), r, &line);
        draw_glyph(layer, name, &a, img ? IMG(TRACK) : TK(UI_TK_OFF));
    } else if (I->pressed == i) {
        fill(layer, &a, img ? IMG(TRACK) : TK(UI_TK_RAISE), r, NULL);
        draw_glyph(layer, name, &a, img ? IMG(TEXT) : TK(UI_TK_TEXT));
    } else if (i == MEDIA_CMD_PLAY_PAUSE) {
        fill(layer, &a, TK(UI_TK_ACCENT), r, NULL);
        draw_glyph(layer, name, &a, TK(UI_TK_ON_ACCENT));
    } else {
        if (img) fill(layer, &a, IMG(CONTROL), r, NULL);
        else fill(layer, &a, TK(UI_TK_SURFACE_2), r, &line);
        draw_glyph(layer, name, &a, img ? IMG(TEXT) : TK(UI_TK_TEXT));
    }
}

/* ------------------------------------------------------------------------------------------------ diagnostics */

/* The newest live instance (dbg.media_ui describes it), or NULL. */
static const inst_t *newest(void)
{
    const inst_t *n = NULL;
    for (int k = 0; k < INSTANCES; k++)
        if (s_inst[k].root && (!n || (int32_t)(s_inst[k].serial - n->serial) > 0)) n = &s_inst[k];
    return n;
}

static void diag_flush(void)
{
    if (!W.dirty) return;
    W.dirty = false;
    media_ui_diag_t *d = &W.diag;
    const inst_t *I = newest();
    static const inst_t NONE = {.pressed = -1};
    if (!I) I = &NONE;
    d->built = I->root != NULL;
    d->on_image = I->look.on_image;
    d->shown = I->root ? I->built_shown : MEDIA_FORM_ABSENT;
    d->track = W.st.track;
    d->background = W.st.shown == MEDIA_FORM_FULL;
    memcpy(d->bg, W.st.bg, MEDIA_HASH);
    d->cover_image = I->d_cover_image;
    d->has_pos = I->d_has_pos;
    d->pause_glyph = I->d_pause;
    d->enabled = I->enabled;
    d->pressed = I->pressed;
    d->tw = I->tw, d->bar_w = I->bar_w, d->lit = I->lit, d->fill = I->fill;
    snprintf(d->title, sizeof d->title, "%s", I->title ? lv_label_get_text(I->title) : ""); /* as drawn (fitted) */
    snprintf(d->artist, sizeof d->artist, "%s", I->artist ? lv_label_get_text(I->artist) : "");
    snprintf(d->source, sizeof d->source, "%s", I->source ? lv_label_get_text(I->source) : "");
    snprintf(d->app, sizeof d->app, "%s", I->app ? lv_label_get_text(I->app) : "");
    memcpy(d->elapsed, I->d_elapsed, sizeof d->elapsed);
    memcpy(d->total, I->d_total, sizeof d->total);
    d->gen = W.layout_gen;
    media_core_ui_diag_set(d);
}

/* ------------------------------------------------------------------------------------------------ taps */

static void btn_event(lv_event_t *e)
{
    inst_t *I = lv_event_get_user_data(e);
    if (!I->root) return;
    lv_obj_t *o = lv_event_get_current_target(e);
    const int i = (int)(intptr_t)lv_obj_get_user_data(o);
    switch (lv_event_get_code(e)) {
    case LV_EVENT_PRESSED:
        if (!enabled(I, i)) return;
        I->pressed = (int8_t)i;
        lv_obj_invalidate(o);
        break;
    case LV_EVENT_RELEASED:
    case LV_EVENT_PRESS_LOST:
        if (I->pressed != i) return;
        I->pressed = -1;
        lv_obj_invalidate(o);
        break;
    case LV_EVENT_CLICKED: /* up inside: the command; the glyph changes only with the next STATE */
        if (enabled(I, i)) (void)media_core_press((media_cmd_t)i, I->d_pause);
        break;
    default: return;
    }
    W.dirty = true;
    diag_flush();
}

/* The root and every part with it are deleted with the panel: the instance ends. */
static void root_deleted(lv_event_t *e)
{
    inst_t *I = lv_event_get_user_data(e);
    memset(I, 0, sizeof *I);
    I->pressed = -1;
    W.dirty = true;
    diag_flush();
}

/* ------------------------------------------------------------------------------------------------ build */

/* A label filling a box of w x the role's line at x, y of the root: the box clips the label's invalidation (LVGL adds
 * a quarter line around a label), so a change repaints exactly the box. */
static lv_obj_t *label(inst_t *I, ui_type_t role, ui_token_t tk, paint_t on_image, int x, int y, int w)
{
    const int h = ui_type_info(role)->line;
    lv_obj_t *box = ui_box(I->root);
    lv_obj_set_pos(box, x, y);
    lv_obj_set_size(box, w, h);
    lv_obj_t *l = ui_label(box, ui_font(role), tk, "");
    if (I->look.on_image) {
        lv_obj_set_style_text_color(l, paint_color(on_image), 0);
        lv_obj_set_style_text_opa(l, paint_opa(on_image), 0);
    }
    lv_obj_set_pos(l, 0, 0);
    lv_obj_set_size(l, w, h);
    lv_label_set_long_mode(l, LV_LABEL_LONG_CLIP);
    return l;
}

/* A label's box, placed and sized. */
static void box_at(lv_obj_t *l, int x, int y, int w)
{
    lv_obj_t *box = lv_obj_get_parent(l);
    const int h = (int)lv_obj_get_style_height(l, 0);
    lv_obj_set_pos(box, x, y);
    lv_obj_set_size(box, w, h);
    lv_obj_set_size(l, w, h);
}

/* text in one line of w px in the role's face: as it is, or cut at a character boundary with "..." so that the whole
 * fits (media-widget.md: "one line each, cut with "..." at 316 px"; the word roles have no ellipsis glyph). */
static void fit(ui_type_t role, const char *text, int w, char *out, size_t n)
{
    const lv_font_t *f = ui_font(role);
    const int tr = ui_type_info(role)->tracking;
    const size_t len = strlen(text);
    if (len >= n || lv_text_get_width(text, (uint32_t)len, f, tr) <= w) {
        snprintf(out, n, "%s", text);
        return;
    }
    uint16_t cut[MEDIA_TITLE_MAX + 1]; /* the character boundaries: prefix lengths 0 .. len */
    int m = 0;
    for (size_t i = 0; i <= len && m < (int)(sizeof cut / sizeof cut[0]); i++)
        if (i == len || ((uint8_t)text[i] & 0xC0) != 0x80) cut[m++] = (uint16_t)i;
    char buf[MEDIA_TITLE_MAX + 4];
    int lo = 0, hi = m - 1; /* the longest prefix whose "<prefix>..." fits (0: "..." alone) */
    while (lo < hi) {
        const int mid = (lo + hi + 1) / 2;
        memcpy(buf, text, cut[mid]);
        memcpy(buf + cut[mid], "...", 4);
        if (lv_text_get_width(buf, cut[mid] + 3u, f, tr) <= w) lo = mid;
        else hi = mid - 1;
    }
    snprintf(out, n, "%.*s...", (int)cut[lo], text);
}

/* A head line: set when the state's text differs from the one drawn (src keeps the state's text, the label the fitted
 * one); force fits it again (a new typeface). */
static void set_head(lv_obj_t *l, char *src, size_t cap, const char *text, ui_type_t role, bool force)
{
    if (!l || (!force && strcmp(src, text) == 0)) return;
    if (src != text) snprintf(src, cap, "%s", text);
    char t[MEDIA_TITLE_MAX + 4];
    fit(role, text, HEAD_W, t, sizeof t);
    if (strcmp(lv_label_get_text(l), t) != 0) lv_label_set_text(l, t);
    W.dirty = true;
}

/* A time box: set when its text changes. */
static void set_text(lv_obj_t *l, char *drawn, size_t cap, const char *text)
{
    if (!l || strcmp(drawn, text) == 0) return;
    snprintf(drawn, cap, "%s", text);
    lv_label_set_text(l, text);
    W.dirty = true;
}

static void build_buttons(inst_t *I, int y)
{
    for (int i = 0; i < MEDIA_CMD_COUNT; i++) {
        lv_obj_t *b = ui_box(I->root);
        lv_obj_set_pos(b, BTN_X[i], y);
        lv_obj_set_size(b, BTN_W[i], BTN_H);
        lv_obj_set_user_data(b, (void *)(intptr_t)i);
        lv_obj_remove_flag(b, LV_OBJ_FLAG_PRESS_LOCK);        /* up inside only: sliding off is a press lost */
        lv_obj_remove_flag(b, LV_OBJ_FLAG_SCROLL_ON_FOCUS);
        lv_obj_remove_flag(b, LV_OBJ_FLAG_CLICK_FOCUSABLE);
        lv_obj_add_event_cb(b, btn_draw, LV_EVENT_DRAW_MAIN, I);
        lv_obj_add_event_cb(b, btn_event, LV_EVENT_PRESSED, I);
        lv_obj_add_event_cb(b, btn_event, LV_EVENT_RELEASED, I);
        lv_obj_add_event_cb(b, btn_event, LV_EVENT_PRESS_LOST, I);
        lv_obj_add_event_cb(b, btn_event, LV_EVENT_CLICKED, I);
        I->btn[i] = b;
    }
}

static void set_clickable(lv_obj_t *o, bool on)
{
    if (on) lv_obj_add_flag(o, LV_OBJ_FLAG_CLICKABLE);
    else lv_obj_remove_flag(o, LV_OBJ_FLAG_CLICKABLE);
}

static void set_hidden(lv_obj_t *o, bool hidden)
{
    if (!o || hidden == lv_obj_has_flag(o, LV_OBJ_FLAG_HIDDEN)) return;
    if (hidden) lv_obj_add_flag(o, LV_OBJ_FLAG_HIDDEN);
    else lv_obj_remove_flag(o, LV_OBJ_FLAG_HIDDEN);
}

/* The time boxes and the bar for the total's text (tw: the design's box, the text's width plus its tracking). */
static void place_row(inst_t *I)
{
    lv_point_t p;
    const ui_type_info_t *ti = ui_type_info(UI_TYPE_MONO_S);
    lv_text_get_size(&p, I->d_total, ui_font(UI_TYPE_MONO_S), ti->tracking, 0, LV_COORD_MAX, LV_TEXT_FLAG_NONE);
    I->tw = p.x + ti->tracking;
    I->bar_w = media_bar_width(I->tw);
    box_at(I->elapsed, PAD, ROW_Y, I->tw);
    box_at(I->total, PAD + 416 - I->tw, ROW_Y, I->tw);
    lv_obj_set_pos(I->bar, PAD + I->tw + 12, BAR_Y);
    lv_obj_set_size(I->bar, I->bar_w, BAR_H);
}

/* The elapsed box and the bar from the ticker (force: a new state, a new build): only what changed is invalidated. */
static void tick_row(inst_t *I, bool force)
{
    if (!I->d_has_pos) return;
    media_clock_t c;
    media_esp_now(&c);
    if (!media_ticker_step(&I->ticker, &W.st, &c, force)) return;
    char t[24];
    media_time_format(I->ticker.shown_ms, media_time_pattern(W.st.dur_ms), t, sizeof t);
    set_text(I->elapsed, I->d_elapsed, sizeof I->d_elapsed, t);
    const int lit = media_bar_lit(I->ticker.shown_ms, W.st.dur_ms, MEDIA_SEGMENTS);
    const int f = media_bar_fill(I->ticker.shown_ms, W.st.dur_ms, I->bar_w, BAR_H);
    lv_area_t a;
    lv_obj_get_coords(I->bar, &a);
    if (solid() && f != I->fill) {
        const int lo0 = (f < I->fill ? f : I->fill) - BAR_H, hi0 = (f < I->fill ? I->fill : f) + BAR_H;
        const int lo = lo0 < 0 ? 0 : lo0, hi = hi0 > I->bar_w ? I->bar_w : hi0;
        lv_area_t r = at(&a, lo, 0, hi - lo, BAR_H);
        lv_obj_invalidate_area(I->bar, &r);
    } else if (!solid() && lit != I->lit) {
        int x0, x1, y0, y1;
        media_bar_segment(lit < I->lit ? lit : I->lit, MEDIA_SEGMENTS, I->bar_w, &x0, &y0);
        media_bar_segment((lit < I->lit ? I->lit : lit) - 1, MEDIA_SEGMENTS, I->bar_w, &y1, &x1);
        lv_area_t r = at(&a, x0, 0, x1 - x0, BAR_H);
        lv_obj_invalidate_area(I->bar, &r);
    }
    if (lit != I->lit || f != I->fill) W.dirty = true;
    I->lit = lit;
    I->fill = f;
}

/* Bring every part of I to the state taken (force: just built, everything computed afresh). */
static void apply(inst_t *I, bool force)
{
    const media_state_t *s = &W.st;
    const bool fresh = force || I->applied_gen != W.st_gen;
    I->applied_gen = W.st_gen;
    /* head */
    if (s->shown == MEDIA_FORM_TRANSPORT) {
        set_head(I->app, I->d_app, sizeof I->d_app, s->has_app ? s->app : "", UI_TYPE_TEXT_M, force);
    } else {
        set_head(I->title, I->d_title, sizeof I->d_title, s->has_title ? s->title : "", UI_TYPE_TEXT_M, force);
        set_head(I->artist, I->d_artist, sizeof I->d_artist, s->has_artist ? s->artist : "", UI_TYPE_TEXT_S, force);
        set_head(I->source, I->d_source, sizeof I->d_source, s->has_source ? s->source : "", UI_TYPE_MONO_S, force);
    }
    const bool cover_image = s->shown == MEDIA_FORM_FULL && s->cover_buf >= 0 && s_cover_dsc.data;
    if (force || cover_image != I->d_cover_image || (cover_image && memcmp(I->d_cover, s->cover, MEDIA_HASH) != 0)) {
        I->d_cover_image = cover_image;
        if (cover_image) memcpy(I->d_cover, s->cover, MEDIA_HASH);
        set_hidden(I->cover_img, !cover_image);
        lv_obj_invalidate(I->cover);
        W.dirty = true;
    }
    /* progress row */
    if (I->elapsed) {
        const bool pos = media_has_position(s);
        if (pos != I->d_has_pos || force) {
            I->d_has_pos = pos;
            set_hidden(lv_obj_get_parent(I->elapsed), !pos);
            set_hidden(I->bar, !pos);
            set_hidden(lv_obj_get_parent(I->total), !pos);
            W.dirty = true;
        }
        if (pos) {
            char t[24];
            media_time_format(s->dur_ms, media_time_pattern(s->dur_ms), t, sizeof t);
            const bool new_total = force || strcmp(t, I->d_total) != 0;
            set_text(I->total, I->d_total, sizeof I->d_total, t);
            if (new_total) {
                place_row(I);
                lv_obj_invalidate(I->bar);
                I->ticker.valid = false;
            }
            tick_row(I, fresh || new_total);
        }
    }
    /* transport: enabled buttons, the play or pause glyph */
    const bool pause = s->playing == 1;
    const uint8_t en = (uint8_t)(s->can & MEDIA_CAN_ALL);
    for (int i = 0; i < MEDIA_CMD_COUNT; i++) {
        const bool was = enabled(I, i), now = (en >> i) & 1u;
        const bool glyph_changed = i == MEDIA_CMD_PLAY_PAUSE && pause != I->d_pause;
        if (force || was != now) {
            set_clickable(I->btn[i], now);
            if (!now && I->pressed == i) I->pressed = -1;
        }
        if (!force && (was != now || glyph_changed)) lv_obj_invalidate(I->btn[i]);
    }
    if (force || en != I->enabled || pause != I->d_pause) W.dirty = true;
    I->enabled = en;
    I->d_pause = pause;
}

static void mw_build(void *ctx, lv_obj_t *panel, const uint8_t *entry, size_t len, const home_look_t *look)
{
    (void)ctx, (void)entry, (void)len;
    inst_t *I = NULL;
    for (int k = 0; k < INSTANCES && !I; k++)
        if (!s_inst[k].root) I = &s_inst[k];
    if (!I) { /* (cannot happen with Home and dbg.home: two panels at the most) */
        ESP_LOGW(TAG, "widget: more than %d panels at once; this one stays empty", INSTANCES);
        return;
    }
    const media_state_t *s = &W.st;
    memset(I, 0, sizeof *I);
    I->pressed = -1;
    I->look = *look;
    I->serial = ++W.serial;
    I->built_shown = s->shown;
    memcpy(I->built_bg, s->bg, MEDIA_HASH);

    /* the root at the panel's outer top left: LVGL places a child after its parent's border and padding, which differ
     * between Home's panels (padding -1: none) and the dbg.home stub's frame (a 1 px border) */
    I->root = ui_box(panel);
    lv_obj_set_pos(I->root, -lv_obj_get_style_space_left(panel, LV_PART_MAIN),
                   -lv_obj_get_style_space_top(panel, LV_PART_MAIN));
    lv_obj_set_size(I->root, HOME_PANEL_W, s->shown == MEDIA_FORM_TRANSPORT ? PANEL_TRANSPORT_H : PANEL_FULL_H);
    lv_obj_add_event_cb(I->root, root_deleted, LV_EVENT_DELETE, I);

    I->cover = ui_box(I->root);
    lv_obj_set_pos(I->cover, PAD, PAD);
    lv_obj_set_size(I->cover, COVER, COVER);
    lv_obj_set_style_radius(I->cover, ui_radius(UI_RADIUS_CONTROL), 0);
    lv_obj_set_style_clip_corner(I->cover, true, 0);
    lv_obj_add_event_cb(I->cover, cover_draw, LV_EVENT_DRAW_MAIN, I);
    if (s->shown == MEDIA_FORM_FULL) {
        I->cover_img = lv_image_create(I->cover);
        lv_obj_remove_flag(I->cover_img, LV_OBJ_FLAG_CLICKABLE);
        lv_obj_set_pos(I->cover_img, 0, 0);
        lv_obj_set_size(I->cover_img, COVER, COVER);
        lv_image_set_src(I->cover_img, &s_cover_dsc);
    }
    if (s->shown == MEDIA_FORM_TRANSPORT) {
        I->app = label(I, UI_TYPE_TEXT_M, UI_TK_TEXT, IMG(TEXT), HEAD_X, APP_Y, HEAD_W);
        build_buttons(I, BTN_Y_TRANSPORT);
    } else {
        I->title = label(I, UI_TYPE_TEXT_M, UI_TK_TEXT, IMG(TEXT), HEAD_X, TITLE_Y, HEAD_W);
        I->artist = label(I, UI_TYPE_TEXT_S, UI_TK_TEXT_2, IMG(TEXT_2), HEAD_X, ARTIST_Y, HEAD_W);
        I->source = label(I, UI_TYPE_MONO_S, UI_TK_MUTED, IMG(MUTED), HEAD_X, SOURCE_Y, HEAD_W);
        I->elapsed = label(I, UI_TYPE_MONO_S, UI_TK_TEXT_2, IMG(TEXT_2), PAD, ROW_Y, 40);
        I->total = label(I, UI_TYPE_MONO_S, UI_TK_TEXT_2, IMG(TEXT_2), PAD + 376, ROW_Y, 40);
        lv_obj_set_style_text_align(I->total, LV_TEXT_ALIGN_RIGHT, 0);
        I->bar = ui_box(I->root);
        lv_obj_add_event_cb(I->bar, bar_draw, LV_EVENT_DRAW_MAIN, I);
        build_buttons(I, BTN_Y);
    }
    apply(I, true);
    W.diag.builds++;
    W.dirty = true;
    diag_flush();
}

static void mw_refresh(void *ctx, const home_look_t *look)
{
    (void)ctx, (void)look;
    W.diag.refreshes++;
    for (int k = 0; k < INSTANCES; k++) {
        inst_t *I = &s_inst[k];
        if (!I->root) continue;
        /* a new form, or a new background while full: Home rebuilds it (one full repaint); until then nothing moves */
        if (W.st.shown != I->built_shown ||
            (W.st.shown == MEDIA_FORM_FULL && memcmp(W.st.bg, I->built_bg, MEDIA_HASH) != 0))
            continue;
        apply(I, false);
    }
    diag_flush();
}

/* The panel is about to be deleted: its instance ends with it (root_deleted). */
static void mw_release(void *ctx)
{
    (void)ctx;
    W.diag.releases++;
    W.dirty = true;
}

HOME_WIDGET(media, .kind = "media", .height = mw_height, .layout_gen = mw_gen, .background = mw_background,
            .build = mw_build, .refresh = mw_refresh, .release = mw_release);

/* A theme change: the cover's corner radius is a local style (everything else reads the theme when drawn or uses the
 * shared token styles), inside the theme seam's one full repaint; the typeface may have changed: the head lines are
 * fitted again. */
static void media_restyle(const ui_theme_t *t)
{
    (void)t;
    for (int k = 0; k < INSTANCES; k++) {
        inst_t *I = &s_inst[k];
        if (!I->root) continue;
        lv_obj_set_style_radius(I->cover, ui_radius(UI_RADIUS_CONTROL), 0);
        if (I->built_shown == MEDIA_FORM_TRANSPORT) {
            set_head(I->app, I->d_app, sizeof I->d_app, I->d_app, UI_TYPE_TEXT_M, true);
        } else {
            set_head(I->title, I->d_title, sizeof I->d_title, I->d_title, UI_TYPE_TEXT_M, true);
            set_head(I->artist, I->d_artist, sizeof I->d_artist, I->d_artist, UI_TYPE_TEXT_S, true);
            set_head(I->source, I->d_source, sizeof I->d_source, I->d_source, UI_TYPE_MONO_S, true);
        }
    }
    diag_flush();
}
UI_ON_THEME(media_restyle, 1000, media_restyle);
