/*
 * The Stats screen (design/screens/keyboard/stats.md; components: stat.md, chip.md, bar.md, hue-square.md,
 * empty-state.md): the header "SYSTEM" with the chip, then up to four stats the computer chose (the profile section
 * stats.cbor, stats_core.c / stats_esp.c), one per position from y 48 -- a stat card filled with the stat's hue
 * (theme switch tile-style `tinted`) or a stat row between hairlines with a hue square (`glyph`). With no computer
 * the empty state replaces the positions. What each position shows is stats_card_make()'s (host-tested); this file
 * draws it with the theme's tokens and type roles and repaints only what changed (stats.md "Repaint budget"):
 *
 *   a value, unit or note       its label's box (ui_label_update: only when the text changed)
 *   a bar                       the segments whose lit state changed (solid: the span between the old and new end)
 *   live <-> stale or absent    the value line, the note and the bar of that position
 *   the layout (choice, order)  the whole page, once (a full repaint, as a page change)
 *   a theme                     restyled here (UI_ON_THEME) inside the theme seam's one full repaint
 *
 * Published for GET dbg.ui as before the redesign (the link and cross-stack suites read them): the STATS texts of
 * m80_stats_format (cpu, gpu, cpu_mhz, cpu_temp, gpu_temp, mem, net_up, net_down) and stats_status ("Live from host",
 * "Waiting for host stats", "No data for <n> s", "No computer"). What the positions draw: GET dbg.stats_screen.
 */
#include <stdio.h>
#include <string.h>
#include "appstate.h"
#include "esp_timer.h"
#include "freertos/FreeRTOS.h"
#include "m80_reg.h"
#include "profile.h"
#include "stats_core.h"
#include "stats_fmt.h"
#include "stats_glyphs.h"
#include "ui_screen.h"

/* stats.md "Layout"; stat.md "Anatomy" (relative to a position) */
#define X0 16          /* the 16 px screen margin: content 448 wide */
#define CW 448
#define HDR_Y 16       /* header row y 16..40 */
#define ROWS_Y 48
#define TINT_H 96      /* tinted cards 96 high, 8 apart */
#define TINT_STEP 104
#define ROW_H 102      /* glyph rows */
#define LABEL_X 16
#define LABEL_Y 12
#define SEGMENTS 24
#define BAR_H 8
#define NET_Y 44       /* the network value line, both forms */
#define ARROW 28
#define BLOCK2_X (240 - X0) /* the second network block starts at screen x 240 */
#define EMPTY_Y 48     /* the empty state covers the content area 448 x 416 under the header */
#define EMPTY_H 416

typedef struct {
    lv_obj_t *card, *label, *note, *warn, *value, *unit, *bar;
    lv_obj_t *arrow[2], *nval[2], *nunit[2];
    ui_token_t label_tk, value_tk, nval_tk[2];
    int id;            /* stats_id_t, -1: an empty position (no card, no hairline) */
    uint8_t hue;       /* the stat's hue (ui_hue_t) */
    int vx, vy;        /* the value line's position in the card */
    bool drawn;        /* c is what the labels show */
    stats_card_t c;
    int lit, fill;     /* the bar as drawn: lit segments, solid fill px */
    bool lit_muted;
} pos_t;

static pos_t P[STATS_SHOWN_MAX];
static lv_obj_t *s_page, *s_chip_dot, *s_chip, *s_empty, *s_hero;
static int s_chip_linked = -1;
static char s_chip_text[48];
static bool s_tinted;

/* the inputs of the last refresh (the theme listener redraws from these without reading any other state) */
static stats_layout_t s_layout;
static uint32_t s_layout_gen = UINT32_MAX;
static m80_stats_t s_stats;
static uint32_t s_gen = UINT32_MAX, s_age_ms;
static int64_t s_rx_us;
static bool s_linked, s_empty_shown;
static uint32_t s_relayouts;
static char s_status[32];

static const char *const VALUE_KEYS[STATS_SHOWN_MAX] = {"stat1_value", "stat2_value", "stat3_value", "stat4_value"};
static const char *const NOTE_KEYS[STATS_SHOWN_MAX] = {"stat1_note", "stat2_note", "stat3_note", "stat4_note"};

/* ------------------------------------------------------------------------------------------------ small helpers */
static bool tinted(void) { return ui_switch(UI_SWITCH_TILE_STYLE) == UI_TILE_STYLE_TINTED; }
static bool solid(void) { return ui_switch(UI_SWITCH_BAR_STYLE) == UI_BAR_STYLE_SOLID; }

/* part 0 hue, 1 fill, 2 edge (ui_tokens.h) */
static ui_token_t hue_tk(uint8_t h, int part)
{
    if (h >= 1 && h <= 8) return (ui_token_t)(UI_TK_HUE_FIRST + (h - 1) * UI_TK_HUE_STRIDE + part);
    static const ui_token_t NEUTRAL[3] = {UI_TK_HUE_NEUTRAL, UI_TK_HUE_NEUTRAL_FILL, UI_TK_HUE_NEUTRAL_EDGE};
    return NEUTRAL[part % 3];
}

static int text_w(ui_type_t role, const char *s)
{
    lv_point_t p;
    lv_text_get_size(&p, s, ui_font(role), ui_type_info(role)->tracking, 0, LV_COORD_MAX, LV_TEXT_FLAG_NONE);
    return p.x;
}

/* Changes that invalidate only when something changes (a 250 ms refresh redraws nothing when nothing changed). */
static void set_hidden(lv_obj_t *o, bool hidden)
{
    if (hidden == lv_obj_has_flag(o, LV_OBJ_FLAG_HIDDEN)) return;
    if (hidden) lv_obj_add_flag(o, LV_OBJ_FLAG_HIDDEN);
    else lv_obj_remove_flag(o, LV_OBJ_FLAG_HIDDEN);
}

static void move(lv_obj_t *o, int x, int y)
{
    if (lv_obj_get_style_x(o, 0) != x || lv_obj_get_style_y(o, 0) != y) lv_obj_set_pos(o, x, y);
}

static void resize(lv_obj_t *o, int w, int h)
{
    if (lv_obj_get_style_width(o, 0) != w || lv_obj_get_style_height(o, 0) != h) lv_obj_set_size(o, w, h);
}

static void set_tk(lv_obj_t *o, ui_token_t *cur, ui_token_t want)
{
    if (*cur == want) return;
    lv_obj_replace_style(o, ui_style_text(*cur), ui_style_text(want), 0);
    *cur = want;
}

static void set_text(lv_obj_t *l, const char *t)
{
    if (strcmp(lv_label_get_text(l), t) != 0) lv_label_set_text(l, t);
}

static lv_area_t at(const lv_area_t *b, int x, int y, int w, int h)
{
    lv_area_t a = {b->x1 + x, b->y1 + y, b->x1 + x + w - 1, b->y1 + y + h - 1};
    return a;
}

static void fill(lv_layer_t *layer, const lv_area_t *a, ui_token_t tk, int radius, int border, ui_token_t border_tk)
{
    lv_draw_rect_dsc_t d;
    lv_draw_rect_dsc_init(&d);
    d.bg_color = ui_color(tk);
    d.bg_opa = LV_OPA_COVER;
    d.radius = radius;
    d.border_width = border;
    if (border) {
        d.border_color = ui_color(border_tk);
        d.border_opa = LV_OPA_COVER;
    }
    lv_draw_rect(layer, &d, a);
}

static const lv_image_dsc_t *glyph(const char *name)
{
    static lv_image_dsc_t dsc[4]; /* static: LVGL may key caches by the source pointer */
    const stats_glyph_t *g = stats_glyph_find(name, ARROW);
    if (!g) return NULL;
    lv_image_dsc_t *d = &dsc[(size_t)(g - STATS_GLYPHS) & 3];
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

static void draw_glyph(lv_layer_t *layer, const char *name, const lv_area_t *box, ui_token_t tk)
{
    const lv_image_dsc_t *d = glyph(name);
    if (!d) return;
    const int w = d->header.w, h = d->header.h;
    lv_area_t g = at(box, (lv_area_get_width(box) - w) / 2, (lv_area_get_height(box) - h) / 2, w, h);
    lv_draw_image_dsc_t img;
    lv_draw_image_dsc_init(&img);
    img.src = d;
    img.recolor = ui_color(tk);
    img.recolor_opa = LV_OPA_COVER;
    lv_draw_image(layer, &img, &g);
}

/* ------------------------------------------------------------------------------------------------ drawn parts */
/* tinted: the card in hue.fill, corners radius.card, no rim; glyph: the hairline at the row's top and the hue square */
static void card_draw(lv_event_t *e)
{
    const pos_t *p = lv_event_get_user_data(e);
    if (p->id < 0) return;
    lv_layer_t *layer = lv_event_get_layer(e);
    lv_area_t a;
    lv_obj_get_coords(p->card, &a);
    if (tinted()) {
        fill(layer, &a, hue_tk(p->hue, 1), ui_radius(UI_RADIUS_CARD), 0, UI_TK_LINE);
    } else {
        lv_area_t line = at(&a, 0, 0, CW, UI_SIZE_HAIRLINE);
        fill(layer, &line, UI_TK_LINE, 0, 0, UI_TK_LINE);
        lv_area_t sq = at(&a, 0, 18, 8, 8);
        fill(layer, &sq, hue_tk(p->hue, 0), 0, 0, UI_TK_LINE);
    }
}

/* bar.md: segmented (24 segments, gap 4, square ends) or solid (track and fill, corners radius.badge capped at half
 * the height); lit in the hue (muted while stale), track in color.track (glyph) or hue.edge (tinted) */
static void bar_draw(lv_event_t *e)
{
    const pos_t *p = lv_event_get_user_data(e);
    lv_layer_t *layer = lv_event_get_layer(e);
    lv_area_t a;
    lv_obj_get_coords(p->bar, &a);
    const int w = lv_area_get_width(&a);
    const ui_token_t track = tinted() ? hue_tk(p->hue, 2) : UI_TK_TRACK;
    const ui_token_t lit = p->lit_muted ? UI_TK_MUTED : hue_tk(p->hue, 0);
    if (solid()) {
        int r = ui_radius(UI_RADIUS_BADGE);
        if (r > BAR_H / 2) r = BAR_H / 2;
        lv_area_t t = at(&a, 0, 0, w, BAR_H);
        fill(layer, &t, track, r, 0, track);
        if (p->fill > 0) {
            lv_area_t f = at(&a, 0, 0, p->fill, BAR_H);
            fill(layer, &f, lit, r, 0, lit);
        }
        return;
    }
    for (int k = 0; k < SEGMENTS; k++) {
        int x0, x1;
        stats_bar_segment(k, SEGMENTS, w, &x0, &x1);
        lv_area_t s = at(&a, x0, 0, x1 - x0, BAR_H);
        fill(layer, &s, k < p->lit ? lit : track, 0, 0, track);
    }
}

/* a network arrow: up in orange, down in teal; muted while stale or without its value */
static void arrow_draw(lv_event_t *e)
{
    const pos_t *p = lv_event_get_user_data(e);
    lv_obj_t *o = lv_event_get_current_target(e);
    const int i = (int)(intptr_t)lv_obj_get_user_data(o);
    const stats_net_t *v = i ? &p->c.down : &p->c.up;
    const bool live = p->drawn && p->c.look == STATS_LOOK_LIVE && !v->absent;
    lv_area_t a;
    lv_obj_get_coords(o, &a);
    draw_glyph(lv_event_get_layer(e), i ? "arrdn" : "arrup", &a,
               live ? hue_tk(i ? UI_HUE_TEAL : UI_HUE_ORANGE, 0) : UI_TK_MUTED);
}

/* empty-state.md: the hero tile in surface with a 1 px line rim, corners radius.tile, the glyph in text-2 */
static void hero_draw(lv_event_t *e)
{
    lv_layer_t *layer = lv_event_get_layer(e);
    lv_area_t a;
    lv_obj_get_coords(s_hero, &a);
    fill(layer, &a, UI_TK_SURFACE, ui_radius(UI_RADIUS_TILE), UI_SIZE_HAIRLINE, UI_TK_LINE);
    draw_glyph(layer, "monitor", &a, UI_TK_TEXT_2);
}

/* ------------------------------------------------------------------------------------------------ the chip */
static void computer_name(char *buf, size_t n)
{
    char prof[49] = "", host[64] = "";
    if (!profile_active_name(prof, sizeof prof)) prof[0] = 0;
    appstate_get_host_name(host, sizeof host);
    snprintf(buf, n, "%s", prof[0] ? prof : host[0] ? host : "Computer");
}

/* the chip's text: the computer's name in uppercase while linked, else "NO COMPUTER" (refresh only: reads the profile
 * and appstate) */
static void chip_text(bool linked, char *text, size_t n)
{
    if (!linked) {
        snprintf(text, n, "NO COMPUTER");
        return;
    }
    char name[48];
    computer_name(name, sizeof name);
    size_t i = 0;
    for (; name[i] && i + 1 < n; i++) text[i] = (name[i] >= 'a' && name[i] <= 'z') ? (char)(name[i] - 32) : name[i];
    text[i] = 0;
}

static char s_chip_want[48];

/* chip.md, header row: the dot (ok linked, off no computer), 8 px, the name, right edge at x 464 */
static void chip_draw(bool linked)
{
    if ((int)linked != s_chip_linked) {
        lv_obj_replace_style(s_chip_dot, ui_style_bg(s_chip_linked == 1 ? UI_TK_OK : UI_TK_OFF),
                             ui_style_bg(linked ? UI_TK_OK : UI_TK_OFF), 0);
        s_chip_linked = linked;
    }
    if (strcmp(s_chip_want, s_chip_text) == 0) return;
    snprintf(s_chip_text, sizeof s_chip_text, "%s", s_chip_want);
    /* maximum width: 448 minus the label minus 16 (and the dot with its gap); a longer name ends with "..." */
    const int max = CW - text_w(UI_TYPE_MONO_S, "SYSTEM") - UI_SPACE_4 - 8 - UI_SPACE_2;
    const int w = text_w(UI_TYPE_MONO_S, s_chip_text);
    const int lw = w < max ? w + ui_type_info(UI_TYPE_MONO_S)->tracking : max;
    lv_obj_set_width(s_chip, lw);
    lv_label_set_text(s_chip, s_chip_text);
    move(s_chip, X0 + CW - lw, HDR_Y + 2);
    move(s_chip_dot, X0 + CW - lw - UI_SPACE_2 - 8, HDR_Y + 8);
}

/* ------------------------------------------------------------------------------------------------ positions */
static void place(int k)
{
    pos_t *p = &P[k];
    const bool t = s_tinted;
    move(p->card, X0, ROWS_Y + k * (t ? TINT_STEP : ROW_H));
    resize(p->card, CW, t ? TINT_H : ROW_H);
    move(p->label, LABEL_X, LABEL_Y);
    set_tk(p->label, &p->label_tk, t ? hue_tk(p->hue, 0) : UI_TK_MUTED);
    p->vx = t ? 16 : 0;
    p->vy = t ? 32 : 36;
    move(p->value, p->vx, p->vy);
    move(p->bar, t ? 16 : 0, t ? 76 : 80);
    resize(p->bar, t ? CW - 32 : CW, BAR_H);
    for (int i = 0; i < 2; i++) move(p->arrow[i], i ? BLOCK2_X : p->vx, NET_Y + (44 - ARROW) / 2);
    p->drawn = false;
}

/* the unit after the value, on the same baseline: 4 px (stat.md), 12 in a network block (the reference renders the
 * value-unit gap of a network block as its 8 px flex gap plus the unit's 4 px margin: design/reference/keyboard/kb.css
 * .stat-v .nv; stat.md's text says 4 -- the approved images are followed). The value's box as the design measures it
 * ends after the value's last letter spacing, which LVGL leaves out of the label's width. */
static int unit_dy(void)
{
    const lv_font_t *v = ui_font(UI_TYPE_NUM_L), *u = ui_font(UI_TYPE_MONO_M);
    return (lv_font_get_line_height(v) - v->base_line) - (lv_font_get_line_height(u) - u->base_line);
}

static int after_value(int x, const char *value, int gap)
{
    return x + text_w(UI_TYPE_NUM_L, value) + ui_type_info(UI_TYPE_NUM_L)->tracking + gap;
}

static void bar_update(pos_t *p, const stats_card_t *c, bool force)
{
    const int w = s_tinted ? CW - 32 : CW;
    const int lit = stats_bar_lit(c->num, c->den, SEGMENTS), f = stats_bar_fill(c->num, c->den, w, BAR_H);
    const bool muted = c->look == STATS_LOOK_STALE;
    if (force || muted != p->lit_muted) {
        lv_obj_invalidate(p->bar);
    } else if (solid() && f != p->fill) {
        lv_area_t a;
        lv_obj_get_coords(p->bar, &a);
        const int lo = (f < p->fill ? f : p->fill) - BAR_H, hi = (f < p->fill ? p->fill : f) + BAR_H;
        lv_area_t r = at(&a, lo < 0 ? 0 : lo, 0, (hi > w ? w : hi) - (lo < 0 ? 0 : lo), BAR_H);
        lv_obj_invalidate_area(p->bar, &r);
    } else if (!solid() && lit != p->lit) {
        lv_area_t a;
        lv_obj_get_coords(p->bar, &a);
        int x0, x1, y0, y1;
        stats_bar_segment(lit < p->lit ? lit : p->lit, SEGMENTS, w, &x0, &y0);
        stats_bar_segment((lit < p->lit ? p->lit : lit) - 1, SEGMENTS, w, &y1, &x1);
        lv_area_t r = at(&a, x0, 0, x1 - x0, BAR_H);
        lv_obj_invalidate_area(p->bar, &r);
    }
    p->lit = lit;
    p->fill = f;
    p->lit_muted = muted;
}

static void card_update(int k, const stats_card_t *c, bool force)
{
    pos_t *p = &P[k];
    force |= !p->drawn;
    const bool net = c->id == STATS_NET;
    const ui_token_t vtk = c->look == STATS_LOOK_LIVE ? UI_TK_TEXT : UI_TK_MUTED;
    if (force || p->c.id != c->id) set_text(p->label, c->label);

    set_hidden(p->value, net);
    set_hidden(p->unit, net || !c->unit[0]);
    set_hidden(p->bar, net);
    for (int i = 0; i < 2; i++) {
        set_hidden(p->arrow[i], !net);
        set_hidden(p->nval[i], !net);
    }
    if (!net) {
        set_tk(p->value, &p->value_tk, vtk);
        ui_label_update(p->value, c->value, NULL);
        set_text(p->unit, c->unit);
        if (c->unit[0]) move(p->unit, after_value(p->vx, c->value, UI_SPACE_1), p->vy + unit_dy());
        for (int i = 0; i < 2; i++) set_hidden(p->nunit[i], true);
        bar_update(p, c, force);
    } else {
        for (int i = 0; i < 2; i++) {
            const stats_net_t *v = i ? &c->down : &c->up, *was = i ? &p->c.down : &p->c.up;
            const int x = (i ? BLOCK2_X : p->vx) + ARROW + UI_SPACE_2;
            set_tk(p->nval[i], &p->nval_tk[i], c->look == STATS_LOOK_LIVE && !v->absent ? UI_TK_TEXT : UI_TK_MUTED);
            ui_label_update(p->nval[i], v->value, NULL);
            move(p->nval[i], x, NET_Y);
            set_text(p->nunit[i], v->unit);
            set_hidden(p->nunit[i], !v->unit[0]);
            if (v->unit[0]) move(p->nunit[i], after_value(x, v->value, UI_SPACE_2 + UI_SPACE_1), NET_Y + unit_dy());
            if (force || c->look != p->c.look || v->absent != was->absent) lv_obj_invalidate(p->arrow[i]);
        }
    }

    ui_label_update(p->note, c->note, NULL);
    set_hidden(p->note, !c->note[0]);
    const int right = s_tinted ? CW - 16 : CW;
    const int nx = right - (text_w(UI_TYPE_MONO_S, c->note) + ui_type_info(UI_TYPE_MONO_S)->tracking);
    move(p->note, nx, LABEL_Y);
    set_hidden(p->warn, !c->warn);
    if (c->warn) move(p->warn, nx - UI_SPACE_2 - 8, LABEL_Y + 6);

    p->c = *c;
    p->drawn = true;
}

/* ------------------------------------------------------------------------------------------------ dbg.stats_screen */
static portMUX_TYPE s_dbg_mux = portMUX_INITIALIZER_UNLOCKED;
static struct {
    bool empty, linked, tinted;
    char chip[48];
    uint32_t relayouts;
    uint8_t n;
    stats_card_t card[STATS_SHOWN_MAX];
    int lit[STATS_SHOWN_MAX], fill[STATS_SHOWN_MAX];
} s_dbg;

static void dbg_publish(void)
{
    portENTER_CRITICAL(&s_dbg_mux);
    s_dbg.empty = s_empty_shown;
    s_dbg.linked = s_linked;
    s_dbg.tinted = s_tinted;
    memcpy(s_dbg.chip, s_chip_text, sizeof s_dbg.chip);
    s_dbg.relayouts = s_relayouts;
    s_dbg.n = s_layout.n;
    for (int k = 0; k < STATS_SHOWN_MAX; k++) {
        s_dbg.card[k] = P[k].c;
        s_dbg.lit[k] = P[k].lit;
        s_dbg.fill[k] = P[k].fill;
    }
    portEXIT_CRITICAL(&s_dbg_mux);
}

static void put_net(m80_cbor_writer_t *w, const char *key, const stats_net_t *v)
{
    m80_cbor_put_text(w, key);
    m80_cbor_array_begin(w);
    m80_cbor_put_text(w, v->value);
    m80_cbor_put_text(w, v->unit);
    m80_cbor_array_end(w);
}

/*
 * GET dbg.stats_screen (diagnostics, tests): what the Stats screen draws now --
 *   {"state": "rows" | "empty", "linked": bool, "chip": text, "tile": "tinted" | "glyph", "relayouts": uint,
 *    "cards": [{"id", "label", "look": "live" | "stale" | "absent", "value", "unit", "note", "warn": bool,
 *               "lit": segments, "fill": px} (network: "up" / "down": [value, unit] in place of value and unit)]}
 */
static int get_screen(void *ctx, const m80_msg_t *m, m80_reply_t *r)
{
    (void)ctx;
    (void)m;
    static const char *const LOOK[] = {"live", "stale", "absent"};
    static __typeof__(s_dbg) d;
    portENTER_CRITICAL(&s_dbg_mux);
    d = s_dbg;
    portEXIT_CRITICAL(&s_dbg_mux);
    m80_cbor_writer_t *w = &r->w;
    m80_cbor_map_begin(w);
    m80_cbor_kv_text(w, "state", d.empty ? "empty" : "rows");
    m80_cbor_kv_bool(w, "linked", d.linked);
    m80_cbor_kv_text(w, "chip", d.chip);
    m80_cbor_kv_text(w, "tile", d.tinted ? "tinted" : "glyph");
    m80_cbor_kv_uint(w, "relayouts", d.relayouts);
    m80_cbor_put_text(w, "cards");
    m80_cbor_array_begin(w);
    for (int k = 0; k < d.n && k < STATS_SHOWN_MAX; k++) {
        const stats_card_t *c = &d.card[k];
        m80_cbor_map_begin(w);
        m80_cbor_kv_text(w, "id", stats_id_name(c->id));
        m80_cbor_kv_text(w, "label", c->label ? c->label : "");
        m80_cbor_kv_text(w, "look", LOOK[c->look % 3]);
        if (c->id == STATS_NET) {
            put_net(w, "up", &c->up);
            put_net(w, "down", &c->down);
        } else {
            m80_cbor_kv_text(w, "value", c->value);
            m80_cbor_kv_text(w, "unit", c->unit);
            m80_cbor_kv_uint(w, "lit", (uint64_t)d.lit[k]);
            m80_cbor_kv_uint(w, "fill", (uint64_t)d.fill[k]);
        }
        m80_cbor_kv_text(w, "note", c->note);
        m80_cbor_kv_bool(w, "warn", c->warn);
        m80_cbor_map_end(w);
    }
    m80_cbor_array_end(w);
    m80_cbor_map_end(w);
    return 0;
}
M80_SETTING(stats_dbg_screen, .key = "dbg.stats_screen", .get = get_screen);

/* ------------------------------------------------------------------------------------------------ drawing */
static void relayout(void)
{
    s_tinted = tinted();
    for (int k = 0; k < STATS_SHOWN_MAX; k++) {
        pos_t *p = &P[k];
        p->id = k < s_layout.n ? s_layout.shown[k] : -1;
        stats_card_t c;
        stats_card_make(p->id < 0 ? STATS_CPU : p->id, NULL, 0, 0, 1, &c);
        p->hue = c.hue;
        place(k);
    }
    s_relayouts++;
}

/* everything from the inputs of the last refresh */
static void draw_all(bool force)
{
    chip_draw(s_linked);
    const bool empty = !s_linked;
    if (empty != s_empty_shown) force = true;
    s_empty_shown = empty;
    set_hidden(s_empty, !empty);
    const uint32_t stale = stats_stale_ms(s_layout.interval_ms);
    for (int k = 0; k < STATS_SHOWN_MAX; k++) {
        pos_t *p = &P[k];
        set_hidden(p->card, empty || p->id < 0);
        if (empty || p->id < 0) continue;
        stats_card_t c;
        stats_card_make(p->id, &s_stats, s_gen, s_age_ms, stale, &c);
        card_update(k, &c, force);
    }
    dbg_publish();
}

static void publish(const m80_stats_t *s)
{
    m80_stats_text_t t;
    m80_stats_format(s, &t);
    appstate_set_ui_text("cpu", t.cpu);
    appstate_set_ui_text("gpu", t.gpu);
    appstate_set_ui_text("cpu_mhz", t.cpu_mhz);
    appstate_set_ui_text("cpu_temp", t.cpu_temp);
    appstate_set_ui_text("gpu_temp", t.gpu_temp);
    appstate_set_ui_text("mem", t.mem);
    appstate_set_ui_text("net_up", t.net_up);
    appstate_set_ui_text("net_down", t.net_down);
}

static void status(void)
{
    char st[32];
    if (!s_linked) snprintf(st, sizeof st, "No computer");
    else if (!s_gen) snprintf(st, sizeof st, "Waiting for host stats");
    else if (s_age_ms >= stats_stale_ms(s_layout.interval_ms))
        snprintf(st, sizeof st, "No data for %u s", (unsigned)(s_age_ms / 1000));
    else snprintf(st, sizeof st, "Live from host");
    if (strcmp(st, s_status) != 0) {
        snprintf(s_status, sizeof s_status, "%s", st);
        appstate_set_ui_text("stats_status", st);
    }
}

static void refresh(void)
{
    if (!s_page) return;
    stats_layout_t l;
    const uint32_t lg = stats_store_get(&l);
    bool force = false;
    if (lg != s_layout_gen || tinted() != s_tinted) {
        const bool first = s_layout_gen == UINT32_MAX;
        s_layout = l;
        s_layout_gen = lg;
        relayout();
        if (!first) lv_obj_invalidate(s_page); /* a new layout: one full repaint */
        force = true;
    }
    const uint32_t gen = appstate_get_stats(&s_stats);
    const int64_t now = esp_timer_get_time();
    if (gen != s_gen) {
        s_gen = gen;
        s_rx_us = now;
        publish(&s_stats);
    }
    const int64_t age = (now - s_rx_us) / 1000;
    s_age_ms = age < 0 ? 0 : age > UINT32_MAX ? UINT32_MAX : (uint32_t)age;
    s_linked = appstate_linked();
    chip_text(s_linked, s_chip_want, sizeof s_chip_want);
    draw_all(force);
    status();
}

/* theme listener (LVGL lock held, maybe on the link task): the tile style moves the positions and recolours the
 * labels; drawn from the last refresh's inputs, inside the seam's one full repaint */
static void stats_restyle(const ui_theme_t *t)
{
    (void)t;
    if (!s_page || s_layout_gen == UINT32_MAX) return;
    if (tinted() != s_tinted) relayout();
    draw_all(true);
}
UI_ON_THEME(stats_restyle, 1000, stats_restyle);

/* ------------------------------------------------------------------------------------------------ the screen */
static lv_obj_t *box(lv_obj_t *parent, int w, int h)
{
    lv_obj_t *o = ui_box(parent);
    lv_obj_set_size(o, w, h);
    return o;
}

static lv_obj_t *dot(lv_obj_t *parent, ui_token_t tk)
{
    lv_obj_t *d = box(parent, 8, 8);
    lv_obj_set_style_radius(d, LV_RADIUS_CIRCLE, 0);
    lv_obj_add_style(d, ui_style_bg(tk), 0);
    return d;
}

static void create(lv_obj_t *page)
{
    s_page = page;
    lv_obj_t *hdr = ui_label(page, ui_font(UI_TYPE_MONO_S), UI_TK_MUTED, "SYSTEM");
    lv_obj_set_pos(hdr, X0, HDR_Y + 2); /* the 20 px line centred in the 24 px header row */
    ui_label_key(hdr, "stats_title");
    s_chip_dot = dot(page, UI_TK_OFF);
    s_chip = ui_label(page, ui_font(UI_TYPE_MONO_S), UI_TK_MUTED, "");
    lv_label_set_long_mode(s_chip, LV_LABEL_LONG_DOT);
    lv_obj_set_height(s_chip, lv_font_get_line_height(ui_font(UI_TYPE_MONO_S)));
    ui_label_key(s_chip, "stats_chip");

    for (int k = 0; k < STATS_SHOWN_MAX; k++) {
        pos_t *p = &P[k];
        p->id = -1;
        p->card = ui_box(page);
        lv_obj_add_event_cb(p->card, card_draw, LV_EVENT_DRAW_MAIN, p);
        p->label = ui_label(p->card, ui_font(UI_TYPE_MONO_S), UI_TK_MUTED, "");
        p->label_tk = UI_TK_MUTED;
        p->note = ui_label(p->card, ui_font(UI_TYPE_MONO_S), UI_TK_MUTED, "");
        ui_label_key(p->note, NOTE_KEYS[k]);
        p->warn = dot(p->card, UI_TK_WARN);
        lv_obj_add_flag(p->warn, LV_OBJ_FLAG_HIDDEN);
        p->value = ui_label(p->card, ui_font(UI_TYPE_NUM_L), UI_TK_TEXT, "");
        p->value_tk = UI_TK_TEXT;
        ui_label_key(p->value, VALUE_KEYS[k]);
        p->unit = ui_label(p->card, ui_font(UI_TYPE_MONO_M), UI_TK_MUTED, "");
        p->bar = box(p->card, CW, BAR_H);
        lv_obj_add_event_cb(p->bar, bar_draw, LV_EVENT_DRAW_MAIN, p);
        for (int i = 0; i < 2; i++) {
            p->arrow[i] = box(p->card, ARROW, ARROW);
            lv_obj_set_user_data(p->arrow[i], (void *)(intptr_t)i);
            lv_obj_add_event_cb(p->arrow[i], arrow_draw, LV_EVENT_DRAW_MAIN, p);
            p->nval[i] = ui_label(p->card, ui_font(UI_TYPE_NUM_L), UI_TK_TEXT, "");
            p->nval_tk[i] = UI_TK_TEXT;
            p->nunit[i] = ui_label(p->card, ui_font(UI_TYPE_MONO_M), UI_TK_MUTED, "");
        }
        lv_obj_add_flag(p->card, LV_OBJ_FLAG_HIDDEN);
    }

    /* the no-computer empty state (empty-state.md): screen positions, block centred on x 240 */
    s_empty = box(page, CW, EMPTY_H);
    lv_obj_set_pos(s_empty, X0, EMPTY_Y);
    s_hero = box(s_empty, 72, 72);
    lv_obj_set_pos(s_hero, 204 - X0, 170 - EMPTY_Y);
    lv_obj_add_event_cb(s_hero, hero_draw, LV_EVENT_DRAW_MAIN, NULL);
    lv_obj_t *title = ui_label(s_empty, ui_font(UI_TYPE_TEXT_M), UI_TK_TEXT, "No computer connected");
    lv_obj_set_width(title, CW);
    lv_obj_set_style_text_align(title, LV_TEXT_ALIGN_CENTER, 0);
    lv_obj_set_pos(title, 0, 258 - EMPTY_Y);
    ui_label_key(title, "stats_empty");
    lv_obj_t *hint = ui_label(s_empty, ui_font(UI_TYPE_MONO_S), UI_TK_MUTED, "STATS COME FROM THE COMPUTER");
    lv_obj_set_width(hint, CW);
    lv_obj_set_style_text_align(hint, LV_TEXT_ALIGN_CENTER, 0);
    lv_obj_set_pos(hint, 0, 290 - EMPTY_Y);
    lv_obj_add_flag(s_empty, LV_OBJ_FLAG_HIDDEN);
    s_empty_shown = false;
    refresh();
}

UI_SCREEN(stats,
    .order = UI_ORDER_STATS,
    .name = "stats",
    .title = "Stats",
    .icon = LV_SYMBOL_CHARGE,
    .create = create,
    .refresh = refresh);
