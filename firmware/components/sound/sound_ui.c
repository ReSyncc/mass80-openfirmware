/*
 * The sound entry point and the sound panel's content (docs/contracts/sound/README.md "The entry point", "The sound
 * panel"; design/components/keyboard/sound-entry.md, sound-panel.md, slider.md, bar.md), plugged into Home's corner
 * seam (home_corner.h, H3): home-fw places the target (392, 10, 72 x 56) and draws the panel's body (16, 132, the
 * widget-panel look) and closes it by its rules; this file draws what is inside both, takes the slider's finger and
 * the taps, and builds dbg.sound's test frame (the entry point and the panel alone on lv_layer_top(), README
 * "Diagnostics and test hooks").
 *
 * Positions. The entry point, relative to the target: the open box 28, 6, 44 x 44 (screen 420, 16; radius.control),
 * the speaker 28 px centred on it (screen 428, 24), the microphone glyph 0, 18, 20 x 20 (screen 392, 28). The panel,
 * relative to its outer top left (screen 16, 132):
 *   head line      16, 29, 336 x 20: "OUTPUT" (type.mono-s) and, 12 after it, the device's name (type.text-s, cut with
 *                  "...") up to the value less 16 (x 352)
 *   value          360, 16, 72 x 36, right-aligned, its right edge at 432 (screen 448): "62%" / "—" in type.num-m,
 *                  "MUTED" in type.mono-s on the label's baseline (y 29). The design's box is 64 ("the width of 100%"
 *                  in the browser's face); the bitmap num-m sets "100%" 66 wide, so the box is 72 -- the name's room
 *                  still ends 16 before the design's 64 px box (x 352), and nothing moves as the value changes
 *   mute button    16, 56, 56 x 56, radius.tile
 *   slider band    84, 56, 348 x 56: the bar at band y 18 (20 high), the thumb drawn 12 x 36 at band y 10; or the line
 *                  THIS OUTPUT HAS NO VOLUME CONTROL at 84, 74 and no target there
 *   rows           each 72 high from y 128 (the microphone) and y 200 (a further row), a 1 px hairline at the top, row
 *                  x 0 = panel x 16: icon tile 0, 16, 40 x 40; title 56, 14 (type.text-m); status 56, 38
 *                  (type.mono-s); the pill's touch box 328, 8, 88 x 56 with the pill drawn right-aligned in it, 40
 *                  high at row y 16, label + 32 wide (MUTE 70, UNMUTE 88)
 *
 * Every part is a box with its own draw callback that reads the theme when it draws (a theme change is the theme
 * seam's one full repaint), so a change invalidates exactly that box: the speaker's box (44 x 44), the microphone
 * glyph (20 x 20), the value box, the mute button, the changed segments and the old and new thumb, the head line on a
 * name change, the microphone row's tile, status and pill. Nothing animates.
 *
 * Instances: one entry point and one panel per kind -- Home's (built through H3) and dbg.sound's frame -- each rooted
 * in a box that ends with its parent (LV_EVENT_DELETE). LVGL task only.
 */
#include <stdio.h>
#include <string.h>
#include "esp_log.h"
#include "home_corner.h"
#include "sound_icons.h"
#include "sound_ui.h"

static const char *TAG = "sound";

/* the entry point, relative to the target */
#define E_BOX_X 28
#define E_BOX_Y 6
#define E_BOX 44
#define E_MIC_X 0
#define E_MIC_Y 18
#define E_MIC 20
/* the panel, relative to its outer top left */
#define P_HEAD_X 16
#define P_HEAD_Y 29
#define P_HEAD_W 336
#define P_VALUE_X 360     /* right edge 432: 72 wide, "100%" in the bitmap num-m is 66 (the design's 64 is CSS's) */
#define P_VALUE_Y 16
#define P_VALUE_W 72
#define P_VALUE_H 36
#define P_MUTE_X 16
#define P_MUTE_Y 56
#define P_MUTE 56
#define P_BAND_X 84
#define P_BAND_Y 56
#define P_BAND_W SOUND_BAND_W
#define P_BAND_H 56
#define BAND_BAR_Y 18
#define BAND_BAR_H 20
#define BAND_THUMB_Y 10
#define THUMB_W 12
#define THUMB_H 36
#define P_NOVOL_Y 74
#define P_ROW_X 16
#define P_ROW1_Y 128
#define P_ROW2_Y 200
#define R_TILE_Y 16
#define R_TILE 40
#define R_TITLE_X 56
#define R_TITLE_Y 14
#define R_TITLE_W 256
#define R_STATUS_Y 38
#define R_PILL_BOX_X 328
#define R_PILL_BOX_W 88
#define R_PILL_BOX_Y 8
#define R_PILL_BOX_H 56
#define R_PILL_H 40

enum { K_HOME = 0, K_DBG, K_COUNT };
static const char *const NOVOL = "THIS OUTPUT HAS NO VOLUME CONTROL";

/* ------------------------------------------------------------------------------------------------ drawing helpers */

lv_color_t sound_paint_color(sound_paint_t p) { return p.opa ? lv_color_hex(p.rgb) : ui_color(p.tk); }
lv_opa_t sound_paint_opa(sound_paint_t p) { return p.opa ? p.opa : LV_OPA_COVER; }
bool sound_solid(void) { return ui_switch(UI_SWITCH_BAR_STYLE) == UI_BAR_STYLE_SOLID; }

lv_area_t sound_at(lv_obj_t *obj, int x, int y, int w, int h)
{
    lv_area_t b;
    lv_obj_get_coords(obj, &b);
    lv_area_t a = {b.x1 + x, b.y1 + y, b.x1 + x + w - 1, b.y1 + y + h - 1};
    return a;
}

void sound_fill(lv_layer_t *layer, const lv_area_t *a, sound_paint_t p, int radius, const sound_paint_t *rim)
{
    lv_draw_rect_dsc_t d;
    lv_draw_rect_dsc_init(&d);
    d.bg_color = sound_paint_color(p);
    d.bg_opa = sound_paint_opa(p);
    d.radius = radius;
    if (rim) {
        d.border_width = UI_SIZE_HAIRLINE;
        d.border_color = sound_paint_color(*rim);
        d.border_opa = sound_paint_opa(*rim);
    }
    lv_draw_rect(layer, &d, a);
}

static lv_image_dsc_t s_glyph_dsc[16]; /* one per compiled glyph: LVGL may key caches by the descriptor's address */

void sound_glyph(lv_layer_t *layer, const char *name, int size, const lv_area_t *box, sound_paint_t p)
{
    const sound_icon_t *g = name ? sound_icon_find(name, size) : NULL;
    if (!g) return;
    lv_image_dsc_t *d = &s_glyph_dsc[(size_t)(g - SOUND_ICONS) % 16];
    if (!d->data) {
        d->header.magic = LV_IMAGE_HEADER_MAGIC;
        d->header.cf = LV_COLOR_FORMAT_A8;
        d->header.w = g->size;
        d->header.h = g->size;
        d->header.stride = g->size;
        d->data_size = (uint32_t)g->size * g->size;
        d->data = g->a8;
    }
    const int s = g->size;
    const int x = box->x1 + (lv_area_get_width(box) - s) / 2, y = box->y1 + (lv_area_get_height(box) - s) / 2;
    lv_area_t a = {x, y, x + s - 1, y + s - 1};
    lv_draw_image_dsc_t img;
    lv_draw_image_dsc_init(&img);
    img.src = d;
    img.recolor = sound_paint_color(p);
    img.recolor_opa = LV_OPA_COVER;
    img.opa = sound_paint_opa(p);
    lv_draw_image(layer, &img, &a);
}

void sound_bar(lv_layer_t *layer, int x, int y, int w, int h, int v, bool has_value, sound_paint_t lit,
               sound_paint_t track)
{
    if (sound_solid()) {
        int r = ui_radius(UI_RADIUS_BADGE);
        if (r > h / 2) r = h / 2;
        lv_area_t t = {x, y, x + w - 1, y + h - 1};
        sound_fill(layer, &t, track, r, NULL);
        const int f = has_value ? sound_bar_fill(v, w, h) : 0;
        if (f > 0) {
            lv_area_t a = {x, y, x + f - 1, y + h - 1};
            sound_fill(layer, &a, lit, r, NULL);
        }
        return;
    }
    const int n = has_value ? sound_bar_lit(v, SOUND_SEGMENTS) : 0;
    for (int k = 0; k < SOUND_SEGMENTS; k++) {
        int x0, x1;
        sound_bar_segment(k, SOUND_SEGMENTS, w, &x0, &x1);
        lv_area_t s = {x + x0, y, x + x1 - 1, y + h - 1};
        sound_fill(layer, &s, k < n ? lit : track, 0, NULL);
    }
}

void sound_thumb(lv_layer_t *layer, int cx, int y, sound_paint_t bar, sound_paint_t ring)
{
    const int r = ui_radius(UI_RADIUS_BADGE);
    lv_area_t o = {cx - THUMB_W / 2, y, cx + THUMB_W / 2 - 1, y + THUMB_H - 1};
    sound_fill(layer, &o, ring, r, NULL);
    lv_area_t i = {o.x1 + UI_SIZE_RING, o.y1 + UI_SIZE_RING, o.x2 - UI_SIZE_RING, o.y2 - UI_SIZE_RING};
    sound_fill(layer, &i, bar, r, NULL);
}

void sound_text(lv_layer_t *layer, const char *text, ui_type_t role, sound_paint_t p, int x, int y, int w,
                lv_text_align_t align)
{
    if (!text || !text[0]) return;
    lv_draw_label_dsc_t d;
    lv_draw_label_dsc_init(&d);
    d.font = ui_font(role);
    d.letter_space = ui_type_info(role)->tracking;
    d.color = sound_paint_color(p);
    d.opa = sound_paint_opa(p);
    d.align = align;
    d.text = text;
    d.text_local = 1; /* (copied: the draw may run after this returns) */
    lv_area_t a = {x, y, x + w - 1, y + ui_type_info(role)->line - 1};
    lv_draw_label(layer, &d, &a);
}

int sound_text_w(const char *text, ui_type_t role)
{
    return (int)lv_text_get_width(text, (uint32_t)strlen(text), ui_font(role), ui_type_info(role)->tracking);
}

/* text in one line of w px in the role's face: as it is, or cut at a character boundary with "..." so that the whole
 * fits (the output name: sound-panel.md "cut with ...") */
static void fit(ui_type_t role, const char *text, int w, char *out, size_t n)
{
    const lv_font_t *f = ui_font(role);
    const int tr = ui_type_info(role)->tracking;
    const size_t len = strlen(text);
    if (len >= n - 4 || (int)lv_text_get_width(text, (uint32_t)len, f, tr) <= w) {
        snprintf(out, n, "%s", text);
        return;
    }
    uint16_t cut[SOUND_NAME_MAX + 2];
    int m = 0;
    for (size_t i = 0; i <= len && m < (int)(sizeof cut / sizeof cut[0]); i++)
        if (i == len || ((uint8_t)text[i] & 0xC0) != 0x80) cut[m++] = (uint16_t)i;
    char buf[SOUND_NAME_MAX + 8];
    int lo = 0, hi = m - 1;
    while (lo < hi) {
        const int mid = (lo + hi + 1) / 2;
        memcpy(buf, text, cut[mid]);
        memcpy(buf + cut[mid], "...", 4);
        if ((int)lv_text_get_width(buf, cut[mid] + 3u, f, tr) <= w) lo = mid;
        else hi = mid - 1;
    }
    snprintf(out, n, "%.*s...", (int)cut[lo], text);
}

/* the design's colour of a role, without and on an image */
static sound_paint_t ink(sound_ink_t k, bool img)
{
    switch (k) {
    case SOUND_INK_TEXT: return img ? SOUND_IMG(TEXT) : SOUND_TK(UI_TK_TEXT);
    case SOUND_INK_TEXT_2: return img ? SOUND_IMG(TEXT_2) : SOUND_TK(UI_TK_TEXT_2);
    case SOUND_INK_WARN: return img ? SOUND_IMG(HUE_ORANGE) : SOUND_TK(UI_TK_WARN);
    default: return img ? SOUND_IMG(MUTED) : SOUND_TK(UI_TK_MUTED);
    }
}

/* a neutral control: color.surface-2 with a color.line rim, or image.control with no rim */
static void control_fill(lv_layer_t *layer, const lv_area_t *a, bool img, int r)
{
    const sound_paint_t line = SOUND_TK(UI_TK_LINE);
    if (img) sound_fill(layer, a, SOUND_IMG(CONTROL), r, NULL);
    else sound_fill(layer, a, SOUND_TK(UI_TK_SURFACE_2), r, &line);
}

static lv_obj_t *part(lv_obj_t *parent, int x, int y, int w, int h, lv_event_cb_t draw, void *user)
{
    lv_obj_t *o = ui_box(parent);
    lv_obj_set_pos(o, x, y);
    lv_obj_set_size(o, w, h);
    if (draw) lv_obj_add_event_cb(o, draw, LV_EVENT_DRAW_MAIN, user);
    return o;
}

static void set_hidden(lv_obj_t *o, bool hidden)
{
    if (!o || hidden == lv_obj_has_flag(o, LV_OBJ_FLAG_HIDDEN)) return;
    if (hidden) lv_obj_add_flag(o, LV_OBJ_FLAG_HIDDEN);
    else lv_obj_remove_flag(o, LV_OBJ_FLAG_HIDDEN);
}

static void set_clickable(lv_obj_t *o, bool on)
{
    if (!o || on == lv_obj_has_flag(o, LV_OBJ_FLAG_CLICKABLE)) return;
    if (on) lv_obj_add_flag(o, LV_OBJ_FLAG_CLICKABLE);
    else lv_obj_remove_flag(o, LV_OBJ_FLAG_CLICKABLE);
}

static void button_flags(lv_obj_t *o)
{
    lv_obj_remove_flag(o, LV_OBJ_FLAG_PRESS_LOCK); /* up inside only: sliding off is a press lost */
    lv_obj_remove_flag(o, LV_OBJ_FLAG_SCROLL_ON_FOCUS);
    lv_obj_remove_flag(o, LV_OBJ_FLAG_CLICK_FOCUSABLE);
    lv_obj_remove_flag(o, LV_OBJ_FLAG_SCROLL_CHAIN);
}

static bool str_eq(const char *a, const char *b) { return a == b || (a && b && strcmp(a, b) == 0); }

/* ------------------------------------------------------------------------------------------------ the view */

static sound_view_t s_view;

static void view_take(void) { sound_core_view(&s_view); }

static bool view_on(void) { return s_view.applied && s_view.st.on; }

/* ------------------------------------------------------------------------------------------------ the entry point */

typedef struct {
    lv_obj_t *target, *root, *box, *mic;
    home_look_t look;
    bool open, pressed;
    bool visible;
    const char *speaker, *mic_glyph;
    sound_ink_t speaker_ink, mic_ink;
} entry_t;

static entry_t s_entry[K_COUNT];

static void entry_box_draw(lv_event_t *e)
{
    const entry_t *E = lv_event_get_user_data(e);
    if (!E->root) return;
    lv_layer_t *layer = lv_event_get_layer(e);
    lv_area_t a;
    lv_obj_get_coords(lv_event_get_current_target(e), &a);
    const bool img = E->look.on_image;
    const int r = ui_radius(UI_RADIUS_CONTROL);
    if (E->pressed) sound_fill(layer, &a, img ? SOUND_IMG(TRACK) : SOUND_TK(UI_TK_RAISE), r, NULL);
    else if (E->open) sound_fill(layer, &a, img ? SOUND_IMG(CONTROL) : SOUND_TK(UI_TK_SURFACE_2), r, NULL);
    sound_paint_t p;
    if (E->pressed) p = img ? SOUND_IMG(TEXT) : SOUND_TK(UI_TK_TEXT);                  /* the speaker turns to text */
    else if (E->speaker_ink == SOUND_INK_MUTED) p = img ? SOUND_IMG(MUTED) : SOUND_TK(UI_TK_MUTED);
    else p = img ? SOUND_IMG(TEXT) : SOUND_TK(UI_TK_TEXT_2);                           /* volu: text-2, image.text */
    sound_glyph(layer, E->speaker, 28, &a, p);
}

static void entry_mic_draw(lv_event_t *e)
{
    const entry_t *E = lv_event_get_user_data(e);
    if (!E->root || !E->mic_glyph) return;
    lv_area_t a;
    lv_obj_get_coords(lv_event_get_current_target(e), &a);
    sound_glyph(lv_event_get_layer(e), E->mic_glyph, 20, &a, ink(E->mic_ink, E->look.on_image));
}

/* LV_STATE_PRESSED on the target: the pressed fill covers only the box (D-S5) */
static void entry_press(lv_event_t *e)
{
    entry_t *E = lv_event_get_user_data(e);
    if (!E->root) return;
    const bool pressed = lv_event_get_code(e) == LV_EVENT_PRESSED;
    if (pressed == E->pressed) return;
    E->pressed = pressed;
    lv_obj_invalidate(E->box);
}

static void entry_root_deleted(lv_event_t *e)
{
    entry_t *E = lv_event_get_user_data(e);
    if (E->root == lv_event_get_target(e)) memset(E, 0, sizeof *E);
}

/* Bring the entry point to the view (force: just built). */
static void entry_apply(entry_t *E, bool open, bool force)
{
    if (!E->root) return;
    sound_look_t L;
    sound_view_look(&s_view, &L);
    E->visible = L.visible;
    if (force || open != E->open || !str_eq(L.speaker, E->speaker) || L.speaker_ink != E->speaker_ink) {
        E->open = open;
        E->speaker = L.speaker;
        E->speaker_ink = L.speaker_ink;
        if (!force) lv_obj_invalidate(E->box);
    }
    if (force || !str_eq(L.mic, E->mic_glyph) || L.mic_ink != E->mic_ink) {
        E->mic_glyph = L.mic;
        E->mic_ink = L.mic_ink;
        if (!force) lv_obj_invalidate(E->mic);
    }
}

static void entry_build(int kind, lv_obj_t *target, const home_look_t *look, bool open)
{
    entry_t *E = &s_entry[kind];
    if (E->root) ESP_LOGW(TAG, "entry point built twice (kind %d)", kind);
    memset(E, 0, sizeof *E);
    E->look = *look;
    E->target = target;
    E->root = ui_box(target); /* not clickable: the presses are the target's */
    lv_obj_set_pos(E->root, -lv_obj_get_style_space_left(target, LV_PART_MAIN),
                   -lv_obj_get_style_space_top(target, LV_PART_MAIN));
    lv_obj_set_size(E->root, HOME_CORNER_W, HOME_CORNER_H);
    lv_obj_add_event_cb(E->root, entry_root_deleted, LV_EVENT_DELETE, E);
    E->box = part(E->root, E_BOX_X, E_BOX_Y, E_BOX, E_BOX, entry_box_draw, E);
    E->mic = part(E->root, E_MIC_X, E_MIC_Y, E_MIC, E_MIC, entry_mic_draw, E);
    lv_obj_add_event_cb(target, entry_press, LV_EVENT_PRESSED, E);
    lv_obj_add_event_cb(target, entry_press, LV_EVENT_RELEASED, E);
    lv_obj_add_event_cb(target, entry_press, LV_EVENT_PRESS_LOST, E);
    E->pressed = lv_obj_has_state(target, LV_STATE_PRESSED);
    view_take();
    entry_apply(E, open, true);
}

/* ------------------------------------------------------------------------------------------------ the panel */

typedef struct {
    lv_obj_t *root, *head, *value, *mute, *band, *novol, *hair1, *tile, *title, *status, *pill, *hair2, *rowbox;
    home_look_t look;
    int kind;
    uint32_t session;
    sound_row_t *row;
    bool row_built;
    bool mute_pressed, pill_pressed;
    int finger;                         /* the finger's last value on the band, -1 none */
    bool closing;
    /* as drawn */
    bool has_name;
    char name_src[SOUND_NAME_MAX + 1], name_fit[SOUND_NAME_MAX + 8];
    char value_text[8];
    bool value_mono;
    sound_ink_t value_ink;
    bool slider, lit_off, solid;
    int level, lit, fill, thumb;
    bool mute_enabled;
    const char *mute_glyph;
    const char *mic_glyph, *mic_title, *mic_status, *mic_button;
    sound_ink_t mic_glyph_ink, mic_status_ink;
} panel_t;

static panel_t s_panel[K_COUNT];
static sound_row_t *s_pending_row;     /* Home's panel: the row chosen by panel_height(), built by panel_build() */

static void panel_apply(panel_t *P, bool force);
static void request_close(int kind);

static void head_draw(lv_event_t *e)
{
    const panel_t *P = lv_event_get_user_data(e);
    if (!P->root) return;
    lv_layer_t *layer = lv_event_get_layer(e);
    lv_area_t a;
    lv_obj_get_coords(lv_event_get_current_target(e), &a);
    const bool img = P->look.on_image;
    sound_text(layer, "OUTPUT", UI_TYPE_MONO_S, ink(SOUND_INK_MUTED, img), a.x1, a.y1, P_HEAD_W, LV_TEXT_ALIGN_LEFT);
    if (!P->has_name) return;
    const int x = sound_text_w("OUTPUT", UI_TYPE_MONO_S) + 12;
    sound_text(layer, P->name_fit, UI_TYPE_TEXT_S, ink(SOUND_INK_TEXT_2, img), a.x1 + x, a.y1, P_HEAD_W - x,
               LV_TEXT_ALIGN_LEFT);
}

static void value_draw(lv_event_t *e)
{
    const panel_t *P = lv_event_get_user_data(e);
    if (!P->root) return;
    lv_area_t a;
    lv_obj_get_coords(lv_event_get_current_target(e), &a);
    const sound_paint_t p = ink(P->value_ink, P->look.on_image);
    if (P->value_mono) /* "MUTED" on the label's baseline */
        sound_text(lv_event_get_layer(e), P->value_text, UI_TYPE_MONO_S, p, a.x1, a.y1 + (P_HEAD_Y - P_VALUE_Y),
                   P_VALUE_W, LV_TEXT_ALIGN_RIGHT);
    else
        sound_text(lv_event_get_layer(e), P->value_text, UI_TYPE_NUM_M, p, a.x1, a.y1, P_VALUE_W, LV_TEXT_ALIGN_RIGHT);
}

static void mute_draw(lv_event_t *e)
{
    const panel_t *P = lv_event_get_user_data(e);
    if (!P->root) return;
    lv_layer_t *layer = lv_event_get_layer(e);
    lv_area_t a;
    lv_obj_get_coords(lv_event_get_current_target(e), &a);
    const bool img = P->look.on_image;
    const int r = ui_radius(UI_RADIUS_TILE);
    if (!P->mute_enabled) { /* mute not supported: the same fill, the glyph in off (image.track), no target */
        control_fill(layer, &a, img, r);
        sound_glyph(layer, P->mute_glyph, 28, &a, img ? SOUND_IMG(TRACK) : SOUND_TK(UI_TK_OFF));
    } else if (P->mute_pressed) {
        sound_fill(layer, &a, img ? SOUND_IMG(TRACK) : SOUND_TK(UI_TK_RAISE), r, NULL);
        sound_glyph(layer, P->mute_glyph, 28, &a, img ? SOUND_IMG(TEXT) : SOUND_TK(UI_TK_TEXT));
    } else {
        control_fill(layer, &a, img, r);
        sound_glyph(layer, P->mute_glyph, 28, &a, img ? SOUND_IMG(TEXT) : SOUND_TK(UI_TK_TEXT));
    }
}

static void band_draw(lv_event_t *e)
{
    const panel_t *P = lv_event_get_user_data(e);
    if (!P->root || !P->slider) return;
    lv_layer_t *layer = lv_event_get_layer(e);
    lv_area_t a;
    lv_obj_get_coords(lv_event_get_current_target(e), &a);
    const bool img = P->look.on_image;
    const sound_paint_t lit = P->lit_off ? (img ? SOUND_IMG(MUTED) : SOUND_TK(UI_TK_OFF)) : SOUND_TK(UI_TK_ACCENT);
    sound_bar(layer, a.x1, a.y1 + BAND_BAR_Y, P_BAND_W, BAND_BAR_H, P->level, true, lit,
              img ? SOUND_IMG(TRACK) : SOUND_TK(UI_TK_TRACK));
    sound_thumb(layer, a.x1 + P->thumb, a.y1 + BAND_THUMB_Y, img ? SOUND_IMG(TEXT) : SOUND_TK(UI_TK_TEXT),
                img ? SOUND_IMG(PANEL) : SOUND_TK(UI_TK_SURFACE));
}

static void novol_draw(lv_event_t *e)
{
    const panel_t *P = lv_event_get_user_data(e);
    if (!P->root) return;
    lv_area_t a;
    lv_obj_get_coords(lv_event_get_current_target(e), &a);
    sound_text(lv_event_get_layer(e), NOVOL, UI_TYPE_MONO_S, ink(SOUND_INK_MUTED, P->look.on_image), a.x1, a.y1,
               P_BAND_W, LV_TEXT_ALIGN_LEFT);
}

static void hair_draw(lv_event_t *e)
{
    const panel_t *P = lv_event_get_user_data(e);
    if (!P->root) return;
    lv_area_t a;
    lv_obj_get_coords(lv_event_get_current_target(e), &a);
    sound_fill(lv_event_get_layer(e), &a, P->look.on_image ? SOUND_IMG(LINE) : SOUND_TK(UI_TK_LINE), 0, NULL);
}

static void tile_draw(lv_event_t *e)
{
    const panel_t *P = lv_event_get_user_data(e);
    if (!P->root) return;
    lv_layer_t *layer = lv_event_get_layer(e);
    lv_area_t a;
    lv_obj_get_coords(lv_event_get_current_target(e), &a);
    control_fill(layer, &a, P->look.on_image, ui_radius(UI_RADIUS_CONTROL));
    sound_glyph(layer, P->mic_glyph, 20, &a, ink(P->mic_glyph_ink, P->look.on_image));
}

static void title_draw(lv_event_t *e)
{
    const panel_t *P = lv_event_get_user_data(e);
    if (!P->root) return;
    lv_area_t a;
    lv_obj_get_coords(lv_event_get_current_target(e), &a);
    sound_text(lv_event_get_layer(e), P->mic_title, UI_TYPE_TEXT_M, ink(SOUND_INK_TEXT, P->look.on_image), a.x1, a.y1,
               R_TITLE_W, LV_TEXT_ALIGN_LEFT);
}

static void status_draw(lv_event_t *e)
{
    const panel_t *P = lv_event_get_user_data(e);
    if (!P->root || !P->mic_status) return;
    lv_area_t a;
    lv_obj_get_coords(lv_event_get_current_target(e), &a);
    sound_text(lv_event_get_layer(e), P->mic_status, UI_TYPE_MONO_S, ink(P->mic_status_ink, P->look.on_image), a.x1,
               a.y1, R_TITLE_W, LV_TEXT_ALIGN_LEFT);
}

/* label + 32 (sound-panel.md "Pill widths: MUTE 70 px, UNMUTE 88 px": the design measures type.mono-s at its CSS
 * advance, about 1 px a character wider than the bitmap font, so its widths are taken as they are) */
static int pill_w(const char *label)
{
    if (!label) return 0;
    if (strcmp(label, "MUTE") == 0) return 70;
    if (strcmp(label, "UNMUTE") == 0) return 88;
    return sound_text_w(label, UI_TYPE_MONO_S) + 32;
}

static void pill_draw(lv_event_t *e)
{
    const panel_t *P = lv_event_get_user_data(e);
    if (!P->root || !P->mic_button) return;
    lv_layer_t *layer = lv_event_get_layer(e);
    lv_area_t box;
    lv_obj_get_coords(lv_event_get_current_target(e), &box);
    const bool img = P->look.on_image;
    int w = pill_w(P->mic_button);
    if (w > R_PILL_BOX_W) w = R_PILL_BOX_W;
    const int y0 = box.y1 + (R_PILL_BOX_H - R_PILL_H) / 2;
    lv_area_t a = {box.x2 - w + 1, y0, box.x2, y0 + R_PILL_H - 1};
    const int r = ui_radius(UI_RADIUS_CONTROL);
    if (P->pill_pressed) sound_fill(layer, &a, img ? SOUND_IMG(TRACK) : SOUND_TK(UI_TK_RAISE), r, NULL);
    else control_fill(layer, &a, img, r);
    sound_text(layer, P->mic_button, UI_TYPE_MONO_S, img ? SOUND_IMG(TEXT) : SOUND_TK(UI_TK_TEXT), a.x1,
               a.y1 + (R_PILL_H - UI_TYPE_LINE_MONO_S) / 2, w, LV_TEXT_ALIGN_CENTER);
}

/* ---- touches ---- */

static void band_value(panel_t *P, int *v)
{
    lv_point_t p;
    lv_indev_get_point(lv_indev_active(), &p);
    lv_area_t a;
    lv_obj_get_coords(P->band, &a);
    *v = sound_slider_value(p.x - a.x1, P_BAND_W);
}

/* The finger on the band: down moves the thumb at once, a drag follows it, the requests leave on the link tick. */
static void band_event(lv_event_t *e)
{
    panel_t *P = lv_event_get_user_data(e);
    if (!P->root || !P->slider) return;
    int v;
    switch (lv_event_get_code(e)) {
    case LV_EVENT_PRESSED:
        band_value(P, &v);
        P->finger = v;
        sound_core_down(v);
        break;
    case LV_EVENT_PRESSING:
        band_value(P, &v);
        if (v == P->finger) return;
        P->finger = v;
        sound_core_move(v);
        break;
    case LV_EVENT_RELEASED:
    case LV_EVENT_PRESS_LOST:
        P->finger = -1;
        sound_core_up();
        break;
    default: return;
    }
    view_take();
    panel_apply(P, false);
}

static void mute_event(lv_event_t *e)
{
    panel_t *P = lv_event_get_user_data(e);
    if (!P->root) return;
    switch (lv_event_get_code(e)) {
    case LV_EVENT_PRESSED:
        if (!P->mute_enabled) return;
        P->mute_pressed = true;
        lv_obj_invalidate(P->mute);
        break;
    case LV_EVENT_RELEASED:
    case LV_EVENT_PRESS_LOST:
        if (!P->mute_pressed) return;
        P->mute_pressed = false;
        lv_obj_invalidate(P->mute);
        break;
    case LV_EVENT_CLICKED: /* the opposite of what the computer reports; nothing changes before its answer */
        if (P->mute_enabled) sound_core_tap(SOUND_CTL_MUTED);
        break;
    default: break;
    }
}

static void pill_event(lv_event_t *e)
{
    panel_t *P = lv_event_get_user_data(e);
    if (!P->root) return;
    switch (lv_event_get_code(e)) {
    case LV_EVENT_PRESSED:
        if (!P->mic_button) return;
        P->pill_pressed = true;
        lv_obj_invalidate(P->pill);
        break;
    case LV_EVENT_RELEASED:
    case LV_EVENT_PRESS_LOST:
        if (!P->pill_pressed) return;
        P->pill_pressed = false;
        lv_obj_invalidate(P->pill);
        break;
    case LV_EVENT_CLICKED:
        if (P->mic_button) sound_core_tap(SOUND_CTL_MIC_MUTED);
        break;
    default: break;
    }
}

static void panel_root_deleted(lv_event_t *e)
{
    panel_t *P = lv_event_get_user_data(e);
    if (P->root != lv_event_get_target(e)) return;
    if (P->row_built && P->row && P->row->release) P->row->release(P->row->ctx);
    memset(P, 0, sizeof *P);
    sound_ui_diag_flush();
}

/* ---- applying the view ---- */

/* The band's changed parts: the segments (solid: the span) between the old and the new level, the old and new thumb. */
static void band_invalidate(panel_t *P, int lit, int fill, int thumb)
{
    lv_area_t b;
    lv_obj_get_coords(P->band, &b);
    if (P->solid && fill != P->fill) {
        const int lo0 = (fill < P->fill ? fill : P->fill) - BAND_BAR_H;
        const int hi0 = (fill < P->fill ? P->fill : fill) + BAND_BAR_H;
        const int lo = lo0 < 0 ? 0 : lo0, hi = hi0 > P_BAND_W ? P_BAND_W : hi0;
        lv_area_t r = {b.x1 + lo, b.y1 + BAND_BAR_Y, b.x1 + hi - 1, b.y1 + BAND_BAR_Y + BAND_BAR_H - 1};
        lv_obj_invalidate_area(P->band, &r);
    } else if (!P->solid && lit != P->lit) {
        int x0, x1, y0, y1;
        sound_bar_segment(lit < P->lit ? lit : P->lit, SOUND_SEGMENTS, P_BAND_W, &x0, &y0);
        sound_bar_segment((lit < P->lit ? P->lit : lit) - 1, SOUND_SEGMENTS, P_BAND_W, &y1, &x1);
        lv_area_t r = {b.x1 + x0, b.y1 + BAND_BAR_Y, b.x1 + x1 - 1, b.y1 + BAND_BAR_Y + BAND_BAR_H - 1};
        lv_obj_invalidate_area(P->band, &r);
    }
    if (thumb != P->thumb) {
        for (int k = 0; k < 2; k++) {
            const int cx = k ? thumb : P->thumb;
            lv_area_t r = {b.x1 + cx - THUMB_W / 2, b.y1 + BAND_THUMB_Y, b.x1 + cx + THUMB_W / 2 - 1,
                           b.y1 + BAND_THUMB_Y + THUMB_H - 1};
            lv_obj_invalidate_area(P->band, &r);
        }
    }
}

static void panel_apply(panel_t *P, bool force)
{
    if (!P->root) return;
    if (P->session != s_view.session || !view_on()) { /* a HELLO, the link lost, sound off: the panel closes */
        request_close(P->kind);
        return;
    }
    sound_look_t L;
    sound_view_look(&s_view, &L);
    /* head line */
    const bool has_name = L.name != NULL;
    if (force || has_name != P->has_name || (has_name && strcmp(L.name, P->name_src) != 0)) {
        P->has_name = has_name;
        snprintf(P->name_src, sizeof P->name_src, "%s", has_name ? L.name : "");
        const int x = sound_text_w("OUTPUT", UI_TYPE_MONO_S) + 12;
        fit(UI_TYPE_TEXT_S, P->name_src, P_HEAD_W - x, P->name_fit, sizeof P->name_fit);
        if (!force) lv_obj_invalidate(P->head);
    }
    /* value */
    if (force || strcmp(L.value, P->value_text) != 0 || L.value_mono != P->value_mono || L.value_ink != P->value_ink) {
        snprintf(P->value_text, sizeof P->value_text, "%s", L.value);
        P->value_mono = L.value_mono;
        P->value_ink = L.value_ink;
        if (!force) lv_obj_invalidate(P->value);
    }
    /* mute button */
    if (force || L.mute_enabled != P->mute_enabled || !str_eq(L.mute_glyph, P->mute_glyph)) {
        P->mute_enabled = L.mute_enabled;
        P->mute_glyph = L.mute_glyph;
        set_clickable(P->mute, L.mute_enabled);
        if (!L.mute_enabled) P->mute_pressed = false;
        if (!force) lv_obj_invalidate(P->mute);
    }
    /* the slider band or the no-volume line */
    const bool solid = sound_solid();
    const int lit = sound_bar_lit(L.level, SOUND_SEGMENTS), fill = sound_bar_fill(L.level, P_BAND_W, BAND_BAR_H);
    const int thumb = sound_thumb_x(L.level, P_BAND_W, solid);
    if (force || L.slider != P->slider || L.lit_off != P->lit_off || solid != P->solid) {
        P->slider = L.slider;
        P->lit_off = L.lit_off;
        P->solid = solid;
        set_hidden(P->band, !L.slider);
        set_clickable(P->band, L.slider);
        set_hidden(P->novol, L.slider);
        if (!force) lv_obj_invalidate(P->band);
    } else if (L.slider) {
        band_invalidate(P, lit, fill, thumb);
    }
    P->level = L.level;
    P->lit = lit;
    P->fill = fill;
    P->thumb = thumb;
    /* the microphone row */
    if (force || !str_eq(L.mic_glyph, P->mic_glyph) || L.mic_glyph_ink != P->mic_glyph_ink) {
        P->mic_glyph = L.mic_glyph;
        P->mic_glyph_ink = L.mic_glyph_ink;
        if (!force) lv_obj_invalidate(P->tile);
    }
    if (force || !str_eq(L.mic_title, P->mic_title)) {
        P->mic_title = L.mic_title;
        if (!force) lv_obj_invalidate(P->title);
    }
    if (force || !str_eq(L.mic_status, P->mic_status) || L.mic_status_ink != P->mic_status_ink) {
        P->mic_status = L.mic_status;
        P->mic_status_ink = L.mic_status_ink;
        if (!force) lv_obj_invalidate(P->status);
    }
    if (force || !str_eq(L.mic_button, P->mic_button)) {
        P->mic_button = L.mic_button;
        set_clickable(P->pill, L.mic_button != NULL);
        if (!L.mic_button) P->pill_pressed = false;
        if (!force) lv_obj_invalidate(P->pill);
    }
    /* the further row */
    if (P->row_built && P->row->refresh) P->row->refresh(P->row->ctx, &P->look);
}

/* The first offering row in (order, id) order (decision S18), when the panel opens. */
static sound_row_t *pick_row(void)
{
    for (sound_row_t *r = sound_rows_head(); r; r = r->next)
        if (r->shown && r->shown(r->ctx)) return r;
    return NULL;
}

static void panel_build(int kind, lv_obj_t *body, const home_look_t *look, sound_row_t *row)
{
    panel_t *P = &s_panel[kind];
    if (P->root) ESP_LOGW(TAG, "panel built twice (kind %d)", kind);
    memset(P, 0, sizeof *P);
    view_take();
    P->kind = kind;
    P->look = *look;
    P->session = s_view.session;
    P->finger = -1;
    P->row = row;
    /* the root at the body's outer top left: LVGL places a child after its parent's border and padding, which differ
     * between Home's panel (padding -1: none) and dbg.sound's body */
    P->root = ui_box(body);
    lv_obj_set_pos(P->root, -lv_obj_get_style_space_left(body, LV_PART_MAIN),
                   -lv_obj_get_style_space_top(body, LV_PART_MAIN));
    lv_obj_set_size(P->root, HOME_PANEL_W, row ? SOUND_PANEL_ROWS_H : SOUND_PANEL_H);
    lv_obj_add_event_cb(P->root, panel_root_deleted, LV_EVENT_DELETE, P);
    P->head = part(P->root, P_HEAD_X, P_HEAD_Y, P_HEAD_W, UI_TYPE_LINE_MONO_S, head_draw, P);
    P->value = part(P->root, P_VALUE_X, P_VALUE_Y, P_VALUE_W, P_VALUE_H, value_draw, P);
    P->mute = part(P->root, P_MUTE_X, P_MUTE_Y, P_MUTE, P_MUTE, mute_draw, P);
    button_flags(P->mute);
    lv_obj_add_event_cb(P->mute, mute_event, LV_EVENT_ALL, P);
    P->band = part(P->root, P_BAND_X, P_BAND_Y, P_BAND_W, P_BAND_H, band_draw, P);
    lv_obj_remove_flag(P->band, LV_OBJ_FLAG_SCROLL_CHAIN); /* a drag on it never moves anything else */
    lv_obj_remove_flag(P->band, LV_OBJ_FLAG_SCROLL_ON_FOCUS);
    lv_obj_remove_flag(P->band, LV_OBJ_FLAG_CLICK_FOCUSABLE);
    lv_obj_add_event_cb(P->band, band_event, LV_EVENT_ALL, P);
    P->novol = part(P->root, P_BAND_X, P_NOVOL_Y, P_BAND_W, UI_TYPE_LINE_MONO_S, novol_draw, P);
    P->hair1 = part(P->root, P_ROW_X, P_ROW1_Y, SOUND_ROW_W, UI_SIZE_HAIRLINE, hair_draw, P);
    P->tile = part(P->root, P_ROW_X, P_ROW1_Y + R_TILE_Y, R_TILE, R_TILE, tile_draw, P);
    P->title = part(P->root, P_ROW_X + R_TITLE_X, P_ROW1_Y + R_TITLE_Y, R_TITLE_W, UI_TYPE_LINE_TEXT_M, title_draw, P);
    P->status =
        part(P->root, P_ROW_X + R_TITLE_X, P_ROW1_Y + R_STATUS_Y, R_TITLE_W, UI_TYPE_LINE_MONO_S, status_draw, P);
    P->pill = part(P->root, P_ROW_X + R_PILL_BOX_X, P_ROW1_Y + R_PILL_BOX_Y, R_PILL_BOX_W, R_PILL_BOX_H, pill_draw, P);
    button_flags(P->pill);
    lv_obj_add_event_cb(P->pill, pill_event, LV_EVENT_ALL, P);
    if (row) {
        P->hair2 = part(P->root, P_ROW_X, P_ROW2_Y, SOUND_ROW_W, UI_SIZE_HAIRLINE, hair_draw, P);
        P->rowbox = part(P->root, P_ROW_X, P_ROW2_Y, SOUND_ROW_W, SOUND_ROW_H, NULL, NULL);
        if (row->build) row->build(row->ctx, P->rowbox, look);
        P->row_built = true;
    }
    panel_apply(P, true);
    sound_ui_diag_flush();
}

/* ------------------------------------------------------------------------------------------------ Home (H3) */

static bool se_visible(void *ctx)
{
    (void)ctx;
    view_take();
    return view_on();
}

static void se_build(void *ctx, lv_obj_t *target, const home_look_t *look)
{
    (void)ctx;
    entry_build(K_HOME, target, look, home_corner_panel_open());
}

static void se_refresh(void *ctx, const home_look_t *look, bool panel_open)
{
    (void)ctx, (void)look;
    view_take();
    entry_apply(&s_entry[K_HOME], panel_open, false);
}

static int sp_height(void *ctx)
{
    (void)ctx;
    s_pending_row = pick_row();
    return s_pending_row ? SOUND_PANEL_ROWS_H : SOUND_PANEL_H;
}

static void sp_build(void *ctx, lv_obj_t *panel, const home_look_t *look)
{
    (void)ctx;
    panel_build(K_HOME, panel, look, s_pending_row);
    s_pending_row = NULL;
}

static void sp_refresh(void *ctx, const home_look_t *look)
{
    (void)ctx, (void)look;
    view_take();
    panel_apply(&s_panel[K_HOME], false);
}

static void sp_release(void *ctx)
{
    (void)ctx;
    sound_ui_diag_flush();
}

HOME_CORNER(sound_entry, .visible = se_visible, .build = se_build, .refresh = se_refresh, .panel_height = sp_height,
            .panel_build = sp_build, .panel_refresh = sp_refresh, .panel_release = sp_release,
            .panel_close_ms = UI_MOTION_SOUND_CLOSE_MS);

/* ------------------------------------------------------------------------------------------------ dbg.sound's frame */

static struct {
    lv_obj_t *frame, *target, *body;
    lv_timer_t *timer;
    bool entry, panel, on_image;
} D;
static volatile bool s_dbg_panel_open;

static void dbg_body_remove(void)
{
    if (!D.body) return;
    lv_obj_delete(D.body);
    D.body = NULL;
    D.panel = false;
    s_dbg_panel_open = false;
    sound_ui_diag_flush();
}

/* the widget-panel look (home's widget-panel.md): color.surface + color.line, or image.panel + image.line;
 * radius.frame; the rim drawn inside the edge, no padding */
static void dbg_body_build(void)
{
    if (D.body || !D.frame) return;
    sound_row_t *row = pick_row();
    lv_obj_t *b = ui_box(D.frame);
    lv_obj_set_pos(b, UI_SIZE_MARGIN, HOME_CORNER_PANEL_Y);
    lv_obj_set_size(b, HOME_PANEL_W, row ? SOUND_PANEL_ROWS_H : SOUND_PANEL_H);
    lv_obj_set_style_radius(b, ui_radius(UI_RADIUS_FRAME), 0);
    lv_obj_set_style_border_width(b, UI_SIZE_HAIRLINE, 0);
    lv_obj_set_style_pad_all(b, -UI_SIZE_HAIRLINE, 0);
    if (D.on_image) {
        lv_obj_set_style_bg_color(b, lv_color_hex(UI_IMAGE_PANEL_RGB888), 0);
        lv_obj_set_style_bg_opa(b, UI_IMAGE_PANEL_OPA, 0);
        lv_obj_set_style_border_color(b, lv_color_hex(UI_IMAGE_LINE_RGB888), 0);
        lv_obj_set_style_border_opa(b, UI_IMAGE_LINE_OPA, 0);
    } else {
        lv_obj_add_style(b, ui_style_bg(UI_TK_SURFACE), 0);
        lv_obj_add_style(b, ui_style_border(UI_TK_LINE), 0);
    }
    lv_obj_add_flag(b, LV_OBJ_FLAG_CLICKABLE);
    lv_obj_remove_flag(b, LV_OBJ_FLAG_SCROLL_CHAIN);
    D.body = b;
    D.panel = true;
    s_dbg_panel_open = true;
    const home_look_t look = {.on_image = D.on_image};
    panel_build(K_DBG, b, &look, row);
}

static void dbg_toggle_async(void *p)
{
    (void)p;
    if (!D.frame) return;
    if (D.body) dbg_body_remove();
    else dbg_body_build();
    view_take();
    entry_apply(&s_entry[K_DBG], D.panel, false);
}

static void dbg_target_click(lv_event_t *e)
{
    (void)e;
    lv_async_call(dbg_toggle_async, NULL);
}

static void dbg_tick(lv_timer_t *t)
{
    (void)t;
    view_take();
    if (D.target) {
        entry_apply(&s_entry[K_DBG], D.panel, false);
        set_hidden(D.target, !view_on());
    }
    if (D.body) panel_apply(&s_panel[K_DBG], false);
}

static void dbg_close_all(void)
{
    if (!D.frame) return;
    lv_timer_delete(D.timer);
    lv_obj_delete(D.frame); /* the target, the body and every instance in them */
    memset(&D, 0, sizeof D);
    s_dbg_panel_open = false;
    sound_ui_diag_flush();
}

void sound_ui_dbg(bool has_entry, bool entry, bool has_panel, bool panel, bool has_img, bool on_image)
{
    const bool want_entry = has_entry ? entry : D.entry;
    const bool want_panel = has_panel ? panel : D.panel;
    const bool img = has_img ? on_image : D.on_image;
    if (D.frame && img != D.on_image) dbg_close_all();
    if (!want_entry && !want_panel) {
        dbg_close_all();
        return;
    }
    if (!D.frame) {
        lv_obj_t *f = ui_box(lv_layer_top());
        lv_obj_set_size(f, UI_SIZE_CANVAS, UI_SIZE_CANVAS);
        if (img) {
            lv_obj_set_style_bg_color(f, lv_color_black(), 0);
            lv_obj_set_style_bg_opa(f, LV_OPA_COVER, 0);
        } else {
            lv_obj_add_style(f, ui_style_bg(UI_TK_BG), 0);
        }
        lv_obj_add_flag(f, LV_OBJ_FLAG_CLICKABLE); /* takes the touches its parts do not: the pager does not move */
        lv_obj_move_to_index(f, 0);               /* under the level bar, the toast and protect's overlays */
        D.frame = f;
        D.on_image = img;
        D.timer = lv_timer_create(dbg_tick, UI_REFRESH_MS, NULL);
    }
    if (want_panel && !D.body) dbg_body_build();
    if (!want_panel && D.body) dbg_body_remove();
    if (want_entry && !D.target) {
        lv_obj_t *t = ui_box(D.frame);
        lv_obj_set_pos(t, HOME_CORNER_X, HOME_CORNER_Y);
        lv_obj_set_size(t, HOME_CORNER_W, HOME_CORNER_H);
        lv_obj_add_flag(t, LV_OBJ_FLAG_CLICKABLE);
        lv_obj_add_event_cb(t, dbg_target_click, LV_EVENT_CLICKED, NULL);
        D.target = t;
        const home_look_t look = {.on_image = img};
        entry_build(K_DBG, t, &look, D.panel);
        view_take();
        set_hidden(t, !view_on());
    } else if (!want_entry && D.target) {
        lv_obj_delete(D.target);
        D.target = NULL;
    }
    D.entry = want_entry;
    if (D.target) entry_apply(&s_entry[K_DBG], D.panel, false);
}

/* ------------------------------------------------------------------------------------------------ closing */

static void close_async(void *p)
{
    const int kind = (int)(intptr_t)p;
    if (kind == K_HOME) {
        s_panel[K_HOME].closing = false;
        if (home_corner_panel_open()) home_corner_panel_close();
    } else {
        s_panel[K_DBG].closing = false;
        dbg_body_remove();
        if (D.target) entry_apply(&s_entry[K_DBG], false, false);
    }
}

/* (not from inside a callback of the panel being deleted: on the next LVGL turn) */
static void request_close(int kind)
{
    panel_t *P = &s_panel[kind];
    if (P->closing) return;
    P->closing = true;
    lv_async_call(close_async, (void *)(intptr_t)kind);
}

bool sound_ui_panel_open(void) { return home_corner_panel_open() || s_dbg_panel_open; }

/* ------------------------------------------------------------------------------------------------ diagnostics */

void sound_ui_diag_flush(void)
{
    static sound_ui_diag_t last;
    static bool valid;
    sound_ui_diag_t d = {.panel = sound_ui_panel_open()};
    const panel_t *P = s_panel[K_HOME].root ? &s_panel[K_HOME] : s_panel[K_DBG].root ? &s_panel[K_DBG] : NULL;
    if (P && P->row) snprintf(d.row, sizeof d.row, "%s", P->row->id);
    snprintf(d.level_bar, sizeof d.level_bar, "%s", sound_hud_value());
    if (valid && memcmp(&d, &last, sizeof d) == 0) return;
    last = d;
    valid = true;
    sound_core_ui_diag_set(&d);
}

/* A theme change: everything is drawn from the theme when it is drawn (inside the theme seam's one full repaint); the
 * typeface may have changed, so the name is fitted again; the test frame's body corners are a local style. */
static void sound_restyle(const ui_theme_t *t)
{
    (void)t;
    view_take();
    for (int k = 0; k < K_COUNT; k++)
        if (s_panel[k].root) panel_apply(&s_panel[k], true);
    if (D.body) lv_obj_set_style_radius(D.body, ui_radius(UI_RADIUS_FRAME), 0);
}
UI_ON_THEME(sound_restyle, 1000, sound_restyle);
