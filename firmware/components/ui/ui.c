#include <string.h>
#include "ui.h"
#include "ui_screen.h"
#include "ui_internal.h"
#include "appstate.h"
#include "esp_log.h"
#include "esp_lvgl_port.h"

static const char *TAG = "ui";

/* Every UI_SCREEN registration, sorted by (order, name); SCREENS[] is the shown prefix, fixed by ui_init(). */
static ui_screen_t *s_registered;
static const ui_screen_t *SCREENS[UI_MAX_SCREENS];
static size_t N_SCREENS;

static lv_obj_t *s_root; /* pager + navigation (ui_nav.c): what the display offset moves; NULL until ui_init() */
static lv_obj_t *s_pager;
static lv_obj_t *s_pages[UI_MAX_SCREENS];
static int s_active = -1;

void ui_screen_register(ui_screen_t *s)
{
    ui_screen_t **p = &s_registered;
    while (*p && ((*p)->order < s->order || ((*p)->order == s->order && strcmp((*p)->name, s->name) <= 0)))
        p = &(*p)->next;
    s->next = *p;
    *p = s;
}

/* ------------------------------------------------------------------ helpers shared with the screens */
/* The labels published under a key (ui_label_update), for GET dbg.type: which font each one draws with. */
#define MAX_KEYED 32
static struct {
    const char *key;
    lv_obj_t *label;
} s_keyed[MAX_KEYED];
static size_t s_n_keyed;

void ui_label_key(lv_obj_t *label, const char *key)
{
    for (size_t i = 0; i < s_n_keyed; i++)
        if (strcmp(s_keyed[i].key, key) == 0) {
            s_keyed[i].label = label;
            return;
        }
    if (s_n_keyed < MAX_KEYED) {
        s_keyed[s_n_keyed].key = key; /* (keys are string literals) */
        s_keyed[s_n_keyed++].label = label;
    }
}

void ui_label_update(lv_obj_t *label, const char *text, const char *key)
{
    if (strcmp(lv_label_get_text(label), text) != 0) lv_label_set_text(label, text);
    if (key) {
        appstate_set_ui_text(key, text);
        ui_label_key(label, key);
    }
}

lv_obj_t *ui_box(lv_obj_t *parent)
{
    lv_obj_t *o = lv_obj_create(parent);
    lv_obj_remove_style_all(o);
    lv_obj_remove_flag(o, LV_OBJ_FLAG_SCROLLABLE);
    lv_obj_remove_flag(o, LV_OBJ_FLAG_CLICKABLE);
    return o;
}

lv_obj_t *ui_label(lv_obj_t *parent, const lv_font_t *font, ui_token_t tk, const char *text)
{
    lv_obj_t *l = lv_label_create(parent);
    int role = ui_font_role_of(font);
    if (role >= 0) lv_obj_add_style(l, ui_style_type((ui_type_t)role), 0); /* face + tracking, follows the typeface */
    else lv_obj_set_style_text_font(l, font, 0);
    lv_obj_add_style(l, ui_style_text(tk), 0);
    lv_label_set_text(l, text);
    return l;
}

/* ------------------------------------------------------------------ dbg.* keys (control GET/SET) */
int ui_get_text_setting(void *ctx, const m80_msg_t *m, m80_reply_t *r)
{
    (void)m;
    char val[48] = "";
    appstate_get_ui_text((const char *)ctx, val, sizeof val);
    m80_cbor_put_text(&r->w, val);
    return 0;
}

/* SET dbg.screen <name>: show that screen on the next refresh (unknown names are ignored there). */
static int set_screen(void *ctx, const m80_msg_t *m, m80_cbor_item_t value, m80_reply_t *r)
{
    (void)ctx;
    (void)m;
    (void)r;
    char name[16];
    if (!m80_cbor_get_text_buf(value, name, sizeof name)) return M80_ERR_BAD_PAYLOAD;
    appstate_request_screen(name);
    return 0;
}
M80_SETTING(dbg_screen, .key = "dbg.screen", .get = ui_get_text_setting, .set = set_screen, .ctx = (void *)"screen");

/* GET dbg.ui: everything the UI currently shows, as published by the screens. */
static int get_ui(void *ctx, const m80_msg_t *m, m80_reply_t *r)
{
    (void)ctx;
    (void)m;
    m80_cbor_map_begin(&r->w);
    char kk[16], vv[48];
    for (size_t i = 0; appstate_ui_text_at(i, kk, sizeof kk, vv, sizeof vv); i++) m80_cbor_kv_text(&r->w, kk, vv);
    m80_cbor_map_end(&r->w);
    return 0;
}
M80_SETTING(dbg_ui, .key = "dbg.ui", .get = get_ui);

/*
 * GET dbg.type: the type roles as drawn now (ui_fonts.h) --
 *   {"typeface": uint (in effect),
 *    "roles": {"<role>": {"font": "<asset id>", "line": px, "base": px, "ls": px, "digits": [advance of "0".."9"],
 *                         "colon": px, "shy": px (U+00AD; -1 if not in the font)}, ...},
 *    "labels": {"<key>": ["<asset id>", letter spacing px], ...}}   (every label published with ui_label_update)
 * read from the role fonts and the labels themselves (LVGL), not from the role table, so a role or a label that
 * draws with another font than intended shows here. LVGL lock: the reply is a consistent snapshot.
 */
static int glyph_w(const lv_font_t *f, uint32_t cp)
{
    lv_font_glyph_dsc_t g;
    return lv_font_get_glyph_dsc(f, &g, cp, 0) ? (int)g.adv_w : -1;
}

static int get_type(void *ctx, const m80_msg_t *m, m80_reply_t *r)
{
    (void)ctx;
    (void)m;
    const bool locked = s_root != NULL; /* (before ui_init there is no LVGL lock to take, and no label) */
    if (locked && !lvgl_port_lock(1000)) return M80_ERR_BUSY;
    m80_cbor_writer_t *w = &r->w;
    m80_cbor_map_begin(w);
    m80_cbor_kv_uint(w, "typeface", ui_type_typeface());
    m80_cbor_put_text(w, "roles");
    m80_cbor_map_begin(w);
    for (int i = 0; i < UI_TYPE_COUNT; i++) {
        const lv_font_t *f = ui_font((ui_type_t)i);
        lv_style_value_t ls = {0};
        lv_style_get_prop(ui_style_type((ui_type_t)i), LV_STYLE_TEXT_LETTER_SPACE, &ls);
        m80_cbor_put_text(w, ui_type_info((ui_type_t)i)->name);
        m80_cbor_map_begin(w);
        m80_cbor_kv_text(w, "font", ui_font_asset_name((ui_font_asset_t)ui_font_asset_of(f)));
        m80_cbor_kv_uint(w, "line", (uint64_t)lv_font_get_line_height(f));
        m80_cbor_kv_int(w, "base", f->base_line);
        m80_cbor_kv_int(w, "ls", ls.num);
        m80_cbor_put_text(w, "digits");
        m80_cbor_array_begin(w);
        for (uint32_t c = '0'; c <= '9'; c++) m80_cbor_put_int(w, glyph_w(f, c));
        m80_cbor_array_end(w);
        m80_cbor_kv_int(w, "colon", glyph_w(f, ':'));
        m80_cbor_kv_int(w, "shy", glyph_w(f, 0x00AD));
        m80_cbor_map_end(w);
    }
    m80_cbor_map_end(w);
    m80_cbor_put_text(w, "labels");
    m80_cbor_map_begin(w);
    for (size_t i = 0; i < s_n_keyed; i++) {
        lv_obj_t *l = s_keyed[i].label;
        m80_cbor_put_text(w, s_keyed[i].key);
        m80_cbor_array_begin(w);
        m80_cbor_put_text(w, ui_font_asset_name((ui_font_asset_t)ui_font_asset_of(lv_obj_get_style_text_font(l, 0))));
        m80_cbor_put_int(w, lv_obj_get_style_text_letter_space(l, 0));
        m80_cbor_array_end(w);
    }
    m80_cbor_map_end(w);
    m80_cbor_map_end(w);
    if (locked) lvgl_port_unlock();
    return 0;
}
M80_SETTING(dbg_type, .key = "dbg.type", .get = get_type);

/* ------------------------------------------------------------------ display layer (ui.h) */
static int32_t s_off_x, s_off_y;
static bool s_paused;
static lv_obj_t *s_chrome[UI_MAX_CHROME];
static size_t s_n_chrome;
static bool s_chrome_hidden;

void ui_display_set_offset(int32_t dx, int32_t dy)
{
    if (!s_root || (dx == s_off_x && dy == s_off_y)) return;
    s_off_x = dx;
    s_off_y = dy;
    lv_obj_set_style_translate_x(s_root, dx, 0); /* invalidates the old and the new area */
    lv_obj_set_style_translate_y(s_root, dy, 0);
}

void ui_display_get_offset(int32_t *dx, int32_t *dy)
{
    *dx = s_off_x;
    *dy = s_off_y;
}

void ui_display_pause(bool paused)
{
    lv_display_t *d = lv_display_get_default();
    if (!d || paused == s_paused) return;
    s_paused = paused;
    lv_display_enable_invalidation(d, !paused); /* a counter in LVGL: always balanced here */
    if (!paused) lv_obj_invalidate(lv_display_get_screen_active(d)); /* every layer, the whole screen */
    ESP_LOGI(TAG, "rendering %s", paused ? "paused" : "resumed");
}

bool ui_display_paused(void) { return s_paused; }

void ui_display_set_covered(bool covered)
{
    if (!s_root || covered == lv_obj_has_flag(s_root, LV_OBJ_FLAG_HIDDEN)) return;
    if (covered) lv_obj_add_flag(s_root, LV_OBJ_FLAG_HIDDEN);
    else lv_obj_remove_flag(s_root, LV_OBJ_FLAG_HIDDEN);
}

bool ui_display_covered(void) { return s_root && lv_obj_has_flag(s_root, LV_OBJ_FLAG_HIDDEN); }

void ui_chrome_add(lv_obj_t *obj)
{
    if (s_n_chrome < UI_MAX_CHROME) s_chrome[s_n_chrome++] = obj;
    if (s_chrome_hidden) lv_obj_add_flag(obj, LV_OBJ_FLAG_HIDDEN);
}

/* The page indicator and the navigation strip follow the chrome too (ui_nav.c: the indicator shows with it, the strip
 * closes when it hides); they are not in this list. */
void ui_chrome_set_hidden(bool hidden)
{
    if (hidden == s_chrome_hidden) return;
    s_chrome_hidden = hidden;
    for (size_t i = 0; i < s_n_chrome; i++) {
        if (hidden) lv_obj_add_flag(s_chrome[i], LV_OBJ_FLAG_HIDDEN);
        else lv_obj_remove_flag(s_chrome[i], LV_OBJ_FLAG_HIDDEN);
    }
    ui_nav_chrome_changed(hidden);
}

bool ui_chrome_hidden(void) { return s_chrome_hidden; }

/* ------------------------------------------------------------------ pager */
static int active_index(void)
{
    if (!s_pager) return 0;
    lv_obj_t *t = lv_tileview_get_tile_active(s_pager);
    for (size_t i = 0; i < N_SCREENS; i++)
        if (s_pages[i] == t) return (int)i;
    return 0;
}

/* A shown object on `layer` that spans the whole display: a Settings sub-page or confirmation, a feature's full-screen
 * frame (dbg.home's widget panel), protect's ambient and refresh overlays (lv_layer_top), the start-up screen and its
 * restart look (lv_layer_sys). A toast or the level bar does not cover the page. */
static bool layer_covers(lv_obj_t *layer)
{
    if (!layer) return false;
    const int32_t w = lv_display_get_horizontal_resolution(NULL), h = lv_display_get_vertical_resolution(NULL);
    const uint32_t n = lv_obj_get_child_count(layer);
    for (uint32_t i = 0; i < n; i++) {
        lv_obj_t *c = lv_obj_get_child(layer, (int32_t)i);
        if (lv_obj_has_flag(c, LV_OBJ_FLAG_HIDDEN)) continue;
        lv_area_t a;
        lv_obj_get_coords(c, &a);
        if (a.x1 <= 0 && a.y1 <= 0 && a.x2 >= w - 1 && a.y2 >= h - 1) return true;
    }
    return false;
}

bool ui_pager_page_shown(void)
{
    if (!s_pager || !N_SCREENS || s_paused || ui_display_covered()) return false;
    return !layer_covers(lv_layer_top()) && !layer_covers(lv_layer_sys());
}

bool ui_home_shown(void)
{
    if (!ui_pager_page_shown() || lv_obj_is_scrolling(s_pager)) return false;
    return strcmp(SCREENS[active_index()]->name, "home") == 0;
}

int ui_pager_active(void) { return active_index(); }

const ui_screen_t *ui_pager_screen(int i) { return i >= 0 && i < (int)N_SCREENS ? SCREENS[i] : NULL; }

lv_obj_t *ui_pager_obj(void) { return s_pager; }

static void sync_active(void)
{
    int idx = active_index();
    if (idx == s_active) return;
    s_active = idx;
    appstate_set_ui_text("screen", SCREENS[idx]->name);
    ESP_LOGI(TAG, "screen: %s", SCREENS[idx]->name);
    ui_nav_page_changed();
}

/* A page change is a cut (design/patterns/navigation.md): the new page in one full repaint, never a slide. */
void ui_pager_cut(int idx)
{
    if (!s_pager || idx < 0 || idx >= (int)N_SCREENS) return;
    ui_nav_cutting(true);
    lv_tileview_set_tile_by_index(s_pager, (uint32_t)idx, 0, LV_ANIM_OFF);
    ui_nav_cutting(false);
    sync_active();
}

static void on_page_changed(lv_event_t *e)
{
    (void)e;
    sync_active();
}

static void refresh_cb(lv_timer_t *t)
{
    (void)t;
    char req[16];
    if (appstate_take_screen_request(req, sizeof req)) {
        for (size_t i = 0; i < N_SCREENS; i++)
            if (strcmp(req, SCREENS[i]->name) == 0) ui_pager_cut((int)i);
    }
    sync_active();
    for (size_t i = 0; i < N_SCREENS; i++) SCREENS[i]->refresh();
    ui_nav_refresh(); /* after the screens: a page that entered a sub-page, an overlay that came up */
}

void ui_init(lv_display_t *disp)
{
    N_SCREENS = 0;
    for (const ui_screen_t *s = s_registered; s; s = s->next) {
        if (N_SCREENS < UI_MAX_SCREENS) SCREENS[N_SCREENS++] = s;
        else ESP_LOGE(TAG, "screen %s skipped: more than %d screens", s->name, UI_MAX_SCREENS);
    }

    /* the ui theme styles the screen (bg, text) and every widget below from the token table (ui_theme.c); the
     * screen's bg is also what the pixel-shift margin shows */
    ui_theme_lvgl_init(disp);
    lv_obj_t *scr = lv_display_get_screen_active(disp);
    lv_obj_remove_flag(scr, LV_OBJ_FLAG_SCROLLABLE);

    /* transparent full-screen container: the display offset (pixel shift) translates it, with everything in it */
    s_root = ui_box(scr);
    lv_obj_set_size(s_root, LV_PCT(100), LV_PCT(100));

    s_pager = lv_tileview_create(s_root); /* transparent (ui theme) */
    lv_obj_set_size(s_pager, LV_PCT(100), LV_PCT(100));
    lv_obj_set_scrollbar_mode(s_pager, LV_SCROLLBAR_MODE_OFF);
    for (size_t i = 0; i < N_SCREENS; i++) {
        lv_dir_t dir = (i > 0 ? LV_DIR_LEFT : 0) | (i + 1 < N_SCREENS ? LV_DIR_RIGHT : 0);
        s_pages[i] = lv_tileview_add_tile(s_pager, (uint8_t)i, 0, dir);
        lv_obj_set_scrollbar_mode(s_pages[i], LV_SCROLLBAR_MODE_OFF);
        SCREENS[i]->create(s_pages[i]);
    }
    lv_obj_add_event_cb(s_pager, on_page_changed, LV_EVENT_VALUE_CHANGED, NULL);
    ui_nav_create(s_root, s_pager, (int)N_SCREENS); /* the page indicator and the navigation strip, over the pager */

    refresh_cb(NULL);
    lv_timer_create(refresh_cb, UI_REFRESH_MS, NULL);
    ESP_LOGI(TAG, "UI ready (%u screens)", (unsigned)N_SCREENS);
}
