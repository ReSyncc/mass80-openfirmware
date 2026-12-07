/*
 * The Quick Actions page (docs/contracts/deck/README.md "The Deck screen (firmware)"; design/screens/keyboard/
 * quick-actions.md, design/components/keyboard/{tile,badge,empty-state}.md): the third pager page, no header, no dock.
 *
 * The core (deck_core.c) decides; this file draws what deck_core_frame() says and turns touches into the core's touch
 * calls. One transparent container covers the page and takes every touch (the tiles are drawn, not clickable; the gaps
 * are dead space by geometry); on a folder page it does not chain horizontal drags to the pager, so a swipe changes no
 * page. Every tile draws itself in LV_EVENT_DRAW_MAIN from the frame and the theme's tokens at that moment, so a theme
 * change (one full repaint, ui_theme.h) recolours every tile with no code here.
 *
 * Icons: never read here. The page asks deck_icon_cache (deck_icons.c) for the files its tiles need; the deck worker task
 * loads them off the LVGL lock and the page adopts them at its next sync, repainting each tile whose file arrived. A
 * tile whose file is not loaded yet is drawn as it is drawn without an icon (body, label, badge, progress), the
 * contract's look for a missing file. Nothing is loaded while the page cannot be seen (another pager page shown and
 * this one off the screen, or the display dark): it is asked for when the page comes into view.
 *
 * Repaints (quick-actions.md "Repaint budget"): a new layout or another page shown -- the page once; a view change --
 * the grid area; anything else -- the cells whose tile changed (the long-press ring widens a cell by 6 px while shown),
 * and the cell of each tile whose icon file arrived after the page was drawn.
 *
 * LVGL task only: create(), the 20 ms timer (the core's tick, then the sync), the touch events.
 */
#include <stdio.h>
#include <string.h>
#include "deck_esp.h"
#include "deck_glyphs.h"
#include "deck_strings.h"
#include "esp_log.h"
#include "freertos/FreeRTOS.h"
#include "freertos/task.h"
#include "ui.h"
#include "ui_screen.h"

static const char *TAG = "deck";

#define SYNC_MS 20
#define RING_EXT (UI_SIZE_RING_GAP + UI_SIZE_RING) /* the long-press ring: 3 px wide, 3 px outside the body */
#define LABEL_CUT (DECK_LABEL_MAX + 4)

static lv_obj_t *s_page, *s_grid, *s_empty, *s_hero, *s_title, *s_hint;
static lv_timer_t *s_timer;          /* the 20 ms sync: runs only while the page can be seen */
static lv_obj_t *s_tile[DECK_TILES_MAX];
static deck_frame_t s_frame;          /* what the tiles draw */
static bool s_built;
static uint32_t s_rev;
static char s_label[DECK_TILES_MAX][LABEL_CUT]; /* upper case, cut with "..." to the label line */
static int8_t s_icon[DECK_TILES_MAX];           /* icon slot drawn, -1 none */
static bool s_unknown[DECK_TILES_MAX];          /* its file is not loaded yet: drawn without it */
static bool s_visible;                          /* the page can be seen: icon files may be loaded */
static bool s_want_dirty = true;                /* the files the page needs may have changed */
static volatile uint32_t s_loading, s_lvgl_free;

/* ------------------------------------------------------------------------------------------------ icons */
/* deck_icon_cache's slots, as LVGL images: a descriptor per slot, made when the slot is first drawn (static: LVGL may key
 * caches by the source pointer). */

static lv_image_dsc_t s_dsc[DECK_ICON_SLOTS];

void deck_screen_icon_dropped(void *ctx, int slot)
{
    (void)ctx;
    if (slot < 0 || slot >= DECK_ICON_SLOTS) return;
    if (s_dsc[slot].data) lv_image_cache_drop(&s_dsc[slot]);
    memset(&s_dsc[slot], 0, sizeof s_dsc[slot]);
}

void deck_screen_stats(uint32_t *loading, uint32_t *lvgl_stack_free)
{
    *loading = s_loading;
    *lvgl_stack_free = s_lvgl_free;
}

static const deck_icon_slot_t *slot_of(int k) { return k >= 0 ? &deck_icon_cache->slot[k] : NULL; }

static const lv_image_dsc_t *dsc_of(int k)
{
    const deck_icon_slot_t *s = slot_of(k);
    lv_image_dsc_t *d = &s_dsc[k];
    if (d->data != s->ic.data + DECK_IMAGE_HEADER) {
        static const lv_color_format_t CF[3] = {LV_COLOR_FORMAT_RGB565, LV_COLOR_FORMAT_RGB565A8, LV_COLOR_FORMAT_A8};
        memset(d, 0, sizeof *d);
        d->header.magic = LV_IMAGE_HEADER_MAGIC;
        d->header.cf = CF[s->ic.im.fmt];
        d->header.w = s->ic.im.w;
        d->header.h = s->ic.im.h;
        d->header.stride = s->ic.im.fmt == 2 ? s->ic.im.w : s->ic.im.w * 2;
        d->data = s->ic.data + DECK_IMAGE_HEADER;
        d->data_size = (uint32_t)(s->ic.len - DECK_IMAGE_HEADER);
    }
    return d;
}

/* The slots tiles draw now (never dropped to make room). */
static uint64_t shown_slots(void)
{
    uint64_t m = 0;
    for (int t = 0; t < s_frame.n && t < DECK_TILES_MAX; t++)
        if (s_icon[t] >= 0) m |= 1ull << s_icon[t];
    return m;
}

/* Which file tile t draws (the live icon, else the layout's when the live one is unusable), and the dbg.deck state
 * once it is known. Returns false (and draws no icon) while a file it needs is not loaded yet. */
static bool resolve_icon(int t)
{
    const deck_tile_t *T = &s_frame.tiles[t];
    s_icon[t] = -1;
    s_unknown[t] = false;
    if (T->button < 0) return true;
    uint8_t st = DECK_ICON_NONE;
    if (T->has_icon) {
        int k = deck_icons_find(deck_icon_cache, T->icon);
        if (k == DECK_ICONS_MISSING && T->has_alt) k = deck_icons_find(deck_icon_cache, T->alt);
        if (k == DECK_ICONS_UNKNOWN) {
            s_unknown[t] = true;
            return false;
        }
        s_icon[t] = (int8_t)(k >= 0 ? k : -1);
        if (k < 0) st = DECK_ICON_MISSING;
        else if (slot_of(k)->ic.im.fmt == 2) st = DECK_ICON_GLYPH;
        else st = T->fill ? DECK_ICON_FILL : DECK_ICON_IMAGE;
    }
    deck_core_set_icon_state(T->button, st);
    return true;
}

/* The files the page needs and the cache lacks, in tile order, to the loader (none while the page cannot be seen). */
static void post_wants(void)
{
    uint8_t (*want)[DECK_SHA_LEN] = deck_icon_cache->ask;
    int n = 0;
    uint32_t loading = 0;
    for (int t = 0; t < s_frame.n; t++) {
        if (!s_unknown[t]) continue;
        loading++;
        const deck_tile_t *T = &s_frame.tiles[t];
        int k = deck_icons_find(deck_icon_cache, T->icon);
        const uint8_t *need = k == DECK_ICONS_UNKNOWN ? T->icon : (k == DECK_ICONS_MISSING && T->has_alt ? T->alt : NULL);
        if (need && n < DECK_ICON_WANT) memcpy(want[n++], need, DECK_SHA_LEN);
    }
    s_loading = loading;
    deck_icons_want(deck_icon_cache, (const uint8_t (*)[DECK_SHA_LEN])want, s_visible ? n : 0);
    s_want_dirty = false;
}

/* Files the loader finished: into the cache, and every tile that waited for one of them repainted. */
static void adopt_icons(void)
{
    static uint8_t got[DECK_ICON_DONE][DECK_SHA_LEN];
    int n = deck_icons_adopt(deck_icon_cache, shown_slots(), got, DECK_ICON_DONE);
    if (!n) return;
    if (n > DECK_ICON_DONE) n = DECK_ICON_DONE; /* (never: at most DECK_ICON_DONE wait) */
    for (int t = 0; t < s_frame.n; t++) {
        const deck_tile_t *T = &s_frame.tiles[t];
        if (!s_unknown[t] || !s_tile[t]) continue;
        bool hit = false;
        for (int i = 0; i < n && !hit; i++)
            hit = memcmp(T->icon, got[i], DECK_SHA_LEN) == 0 || (T->has_alt && memcmp(T->alt, got[i], DECK_SHA_LEN) == 0);
        if (!hit) continue;
        resolve_icon(t);
        if (s_icon[t] >= 0) lv_obj_invalidate(s_tile[t]); /* one cell: the icon arrived (a missing file: as drawn) */
    }
    s_want_dirty = true; /* (an alternative may be needed now, or the next file of the list) */
}

/* ------------------------------------------------------------------------------------------------ drawing */

static lv_color_t color_of(deck_color_t c)
{
    /* own colours snap to RGB565 by rounding (lv_color_hex alone would truncate each channel) */
    return c.kind == DECK_COLOR_RGB ? lv_color_hex(ui_rgb565_to_rgb888(deck_rgb565(c.v))) : ui_color((ui_token_t)c.v);
}

static void fill_rect(lv_layer_t *layer, const lv_area_t *a, deck_color_t bg, int radius, deck_color_t rim)
{
    lv_draw_rect_dsc_t d;
    lv_draw_rect_dsc_init(&d);
    d.bg_color = color_of(bg);
    d.bg_opa = bg.kind == DECK_COLOR_NONE ? LV_OPA_TRANSP : LV_OPA_COVER;
    d.radius = radius;
    if (rim.kind != DECK_COLOR_NONE) {
        d.border_color = color_of(rim);
        d.border_width = UI_SIZE_HAIRLINE;
        d.border_opa = LV_OPA_COVER;
    } else {
        d.border_width = 0;
    }
    lv_draw_rect(layer, &d, a);
}

static lv_area_t rect(int x, int y, int w, int h)
{
    lv_area_t a = {x, y, x + w - 1, y + h - 1};
    return a;
}

/* An A8 bitmap (a chrome glyph or an fmt 2 icon) of side w x h centred on the glyph box at (gx, gy, g), tinted. */
static void draw_a8(lv_layer_t *layer, const lv_image_dsc_t *d, int gx, int gy, int g, lv_color_t c)
{
    int w = d->header.w, h = d->header.h;
    lv_area_t a = rect(gx + (g - w) / 2, gy + (g - h) / 2, w, h);
    lv_draw_image_dsc_t img;
    lv_draw_image_dsc_init(&img);
    img.src = d;
    img.recolor = c;
    img.recolor_opa = LV_OPA_COVER;
    lv_draw_image(layer, &img, &a);
}

static const lv_image_dsc_t *glyph_dsc(const char *name, int size)
{
    static lv_image_dsc_t dsc[32]; /* static: LVGL may key caches by the source pointer */
    const deck_glyph_bitmap_t *b = deck_glyph_find(name, size);
    if (!b) return NULL;
    size_t i = (size_t)(b - DECK_GLYPHS);
    if (i >= sizeof dsc / sizeof dsc[0]) return NULL;
    lv_image_dsc_t *d = &dsc[i];
    if (!d->data) {
        d->header.magic = LV_IMAGE_HEADER_MAGIC;
        d->header.cf = LV_COLOR_FORMAT_A8;
        d->header.w = b->size;
        d->header.h = b->size;
        d->header.stride = b->size;
        d->data_size = (uint32_t)b->size * b->size;
        d->data = b->a8;
    }
    return d;
}

static int mono_width(void *ctx, const char *text, size_t n)
{
    (void)ctx;
    return (int)lv_text_get_width(text, (uint32_t)n, ui_font(UI_TYPE_MONO_S), ui_type_info(UI_TYPE_MONO_S)->tracking);
}

static void draw_text(lv_layer_t *layer, const char *text, const lv_area_t *a, deck_color_t c, int tracking)
{
    lv_draw_label_dsc_t d;
    lv_draw_label_dsc_init(&d);
    d.text = text;
    d.text_local = 1; /* (copied: the draw may run after this returns) */
    d.font = ui_font(UI_TYPE_MONO_S);
    d.color = color_of(c);
    d.letter_space = tracking;
    d.align = LV_TEXT_ALIGN_CENTER;
    lv_draw_label(layer, &d, a);
}

static void tile_draw(lv_event_t *e)
{
    lv_obj_t *o = lv_event_get_current_target(e);
    int t = (int)(intptr_t)lv_obj_get_user_data(o);
    if (t < 0 || t >= s_frame.n) return;
    const deck_tile_t *T = &s_frame.tiles[t];
    lv_layer_t *layer = lv_event_get_layer(e);
    lv_area_t body;
    lv_obj_get_coords(o, &body);
    deck_box_t box;
    deck_tile_box(s_frame.cols, s_frame.rows, T->x, T->y, T->w, T->h, &box);
    const int dx = body.x1 - box.body.x, dy = body.y1 - box.body.y; /* page -> screen (pager, pixel shift) */
    const int gx = box.gx + dx, gy = box.gy + dy, g = box.g;
    const int radius = ui_radius(UI_RADIUS_TILE);
    deck_paint_t p;
    deck_paint(T->look, T->kind, T->hue, T->has_bg, T->bg, T->has_fg, T->fg, ui_switch(UI_SWITCH_TILE_STYLE), &p);

    if (p.ring) {
        lv_draw_rect_dsc_t d;
        lv_draw_rect_dsc_init(&d);
        d.bg_opa = LV_OPA_TRANSP;
        d.border_color = ui_color(UI_TK_TEXT);
        d.border_width = UI_SIZE_RING;
        d.border_opa = LV_OPA_COVER;
        d.radius = radius + RING_EXT;
        lv_area_t r = {body.x1 - RING_EXT, body.y1 - RING_EXT, body.x2 + RING_EXT, body.y2 + RING_EXT};
        lv_draw_rect(layer, &d, &r);
    }
    fill_rect(layer, &body, p.body, radius, p.rim);

    const deck_icon_slot_t *ic = slot_of(s_icon[t]);
    const lv_image_dsc_t *dsc = ic ? dsc_of(s_icon[t]) : NULL;
    if (p.glyph == DECK_GLYPH_ICON && ic) {
        if (ic->ic.im.fmt == 2) {
            draw_a8(layer, dsc, gx, gy, g, color_of(p.content)); /* tinted with the content colour */
        } else if (p.image && T->fill) {                             /* a full-tile image: the body, its corners */
            lv_draw_image_dsc_t img;
            lv_draw_image_dsc_init(&img);
            img.src = dsc;
            lv_area_t a = rect(body.x1, body.y1, ic->ic.im.w, ic->ic.im.h); /* (clipped to the body: the object's area) */
            lv_draw_image(layer, &img, &a);
            /* the radius.tile corners: the software renderer has no rounded image clip (clip_radius is VG-Lite only),
             * so the corner wedges are painted with the page's own background, an anti-aliased rounded inner edge of
             * a border around the body (its outer part falls outside the object's area and is clipped away) */
            if (radius > 0) {
                lv_draw_rect_dsc_t d;
                lv_draw_rect_dsc_init(&d);
                d.bg_opa = LV_OPA_TRANSP;
                d.border_color = ui_color(UI_TK_BG);
                d.border_width = radius;
                d.border_opa = LV_OPA_COVER;
                d.radius = 2 * radius;
                lv_area_t r = {body.x1 - radius, body.y1 - radius, body.x2 + radius, body.y2 + radius};
                lv_draw_rect(layer, &d, &r);
            }
        } else if (p.image) {                                        /* a full-colour image at the glyph size: as is */
            int w = ic->ic.im.w, h = ic->ic.im.h;
            lv_area_t a = rect(gx + (g - w) / 2, gy + (g - h) / 2, w, h);
            lv_draw_image_dsc_t img;
            lv_draw_image_dsc_init(&img);
            img.src = dsc;
            lv_draw_image(layer, &img, &a);
        }
    } else if (p.glyph != DECK_GLYPH_ICON && p.glyph != DECK_GLYPH_NONE) {
        static const char *const NAME[] = {[DECK_GLYPH_CHECK] = "check", [DECK_GLYPH_X] = "x", [DECK_GLYPH_BACK] = "back"};
        const lv_image_dsc_t *d = glyph_dsc(NAME[p.glyph], g);
        if (d) draw_a8(layer, d, gx, gy, g, color_of(p.content));
    }

    const bool fill_image = T->fill && ic && ic->ic.im.fmt != 2; /* a full-tile image never has a label */
    if (box.label && !fill_image && s_label[t][0]) {
        lv_area_t a = {body.x1, box.ly + dy, body.x2, box.ly + dy + box.lh - 1};
        draw_text(layer, s_label[t], &a, p.label, ui_type_info(UI_TYPE_MONO_S)->tracking);
    }
    if (p.badge && T->badge[0]) { /* badge.md: 24 high, at least 24 wide, right edge 16 past the glyph, top 8 above */
        int tw = (int)lv_text_get_width(T->badge, (uint32_t)strlen(T->badge), ui_font(UI_TYPE_MONO_S), 0);
        int w = tw + 2 * UI_SPACE_1 > 24 ? tw + 2 * UI_SPACE_1 : 24;
        lv_area_t a = rect(gx + g + 16 - w, gy - 8, w, 24);
        deck_color_t accent = {DECK_COLOR_TOKEN, UI_TK_ACCENT}, none = {DECK_COLOR_NONE, 0};
        fill_rect(layer, &a, accent, ui_radius(UI_RADIUS_BADGE), none);
        lv_area_t ta = {a.x1, a.y1 + (24 - UI_TYPE_LINE_MONO_S) / 2, a.x2, a.y1 + (24 + UI_TYPE_LINE_MONO_S) / 2 - 1};
        deck_color_t on = {DECK_COLOR_TOKEN, UI_TK_ON_ACCENT};
        draw_text(layer, T->badge, &ta, on, 0);
    }
    if (p.progress && T->progress >= 0) { /* tile.md: glyph left - 8, glyph top + g + 2, g + 16 x 4, square ends */
        const int w = g + 16, filled = (T->progress * w + 50) / 100;
        deck_color_t none = {DECK_COLOR_NONE, 0};
        lv_area_t a = rect(gx - 8, gy + g + 2, w, 4);
        fill_rect(layer, &a, p.track, 0, none);
        if (filled > 0) {
            lv_area_t f = rect(gx - 8, gy + g + 2, filled, 4);
            fill_rect(layer, &f, p.bar, 0, none);
        }
    }
}

static void tile_event(lv_event_t *e)
{
    lv_obj_t *o = lv_event_get_current_target(e);
    int t = (int)(intptr_t)lv_obj_get_user_data(o);
    if (lv_event_get_code(e) == LV_EVENT_REFR_EXT_DRAW_SIZE)
        lv_event_set_ext_draw_size(e, t >= 0 && t < s_frame.n && s_frame.tiles[t].look == DECK_LOOK_LONG ? RING_EXT : 0);
    else
        tile_draw(e);
}

static void hero_draw(lv_event_t *e)
{
    lv_obj_t *o = lv_event_get_current_target(e);
    lv_layer_t *layer = lv_event_get_layer(e);
    lv_area_t a;
    lv_obj_get_coords(o, &a);
    deck_color_t bg = {DECK_COLOR_TOKEN, UI_TK_SURFACE}, rim = {DECK_COLOR_TOKEN, UI_TK_LINE};
    fill_rect(layer, &a, bg, ui_radius(UI_RADIUS_TILE), rim);
    const lv_image_dsc_t *d = glyph_dsc(s_frame.view == DECK_VIEW_NO_LAYOUT ? "grid" : "monitor", 28);
    if (d) draw_a8(layer, d, a.x1 + 22, a.y1 + 22, 28, ui_color(UI_TK_TEXT_2));
}

/* ------------------------------------------------------------------------------------------------ sync */

static void label_cut(int t)
{
    char up[DECK_LABEL_MAX + 1];
    deck_upper(up, sizeof up, s_frame.tiles[t].label);
    deck_box_t box;
    const deck_tile_t *T = &s_frame.tiles[t];
    deck_tile_box(s_frame.cols, s_frame.rows, T->x, T->y, T->w, T->h, &box);
    if (box.label) deck_ellipsis(s_label[t], LABEL_CUT, up, box.lmax, mono_width, NULL);
    else s_label[t][0] = '\0';
}

static void grid_area(lv_area_t *a)
{
    lv_area_t p;
    lv_obj_get_coords(s_page, &p);
    *a = (lv_area_t){p.x1 + DECK_GRID_X, p.y1 + DECK_GRID_X, p.x1 + DECK_GRID_X + DECK_GRID_W - 1,
                     p.y1 + DECK_GRID_X + DECK_GRID_W - 1};
}

static void show_view(uint8_t view)
{
    bool grid = view == DECK_VIEW_GRID;
    if (grid) lv_obj_add_flag(s_empty, LV_OBJ_FLAG_HIDDEN);
    else lv_obj_remove_flag(s_empty, LV_OBJ_FLAG_HIDDEN);
    lv_label_set_text(s_title, view == DECK_VIEW_NO_LAYOUT ? DECK_STR_EMPTY_TITLE : DECK_STR_NONE_TITLE);
    lv_label_set_text(s_hint, view == DECK_VIEW_NO_LAYOUT ? DECK_STR_EMPTY_HINT : DECK_STR_NONE_HINT);
}

static void rebuild(void)
{
    for (int t = 0; t < DECK_TILES_MAX; t++)
        if (s_tile[t]) {
            lv_obj_delete(s_tile[t]);
            s_tile[t] = NULL;
        }
    for (int t = 0; t < DECK_TILES_MAX; t++) s_icon[t] = -1; /* (the old page's icons may be dropped now) */
    deck_icons_forget_missing(deck_icon_cache, 0);              /* (looked for again: a sync uploads before its COMMIT) */
    for (int t = 0; t < s_frame.n; t++) {
        const deck_tile_t *T = &s_frame.tiles[t];
        deck_box_t box;
        deck_tile_box(s_frame.cols, s_frame.rows, T->x, T->y, T->w, T->h, &box);
        lv_obj_t *o = ui_box(s_grid); /* not clickable: the grid takes the touch */
        lv_obj_set_pos(o, box.body.x, box.body.y);
        lv_obj_set_size(o, box.body.w, box.body.h);
        lv_obj_set_user_data(o, (void *)(intptr_t)t);
        lv_obj_add_event_cb(o, tile_event, LV_EVENT_DRAW_MAIN, NULL);
        lv_obj_add_event_cb(o, tile_event, LV_EVENT_REFR_EXT_DRAW_SIZE, NULL);
        s_tile[t] = o;
        resolve_icon(t);
        label_cut(t);
        if (T->look == DECK_LOOK_LONG) lv_obj_refresh_ext_draw_size(o);
    }
    /* a folder page: a horizontal drag stays on the page (the pager does not scroll) */
    if (s_frame.folder) lv_obj_remove_flag(s_grid, LV_OBJ_FLAG_SCROLL_CHAIN_HOR);
    else lv_obj_add_flag(s_grid, LV_OBJ_FLAG_SCROLL_CHAIN_HOR);
    show_view(s_frame.view);
    lv_obj_invalidate(s_page); /* one full repaint */
    s_want_dirty = true;
}

/* The badge's box (badge.md: right edge 16 past the glyph's, top 8 above, 24 high, at least 24 wide), in screen
 * coordinates; empty for no badge. */
static lv_area_t badge_box(int t, const char *badge)
{
    lv_area_t a = {0, 0, -1, -1};
    if (!badge[0]) return a;
    const deck_tile_t *T = &s_frame.tiles[t];
    deck_box_t box;
    deck_tile_box(s_frame.cols, s_frame.rows, T->x, T->y, T->w, T->h, &box);
    lv_area_t o;
    lv_obj_get_coords(s_tile[t], &o);
    int tw = (int)lv_text_get_width(badge, (uint32_t)strlen(badge), ui_font(UI_TYPE_MONO_S), 0);
    int w = tw + 2 * UI_SPACE_1 > 24 ? tw + 2 * UI_SPACE_1 : 24;
    int x = o.x1 - box.body.x + box.gx + box.g + 16, y = o.y1 - box.body.y + box.gy - 8;
    a = (lv_area_t){x - w, y, x - 1, y + 23};
    return a;
}

/* Only the badge or only the progress changed: repaint that box (quick-actions.md "Repaint budget"). */
static bool layer_only(int t, const deck_tile_t *old, const deck_tile_t *now)
{
    deck_tile_t a = *old, b = *now;
    memcpy(a.badge, b.badge, sizeof a.badge);
    a.progress = b.progress;
    if (memcmp(&a, &b, sizeof a) != 0 || old->look == DECK_LOOK_LONG) return false;
    deck_box_t box;
    deck_tile_box(s_frame.cols, s_frame.rows, now->x, now->y, now->w, now->h, &box);
    lv_area_t o;
    lv_obj_get_coords(s_tile[t], &o);
    const int dx = o.x1 - box.body.x, dy = o.y1 - box.body.y;
    if (strcmp(old->badge, now->badge) != 0) {
        lv_area_t x = badge_box(t, old->badge), y = badge_box(t, now->badge);
        if (x.x2 >= x.x1) lv_obj_invalidate_area(s_tile[t], &x);
        if (y.x2 >= y.x1) lv_obj_invalidate_area(s_tile[t], &y);
    }
    if (old->progress != now->progress) {
        lv_area_t p = {box.gx + dx - 8, box.gy + dy + box.g + 2, box.gx + dx + box.g + 7, box.gy + dy + box.g + 5};
        lv_obj_invalidate_area(s_tile[t], &p);
    }
    return true;
}

/* The page is on the screen (the pager's current page, or partly in view while the pager scrolls) and the display is
 * drawn. */
static bool page_visible(void)
{
    if (!s_page || ui_display_paused()) return false;
    lv_area_t a;
    lv_obj_get_coords(s_page, &a);
    const int32_t w = lv_display_get_horizontal_resolution(NULL), h = lv_display_get_vertical_resolution(NULL);
    return a.x2 >= 0 && a.x1 < w && a.y2 >= 0 && a.y1 < h;
}

/* Coming into view: what it needs is loaded; leaving it: nothing more is asked for. */
static void note_visible(bool seen)
{
    if (seen == s_visible) return;
    s_visible = seen;
    s_want_dirty = true;
}

static void sync_frame(void);

static void sync(void)
{
    if (!s_page) return;
    deck_core_tick(deck_now_ms());
    adopt_icons();
    sync_frame();
    if (s_want_dirty) post_wants();
}

static void sync_frame(void)
{
    uint32_t rev = deck_core_rev();
    if (s_built && rev == s_rev) return;
    s_rev = rev;
    static deck_frame_t f;
    deck_core_frame(&f);
    if (!s_built || f.layout_gen != s_frame.layout_gen || f.n != s_frame.n || f.cols != s_frame.cols ||
        f.rows != s_frame.rows || f.folder != s_frame.folder) {
        s_frame = f;
        s_built = true;
        rebuild();
        return;
    }
    const bool view = f.view != s_frame.view;
    for (int t = 0; t < f.n; t++) {
        deck_tile_t *old = &s_frame.tiles[t];
        const deck_tile_t *now = &f.tiles[t];
        if (memcmp(old, now, sizeof *now) == 0) continue;
        if (layer_only(t, old, now)) {
            *old = *now;
            continue;
        }
        const bool was_long = old->look == DECK_LOOK_LONG, is_long = now->look == DECK_LOOK_LONG;
        const bool icon = old->has_icon != now->has_icon || memcmp(old->icon, now->icon, DECK_SHA_LEN) != 0 ||
                          old->has_alt != now->has_alt || memcmp(old->alt, now->alt, DECK_SHA_LEN) != 0;
        const bool label = strcmp(old->label, now->label) != 0;
        if (was_long) lv_obj_invalidate(s_tile[t]); /* the old ring's area, before the extent shrinks */
        *old = *now;
        if (icon) {
            resolve_icon(t);
            s_want_dirty = true;
        }
        if (label) label_cut(t);
        if (was_long != is_long) lv_obj_refresh_ext_draw_size(s_tile[t]);
        lv_obj_invalidate(s_tile[t]); /* one cell (with the ring while long) */
    }
    s_frame.attached = f.attached;
    if (view) {
        s_frame.view = f.view;
        show_view(f.view);
        lv_area_t a;
        grid_area(&a);
        lv_obj_invalidate_area(s_page, &a);
    }
}

static void sync_timer(lv_timer_t *t)
{
    (void)t;
    note_visible(page_visible()); /* (the pager may be scrolling it out of view) */
    sync();
}

/* ------------------------------------------------------------------------------------------------ touch */

static void grid_event(lv_event_t *e)
{
    lv_event_code_t code = lv_event_get_code(e);
    if (code != LV_EVENT_PRESSED && code != LV_EVENT_PRESSING && code != LV_EVENT_RELEASED &&
        code != LV_EVENT_PRESS_LOST)
        return;
    lv_indev_t *indev = lv_indev_active();
    if (!indev) return;
    lv_point_t pt;
    lv_indev_get_point(indev, &pt);
    lv_area_t pg;
    lv_obj_get_coords(s_page, &pg);
    const int x = pt.x - pg.x1, y = pt.y - pg.y1; /* page coordinates: the grid formula's */
    const uint32_t now = deck_now_ms();
    const bool scrolling = lv_indev_get_scroll_obj(indev) != NULL; /* the pager started to scroll */
    switch (code) {
    case LV_EVENT_PRESSED:
        deck_core_touch_down(x, y, now);
        break;
    case LV_EVENT_PRESSING:
        if (scrolling) deck_core_touch_cancel(now);
        else deck_core_touch_move(x, y, now);
        break;
    case LV_EVENT_RELEASED:
        if (scrolling) deck_core_touch_cancel(now);
        else deck_core_touch_up(x, y, now);
        break;
    case LV_EVENT_PRESS_LOST:
        deck_core_touch_cancel(now);
        break;
    default:
        return;
    }
    sync(); /* the pressed look at once, not at the next timer */
}

/* ------------------------------------------------------------------------------------------------ the screen */

static void create(lv_obj_t *page)
{
    s_page = page;
    for (int t = 0; t < DECK_TILES_MAX; t++) s_icon[t] = -1;

    s_grid = ui_box(page); /* the whole page: every touch on it is the Deck's */
    lv_obj_set_pos(s_grid, 0, 0);
    lv_obj_set_size(s_grid, LV_PCT(100), LV_PCT(100));
    lv_obj_add_flag(s_grid, LV_OBJ_FLAG_CLICKABLE);
    lv_obj_add_event_cb(s_grid, grid_event, LV_EVENT_ALL, NULL);

    /* the empty state (empty-state.md): hero 72 x 72 at (204, 170), title y 258, hint y 290, centred on x 240 */
    s_empty = ui_box(page);
    lv_obj_set_pos(s_empty, 0, 0);
    lv_obj_set_size(s_empty, LV_PCT(100), LV_PCT(100));
    s_hero = ui_box(s_empty);
    lv_obj_set_pos(s_hero, 204, 170);
    lv_obj_set_size(s_hero, 72, 72);
    lv_obj_add_event_cb(s_hero, hero_draw, LV_EVENT_DRAW_MAIN, NULL);
    s_title = ui_label(s_empty, ui_font(UI_TYPE_TEXT_M), UI_TK_TEXT, DECK_STR_NONE_TITLE);
    lv_obj_set_pos(s_title, DECK_GRID_X, 258);
    lv_obj_set_size(s_title, DECK_GRID_W, UI_TYPE_LINE_TEXT_M);
    lv_obj_set_style_text_align(s_title, LV_TEXT_ALIGN_CENTER, 0);
    s_hint = ui_label(s_empty, ui_font(UI_TYPE_MONO_S), UI_TK_MUTED, DECK_STR_NONE_HINT);
    lv_obj_set_pos(s_hint, DECK_GRID_X, 290);
    lv_obj_set_size(s_hint, DECK_GRID_W, UI_TYPE_LINE_MONO_S);
    lv_obj_set_style_text_align(s_hint, LV_TEXT_ALIGN_CENTER, 0);

    sync();
    s_timer = lv_timer_create(sync_timer, SYNC_MS, NULL);
    lv_timer_pause(s_timer); /* (refresh() starts it once the page is shown) */
    ESP_LOGI(TAG, "Quick Actions page ready");
}

/* Every UI_REFRESH_MS: the 20 ms sync runs while the page can be seen and rests otherwise (no wake-ups of the LVGL task
 * for a page nobody sees; the link tick keeps the core's time-based work going, and a frame shown again is brought up
 * to date here first). Icon files are asked for only while the page can be seen. */
static void refresh(void)
{
    const bool seen = page_visible();
    note_visible(seen);
    if (seen && lv_timer_get_paused(s_timer)) {
        sync();
        lv_timer_resume(s_timer);
    } else if (!seen && !lv_timer_get_paused(s_timer)) {
        lv_timer_pause(s_timer);
    }
    if (!seen) sync(); /* (cheap when nothing changed: the frame stays current for the next look) */
    s_lvgl_free = (uint32_t)uxTaskGetStackHighWaterMark(NULL);
}

/* A folder page is a sub-page (design/patterns/navigation.md): no page indicator, no navigation strip (ui_nav.c). */
static bool in_folder(void) { return s_built && s_frame.folder; }

UI_SCREEN(deck,
    .order = 300,
    .name = "deck",
    .title = DECK_STR_TITLE,
    .icon = "grid", /* (not drawn) */
    .create = create,
    .refresh = refresh,
    .no_dock = true, /* no reserved navigation height: the grid owns the area the dock would cover */
    .sub_page = in_folder);
