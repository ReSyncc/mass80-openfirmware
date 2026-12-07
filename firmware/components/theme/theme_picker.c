/*
 * The keyboard's Theme row and its sub-page, the picker (docs/contracts/theme/README.md "Themes on the keyboard",
 * "Open points" 2; design/screens/keyboard/settings.md "Theme (sub-page)", design/components/keyboard/theme-card.md),
 * contributed to the Settings page with SD_ROW (settings-device "Seams"). LVGL task.
 *
 * Layout: the grid box (448 x 396, six slots of 218 x 124 in two columns, gap 12) at screen (16, 56), held in one
 * container that also covers the 6 px ring margin (460 x 408 at screen 10, 50). The real Settings page hands over a
 * 448 x 408 body at (16, 56): the container then sits at (-6, -6) of it, so the body is made to draw its children
 * 6 px outside itself (overflow visible, ext draw size). The settings-device stub hands over the whole screen: the
 * container is placed at (10, 50) of it, so both give the same screen positions.
 *
 * Each card is drawn, in a draw callback, entirely from its own theme's table (theme_entry_t.t, never the table in
 * effect): body, number sample, bar sample in its bar style, swatches in its tile style, name, and the check on the
 * current one. The ring (3 px, 3 px outside, the card's own corner set) is drawn in the screen's text colour by a
 * transparent object around the card; a press shows it in muted and repaints only its band (corners and edges). The
 * hint card and the More tile are controls in the active theme, read at draw time (so a theme change needs no
 * restyling). A page change (More) repaints the container once; a pick repaints the whole screen once (the seam's
 * apply) with the ring and check moved inside that same repaint (UI_ON_THEME). The list is compared with the core's
 * every UI_REFRESH_MS: an activation that changes it redraws the grid, one that does not changes nothing.
 */
#include <stdio.h>
#include <string.h>
#include "esp_lvgl_port.h"
#include "sd_rows.h"
#include "ui_screen.h"
#include "theme_internal.h"

#define CARD_W 218
#define CARD_H 124
#define GAP UI_SIZE_TILE_GAP                       /* 12 */
#define RING_OUT (UI_SIZE_RING + UI_SIZE_RING_GAP) /* 6: the ring's outer edge outside the card */
#define GRID_W (2 * CARD_W + GAP + 2 * RING_OUT)   /* 460 */
#define GRID_H (3 * CARD_H + 2 * GAP + 2 * RING_OUT) /* 408 */
#define GRID_X UI_SIZE_MARGIN                      /* the grid box on the screen: 16, 56 */
#define GRID_Y 56
#define NAME_W 154                                 /* the name's label area: x 16 to 170 of the card */

typedef enum { ROLE_EMPTY, ROLE_CARD, ROLE_HINT, ROLE_MORE } role_t;
typedef enum { RING_NONE, RING_CURRENT, RING_PRESSED } ring_mode_t;

typedef struct {
    lv_obj_t *obj;            /* the card, hint card or More tile */
    lv_obj_t *ring;           /* 230 x 136 around the card, transparent; draws the ring */
    role_t role;
    int entry;                /* ROLE_CARD: index into P.list */
    bool current;             /* the ringed card */
    bool pressed;
    char name[THEME_NAME_MAX + 8];
} slot_t;

static struct {
    lv_obj_t *grid;
    lv_timer_t *timer;
    theme_list_t list;        /* what the page shows */
    int page;                 /* 0-based */
    slot_t slot[THEME_SLOTS];
    char position[32];        /* "2 OF 3" */
} P;
static theme_list_t s_fresh; /* scratch for comparisons (LVGL task) */

/* ------------------------------------------------------------------------------------------------ drawing */

static lv_color_t own(const ui_theme_t *t, ui_token_t tk) { return lv_color_hex(ui_rgb565_to_rgb888(t->rgb565[tk])); }

static uint8_t own_radius(const ui_theme_t *t, ui_radius_t r)
{
    uint8_t set = t->sw[UI_SWITCH_RADIUS] < UI_RADIUS_SET_COUNT ? t->sw[UI_SWITCH_RADIUS] : UI_THEME_DEFAULT_RADIUS;
    return UI_RADIUS_TABLE[set][r];
}

static void rect(lv_layer_t *l, int32_t x, int32_t y, int32_t w, int32_t h, bool fill, lv_color_t bg, int32_t radius,
                 int32_t border, lv_color_t rim)
{
    lv_draw_rect_dsc_t d;
    lv_draw_rect_dsc_init(&d);
    d.radius = radius;
    d.bg_color = bg;
    d.bg_opa = fill ? LV_OPA_COVER : LV_OPA_TRANSP;
    d.border_width = border;
    d.border_color = rim;
    d.border_opa = border ? LV_OPA_COVER : LV_OPA_TRANSP;
    d.outline_width = 0;
    d.shadow_width = 0;
    lv_area_t a = {x, y, x + w - 1, y + h - 1};
    lv_draw_rect(l, &d, &a);
}

static void text(lv_layer_t *l, const char *s, ui_type_t role, lv_color_t c, int32_t x, int32_t y, int32_t w,
                 lv_text_align_t align)
{
    lv_draw_label_dsc_t d;
    lv_draw_label_dsc_init(&d);
    d.text = s;
    d.font = ui_font(role);
    d.color = c;
    d.letter_space = ui_type_info(role)->tracking;
    d.align = align;
    lv_area_t a = {x, y, x + w - 1, y + ui_type_info(role)->line - 1};
    lv_draw_label(l, &d, &a);
}

static void line(lv_layer_t *l, int32_t x1, int32_t y1, int32_t x2, int32_t y2, lv_color_t c)
{
    lv_draw_line_dsc_t d;
    lv_draw_line_dsc_init(&d);
    d.p1.x = x1, d.p1.y = y1, d.p2.x = x2, d.p2.y = y2;
    d.width = 2; /* the glyphs' 2 px stroke on a 24 px grid, at 20 and 28 px */
    d.color = c;
    d.opa = LV_OPA_COVER;
    d.round_start = d.round_end = 1;
    lv_draw_line(l, &d);
}

/* The four swatches: red, yellow, green, blue. */
static const uint8_t SWATCH_HUES[4] = {UI_HUE_RED, UI_HUE_YELLOW, UI_HUE_GREEN, UI_HUE_BLUE};

static void draw_card(lv_layer_t *l, const lv_area_t *c, const slot_t *s)
{
    const ui_theme_t *t = &P.list.e[s->entry].t; /* the card's own theme */
    const int32_t x = c->x1, y = c->y1;
    const int32_t badge = own_radius(t, UI_RADIUS_BADGE);
    rect(l, x, y, CARD_W, CARD_H, true, own(t, UI_TK_BG), own_radius(t, UI_RADIUS_TILE), UI_SIZE_HAIRLINE,
         own(t, UI_TK_LINE));
    /* "12": a 32 px box at (16, 16) with the 36 px num-m line centred in it */
    text(l, "12", UI_TYPE_NUM_M, own(t, UI_TK_TEXT), x + 16, y + 16 - (ui_type_info(UI_TYPE_NUM_M)->line - 32) / 2,
         72, LV_TEXT_ALIGN_LEFT);
    /* the bar sample, half lit: 72 x 6 at (16, 56) */
    if (t->sw[UI_SWITCH_BAR_STYLE] == UI_BAR_STYLE_SOLID) {
        int32_t r = badge < 3 ? badge : 3; /* capped at half the height */
        rect(l, x + 16, y + 56, 72, 6, true, own(t, UI_TK_TRACK), r, 0, own(t, UI_TK_TRACK));
        rect(l, x + 16, y + 56, 36, 6, true, own(t, UI_TK_ACCENT), r, 0, own(t, UI_TK_ACCENT));
    } else {
        for (int k = 0; k < 4; k++) { /* segment k of 4 in 72: floor(k * 76 / 4) to floor((k + 1) * 76 / 4) - 4 */
            int32_t x0 = k * 76 / 4, x1 = (k + 1) * 76 / 4 - 4;
            lv_color_t col = own(t, k < 2 ? UI_TK_ACCENT : UI_TK_TRACK);
            rect(l, x + 16 + x0, y + 56, x1 - x0, 6, true, col, 0, 0, col);
        }
    }
    /* four 24 x 24 swatches, gap 4, right edge at 202, y 16, each with an 8 x 8 mark */
    bool tinted = t->sw[UI_SWITCH_TILE_STYLE] == UI_TILE_STYLE_TINTED;
    for (int i = 0; i < 4; i++) {
        ui_token_t hue = (ui_token_t)(UI_TK_HUE_FIRST + (SWATCH_HUES[i] - 1) * UI_TK_HUE_STRIDE);
        int32_t sx = x + 202 - 4 * 24 - 3 * 4 + i * 28;
        rect(l, sx, y + 16, 24, 24, true, own(t, tinted ? (ui_token_t)(hue + 1) : UI_TK_SURFACE), badge,
             UI_SIZE_HAIRLINE, own(t, tinted ? (ui_token_t)(hue + 2) : UI_TK_LINE));
        rect(l, sx + 8, y + 24, 8, 8, true, own(t, hue), 0, 0, own(t, hue));
    }
    text(l, s->name, UI_TYPE_MONO_S, own(t, UI_TK_TEXT), x + 16, y + 92, NAME_W, LV_TEXT_ALIGN_LEFT);
    if (s->current) { /* the check: 28 x 28 at (178, 88), the 20 px check glyph centred */
        rect(l, x + 178, y + 88, 28, 28, true, own(t, UI_TK_ACCENT), badge, 0, own(t, UI_TK_ACCENT));
        const int32_t gx = x + 182, gy = y + 92; /* lucide "check" M20 6 9 17l-5-5, 24 -> 20 px */
        line(l, gx + 17, gy + 5, gx + 8, gy + 14, own(t, UI_TK_ON_ACCENT));
        line(l, gx + 8, gy + 14, gx + 3, gy + 10, own(t, UI_TK_ON_ACCENT));
    }
}

static void draw_hint(lv_layer_t *l, const lv_area_t *c)
{
    rect(l, c->x1, c->y1, CARD_W, CARD_H, true, ui_color(UI_TK_BG), ui_radius(UI_RADIUS_TILE), UI_SIZE_HAIRLINE,
         ui_color(UI_TK_LINE));
    text(l, "ADD MORE THEMES", UI_TYPE_MONO_S, ui_color(UI_TK_MUTED), c->x1, c->y1 + 42, CARD_W, LV_TEXT_ALIGN_CENTER);
    text(l, "IN THE APP", UI_TYPE_MONO_S, ui_color(UI_TK_MUTED), c->x1, c->y1 + 62, CARD_W, LV_TEXT_ALIGN_CENTER);
}

static void draw_more(lv_layer_t *l, const lv_area_t *c, const slot_t *s)
{
    const bool pr = s->pressed; /* pressed: raise fill, no rim, everything in text */
    rect(l, c->x1, c->y1, CARD_W, CARD_H, true, ui_color(pr ? UI_TK_RAISE : UI_TK_SURFACE), ui_radius(UI_RADIUS_TILE),
         pr ? 0 : UI_SIZE_HAIRLINE, ui_color(UI_TK_LINE));
    /* lucide "chevron-right" m9 18 6-6-6-6 at 28 px, in the box (95, 26) */
    const int32_t gx = c->x1 + 95, gy = c->y1 + 26;
    lv_color_t g = ui_color(pr ? UI_TK_TEXT : UI_TK_TEXT_2);
    line(l, gx + 11, gy + 21, gx + 18, gy + 14, g);
    line(l, gx + 18, gy + 14, gx + 11, gy + 7, g);
    text(l, "MORE", UI_TYPE_MONO_S, ui_color(UI_TK_TEXT), c->x1, c->y1 + 58, CARD_W, LV_TEXT_ALIGN_CENTER);
    text(l, P.position, UI_TYPE_MONO_S, ui_color(pr ? UI_TK_TEXT : UI_TK_MUTED), c->x1, c->y1 + 78, CARD_W,
         LV_TEXT_ALIGN_CENTER);
}

static void draw_ring(lv_layer_t *l, const lv_area_t *c, const slot_t *s)
{
    if (s->role != ROLE_CARD || !(s->current || s->pressed)) return;
    const ui_theme_t *t = &P.list.e[s->entry].t; /* the card's own corners; the active theme's colour */
    rect(l, c->x1, c->y1, CARD_W + 2 * RING_OUT, CARD_H + 2 * RING_OUT, false, ui_color(UI_TK_TEXT),
         own_radius(t, UI_RADIUS_TILE) + RING_OUT, UI_SIZE_RING, ui_color(s->pressed ? UI_TK_MUTED : UI_TK_TEXT));
}

/* Invalidate only the ring's band: its four corners (where the arc is) and its four straight edges. */
static void ring_invalidate(const slot_t *s)
{
    lv_area_t c;
    lv_obj_get_coords(s->ring, &c);
    int32_t k = own_radius(&P.list.e[s->entry].t, UI_RADIUS_TILE) + RING_OUT + 1;
    if (k > (CARD_H + 2 * RING_OUT) / 2) k = (CARD_H + 2 * RING_OUT) / 2;
    const lv_area_t parts[8] = {
        {c.x1, c.y1, c.x1 + k - 1, c.y1 + k - 1},                         /* corners */
        {c.x2 - k + 1, c.y1, c.x2, c.y1 + k - 1},
        {c.x1, c.y2 - k + 1, c.x1 + k - 1, c.y2},
        {c.x2 - k + 1, c.y2 - k + 1, c.x2, c.y2},
        {c.x1 + k, c.y1, c.x2 - k, c.y1 + RING_OUT - 1},                  /* top, bottom */
        {c.x1 + k, c.y2 - RING_OUT + 1, c.x2 - k, c.y2},
        {c.x1, c.y1 + k, c.x1 + RING_OUT - 1, c.y2 - k},                  /* left, right */
        {c.x2 - RING_OUT + 1, c.y1 + k, c.x2, c.y2 - k},
    };
    for (int i = 0; i < 8; i++) lv_obj_invalidate_area(s->ring, &parts[i]);
}

/* ------------------------------------------------------------------------------------------------ layout */

static void fit_name(char *out, size_t n, const char *name)
{
    char up[THEME_NAME_MAX + 1];
    size_t len = strlen(name);
    if (len > THEME_NAME_MAX) len = THEME_NAME_MAX;
    for (size_t i = 0; i < len; i++) up[i] = (name[i] >= 'a' && name[i] <= 'z') ? (char)(name[i] - 32) : name[i];
    up[len] = '\0';
    const lv_font_t *f = ui_font(UI_TYPE_MONO_S);
    const int32_t ls = ui_type_info(UI_TYPE_MONO_S)->tracking;
    snprintf(out, n, "%s", up);
    if (lv_text_get_width(out, (uint32_t)strlen(out), f, ls) <= NAME_W) return;
    while (len > 0) { /* cut at a character boundary and end with "..." */
        len--;
        while (len > 0 && ((uint8_t)up[len] & 0xC0) == 0x80) len--;
        snprintf(out, n, "%.*s...", (int)len, up);
        if (lv_text_get_width(out, (uint32_t)strlen(out), f, ls) <= NAME_W) return;
    }
    snprintf(out, n, "...");
}

static void layout(void)
{
    int8_t what[THEME_SLOTS];
    int pages = theme_pages(P.list.n);
    if (P.page < 0 || P.page >= pages) P.page = 0;
    theme_page_slots(P.list.n, P.page, what);
    snprintf(P.position, sizeof P.position, "%d OF %d", P.page + 1, pages);
    for (int i = 0; i < THEME_SLOTS; i++) {
        slot_t *s = &P.slot[i];
        s->entry = what[i] >= 0 ? what[i] : -1;
        s->role = what[i] >= 0                    ? ROLE_CARD
                  : what[i] == THEME_SLOT_HINT ? ROLE_HINT
                  : what[i] == THEME_SLOT_MORE ? ROLE_MORE
                                               : ROLE_EMPTY;
        s->current = s->role == ROLE_CARD && s->entry == P.list.ring;
        s->pressed = false;
        s->name[0] = '\0';
        if (s->role == ROLE_CARD) fit_name(s->name, sizeof s->name, P.list.e[s->entry].name);
        if (s->role == ROLE_EMPTY) lv_obj_add_flag(s->obj, LV_OBJ_FLAG_HIDDEN);
        else lv_obj_remove_flag(s->obj, LV_OBJ_FLAG_HIDDEN);
        if (s->role == ROLE_CARD || s->role == ROLE_MORE) lv_obj_add_flag(s->obj, LV_OBJ_FLAG_CLICKABLE);
        else lv_obj_remove_flag(s->obj, LV_OBJ_FLAG_CLICKABLE);
    }
    lv_obj_invalidate(P.grid); /* one area: the grid box with its ring margin */
}

/* Take the core's list if it changed (an activation, a pick, a theme applied by anyone); the page is kept. */
static void refresh(void)
{
    if (!P.grid) return;
    theme_core_list(&s_fresh);
    if (memcmp(&s_fresh, &P.list, sizeof s_fresh) == 0) return;
    P.list = s_fresh;
    layout();
}

/* ------------------------------------------------------------------------------------------------ events */

static void slot_event(lv_event_t *e)
{
    slot_t *s = &P.slot[(intptr_t)lv_event_get_user_data(e)];
    lv_event_code_t code = lv_event_get_code(e);
    if (code == LV_EVENT_DRAW_MAIN) {
        lv_area_t c;
        lv_obj_get_coords(s->obj, &c);
        lv_layer_t *l = lv_event_get_layer(e);
        if (s->role == ROLE_CARD) draw_card(l, &c, s);
        else if (s->role == ROLE_HINT) draw_hint(l, &c);
        else if (s->role == ROLE_MORE) draw_more(l, &c, s);
    } else if (code == LV_EVENT_PRESSED || code == LV_EVENT_RELEASED || code == LV_EVENT_PRESS_LOST) {
        bool pressed = code == LV_EVENT_PRESSED;
        if (s->pressed == pressed) return;
        s->pressed = pressed;
        if (s->role == ROLE_CARD) ring_invalidate(s);
        else if (s->role == ROLE_MORE) lv_obj_invalidate(s->obj);
    } else if (code == LV_EVENT_CLICKED) {
        if (s->role == ROLE_CARD) {
            theme_entry_t pick = P.list.e[s->entry]; /* (the list may be refreshed while it applies) */
            theme_core_pick(&pick);                  /* one full repaint; the ring follows (picker_on_theme) */
        } else if (s->role == ROLE_MORE) {
            P.page = (P.page + 1) % theme_pages(P.list.n); /* the next page, wrapping: one repaint of the grid */
            layout();
        }
    }
}

static void ring_event(lv_event_t *e)
{
    slot_t *s = &P.slot[(intptr_t)lv_event_get_user_data(e)];
    lv_area_t c;
    lv_obj_get_coords(s->ring, &c);
    draw_ring(lv_event_get_layer(e), &c, s);
}

static void timer_cb(lv_timer_t *t)
{
    (void)t;
    refresh();
}

static void grid_deleted(lv_event_t *e)
{
    (void)e;
    if (P.timer) lv_timer_delete(P.timer);
    memset(&P, 0, sizeof P);
}

static void body_ext_draw(lv_event_t *e) { lv_event_set_ext_draw_size(e, RING_OUT); }

/* The theme changed (applied by a pick, an activation, anyone): ring and check move inside its full repaint. */
static void picker_on_theme(const ui_theme_t *t)
{
    (void)t;
    refresh();
}
UI_ON_THEME(theme_picker, 1000, picker_on_theme);

/* ------------------------------------------------------------------------------------------------ the row */

static void build_picker(void *ctx, lv_obj_t *body)
{
    (void)ctx;
    if (P.grid) lv_obj_delete(P.grid);
    /* the ring of a card in the first column or row is drawn up to 6 px outside the page's body; the page never
     * scrolls (the container reaching 6 px outside the body must not make it scrollable) */
    lv_obj_add_flag(body, LV_OBJ_FLAG_OVERFLOW_VISIBLE);
    lv_obj_remove_flag(body, LV_OBJ_FLAG_SCROLLABLE);
    lv_obj_add_event_cb(body, body_ext_draw, LV_EVENT_REFR_EXT_DRAW_SIZE, NULL);
    lv_obj_refresh_ext_draw_size(body);
    lv_obj_update_layout(body);
    /* the grid box at the body's origin (the real page: 448 x 408 at 16, 56), or at (16, 56) of a full-screen body
     * (the settings-device stub); placed against the body's outer edge whatever padding it has */
    lv_area_t outer, content;
    lv_obj_get_coords(body, &outer);
    lv_obj_get_content_coords(body, &content);
    bool full_screen = lv_area_get_width(&outer) >= UI_SIZE_CANVAS;
    int32_t gx = outer.x1 + (full_screen ? GRID_X : 0) - RING_OUT, gy = outer.y1 + (full_screen ? GRID_Y : 0) - RING_OUT;

    P.grid = ui_box(body);
    lv_obj_add_flag(P.grid, LV_OBJ_FLAG_IGNORE_LAYOUT);
    lv_obj_set_pos(P.grid, gx - content.x1, gy - content.y1);
    lv_obj_set_size(P.grid, GRID_W, GRID_H);
    lv_obj_add_event_cb(P.grid, grid_deleted, LV_EVENT_DELETE, NULL);
    for (int i = 0; i < THEME_SLOTS; i++) {
        slot_t *s = &P.slot[i];
        int32_t x = RING_OUT + (i % 2) * (CARD_W + GAP), y = RING_OUT + (i / 2) * (CARD_H + GAP);
        s->obj = ui_box(P.grid);
        lv_obj_set_pos(s->obj, x, y);
        lv_obj_set_size(s->obj, CARD_W, CARD_H);
        lv_obj_remove_flag(s->obj, LV_OBJ_FLAG_PRESS_LOCK); /* sliding off a card cancels it: no pick */
        lv_obj_add_event_cb(s->obj, slot_event, LV_EVENT_ALL, (void *)(intptr_t)i);
        s->ring = ui_box(P.grid); /* not clickable: touches reach the card under it */
        lv_obj_set_pos(s->ring, x - RING_OUT, y - RING_OUT);
        lv_obj_set_size(s->ring, CARD_W + 2 * RING_OUT, CARD_H + 2 * RING_OUT);
        lv_obj_add_event_cb(s->ring, ring_event, LV_EVENT_DRAW_MAIN, (void *)(intptr_t)i);
    }
    theme_core_list(&P.list);
    P.page = theme_page_of(P.list.n, P.list.ring); /* the page with the current theme first */
    layout();
    P.timer = lv_timer_create(timer_cb, UI_REFRESH_MS, NULL);
}

static void row_value(void *ctx, char *buf, size_t n)
{
    (void)ctx;
    theme_core_active_name(buf, n);
}

SD_ROW(theme_row, .page = SD_PAGE_MAIN, .order = 400, .kind = SD_ROW_LINK, .label = "Theme", .glyph = "theme",
       .hue = UI_HUE_PINK, .value = row_value, .build_subpage = build_picker);

/* ------------------------------------------------------------------------------------------------ dbg.theme_page */

/*
 * GET dbg.theme_page (diagnostics, tests): {"themes": [id], "names": [text], "ring": uint | null, "row": text} for the
 * picker list as it is now, and what the sub-page shows: {"open": bool, "page": uint (1-based) | null, "pages": uint,
 * "slots": [text x 6] ("<id>", "hint", "more" or ""), "position": text | null}.
 */
static int get_theme_page(void *ctx, const m80_msg_t *m, m80_reply_t *r)
{
    (void)ctx;
    (void)m;
    static theme_list_t L;
    static slot_t slots[THEME_SLOTS];
    char row[THEME_NAME_MAX + 1], pos[sizeof P.position];
    if (!lvgl_port_lock(1000)) return M80_ERR_BUSY;
    theme_core_list(&L);
    theme_core_active_name(row, sizeof row);
    bool open = P.grid != NULL;
    int page = P.page, pages = theme_pages(P.list.n);
    memcpy(slots, P.slot, sizeof slots);
    memcpy(pos, P.position, sizeof pos);
    static char ids[THEME_SLOTS][UI_THEME_ID_MAX + 1];
    for (int i = 0; i < THEME_SLOTS; i++)
        snprintf(ids[i], sizeof ids[i], "%s", slots[i].role == ROLE_CARD ? P.list.e[slots[i].entry].t.id : "");
    lvgl_port_unlock();

    m80_cbor_writer_t *w = &r->w;
    m80_cbor_map_begin(w);
    m80_cbor_put_text(w, "themes");
    m80_cbor_array_begin(w);
    for (int i = 0; i < L.n; i++) m80_cbor_put_text(w, L.e[i].t.id);
    m80_cbor_array_end(w);
    m80_cbor_put_text(w, "names");
    m80_cbor_array_begin(w);
    for (int i = 0; i < L.n; i++) m80_cbor_put_text(w, L.e[i].name);
    m80_cbor_array_end(w);
    m80_cbor_put_text(w, "ring");
    if (L.ring >= 0) m80_cbor_put_uint(w, (uint64_t)L.ring);
    else m80_cbor_put_null(w);
    m80_cbor_kv_text(w, "row", row);
    m80_cbor_kv_bool(w, "open", open);
    m80_cbor_put_text(w, "page");
    if (open) m80_cbor_put_uint(w, (uint64_t)page + 1);
    else m80_cbor_put_null(w);
    m80_cbor_kv_uint(w, "pages", open ? (uint64_t)pages : 0);
    m80_cbor_put_text(w, "slots");
    m80_cbor_array_begin(w);
    for (int i = 0; i < THEME_SLOTS; i++) {
        const slot_t *s = &slots[i];
        m80_cbor_put_text(w, !open                  ? ""
                             : s->role == ROLE_CARD ? ids[i]
                             : s->role == ROLE_HINT ? "hint"
                             : s->role == ROLE_MORE ? "more"
                                                    : "");
    }
    m80_cbor_array_end(w);
    m80_cbor_put_text(w, "position");
    if (open && slots[THEME_SLOTS - 1].role == ROLE_MORE) m80_cbor_put_text(w, pos);
    else m80_cbor_put_null(w);
    m80_cbor_map_end(w);
    return 0;
}
M80_SETTING(dbg_theme_page, .key = "dbg.theme_page", .get = get_theme_page);
