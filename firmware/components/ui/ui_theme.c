/*
 * The theme seam's device half (ui_theme.h, ui_screen.h): the shared LVGL styles drawn from the token table, the
 * LVGL theme that styles every built-in widget class the firmware uses, ui_theme_apply() with its single full
 * repaint, and the dbg.theme key.
 *
 * LVGL's own default theme is never applied to the UI: ui_init() installs the ui theme below, which has no parent,
 * so no property can fall back to LVGL's dark defaults (CONFIG_LV_THEME_DEFAULT_DARK); a light theme restyles every
 * pixel. Classes it styles: screens, plain lv_obj containers (a card: surface fill, line rim), lv_button, lv_bar,
 * lv_tileview (transparent). Labels and tileview tiles get no style (labels inherit the text colour); any other
 * widget class gets nothing from the theme, so whoever creates one styles it from tokens (ui_screen.h).
 *
 * Geometry here (paddings, border width) is what the screens were laid out against under LVGL's default theme;
 * the theme changes colours, the radius set and the typeface of the word roles (ui_fonts.h), nothing else.
 */
#include <string.h>
#include "ui.h"
#include "ui_screen.h"
#include "ui_internal.h"
#include "esp_log.h"
#include "esp_lvgl_port.h"
#include "themes/lv_theme_private.h" /* struct lv_theme_t: LVGL 9.2 has no constructor for a custom theme */

static const char *TAG = "ui.theme";

static lv_display_t *s_disp;
static volatile bool s_ready; /* styles built (ui_init): from now on applying restyles under the LVGL lock */
static uint32_t s_repaints;

/* ------------------------------------------------------------------------------------------------ token styles */
/* One shared style per (property, token), made on first use and kept in step with the table by restyle(). */
enum { TK_BG, TK_TEXT, TK_BORDER, TK_KINDS };
static lv_style_t s_tok[TK_KINDS][UI_TK_COUNT];
static bool s_tok_made[TK_KINDS][UI_TK_COUNT];

lv_color_t ui_color(ui_token_t tk) { return lv_color_hex(ui_tk_rgb888(tk)); }

static void tok_set(int kind, ui_token_t tk)
{
    lv_style_t *s = &s_tok[kind][tk];
    switch (kind) {
    case TK_BG:
        lv_style_set_bg_color(s, ui_color(tk));
        lv_style_set_bg_opa(s, LV_OPA_COVER);
        break;
    case TK_TEXT: lv_style_set_text_color(s, ui_color(tk)); break;
    default: lv_style_set_border_color(s, ui_color(tk)); break;
    }
}

static lv_style_t *tok_style(int kind, ui_token_t tk)
{
    if ((unsigned)tk >= UI_TK_COUNT) tk = UI_TK_TEXT;
    if (!s_tok_made[kind][tk]) {
        lv_style_init(&s_tok[kind][tk]);
        tok_set(kind, tk);
        s_tok_made[kind][tk] = true;
    }
    return &s_tok[kind][tk];
}

lv_style_t *ui_style_bg(ui_token_t tk) { return tok_style(TK_BG, tk); }
lv_style_t *ui_style_text(ui_token_t tk) { return tok_style(TK_TEXT, tk); }
lv_style_t *ui_style_border(ui_token_t tk) { return tok_style(TK_BORDER, tk); }

/* ------------------------------------------------------------------------------------------------ the ui theme */
static struct {
    lv_style_t screen;           /* every screen: bg, text colour (inherited by every label) */
    lv_style_t card;             /* plain lv_obj with a parent: surface, 1 px line rim, card radius */
    lv_style_t button, button_pressed, button_checked, button_disabled;
    lv_style_t bar, bar_indicator;
    lv_style_t transparent;      /* lv_tileview: the screen shows through */
} s_st;

static void styles_set(void)
{
    lv_style_set_bg_color(&s_st.screen, ui_color(UI_TK_BG));
    lv_style_set_bg_opa(&s_st.screen, LV_OPA_COVER);
    lv_style_set_text_color(&s_st.screen, ui_color(UI_TK_TEXT));
    lv_style_set_text_font(&s_st.screen, ui_font(UI_TYPE_TEXT_M)); /* inherited by text with no font of its own */

    lv_style_set_bg_color(&s_st.card, ui_color(UI_TK_SURFACE));
    lv_style_set_bg_opa(&s_st.card, LV_OPA_COVER);
    lv_style_set_border_color(&s_st.card, ui_color(UI_TK_LINE));
    lv_style_set_border_width(&s_st.card, UI_SIZE_HAIRLINE);
    lv_style_set_border_post(&s_st.card, true);
    lv_style_set_radius(&s_st.card, ui_radius(UI_RADIUS_CARD));
    lv_style_set_pad_all(&s_st.card, UI_SPACE_4);
    lv_style_set_pad_row(&s_st.card, UI_SPACE_2);
    lv_style_set_pad_column(&s_st.card, UI_SPACE_2);

    /* states (design/foundations/states.md): pressed = raise fill with text content, instant; checked = the accent
     * block (the current selection); disabled = off content */
    lv_style_set_bg_color(&s_st.button, ui_color(UI_TK_SURFACE_2));
    lv_style_set_bg_opa(&s_st.button, LV_OPA_COVER);
    lv_style_set_text_color(&s_st.button, ui_color(UI_TK_TEXT));
    lv_style_set_radius(&s_st.button, ui_radius(UI_RADIUS_CONTROL));
    lv_style_set_pad_hor(&s_st.button, UI_SPACE_4);
    lv_style_set_pad_ver(&s_st.button, UI_SPACE_2);
    lv_style_set_pad_row(&s_st.button, UI_SPACE_1);
    lv_style_set_pad_column(&s_st.button, UI_SPACE_1);
    lv_style_set_bg_color(&s_st.button_pressed, ui_color(UI_TK_RAISE));
    lv_style_set_text_color(&s_st.button_pressed, ui_color(UI_TK_TEXT));
    lv_style_set_bg_color(&s_st.button_checked, ui_color(UI_TK_ACCENT));
    lv_style_set_text_color(&s_st.button_checked, ui_color(UI_TK_ON_ACCENT));
    lv_style_set_text_color(&s_st.button_disabled, ui_color(UI_TK_OFF));

    lv_style_set_bg_color(&s_st.bar, ui_color(UI_TK_TRACK));
    lv_style_set_bg_opa(&s_st.bar, LV_OPA_COVER);
    lv_style_set_radius(&s_st.bar, LV_RADIUS_CIRCLE);
    lv_style_set_bg_color(&s_st.bar_indicator, ui_color(UI_TK_ACCENT));
    lv_style_set_bg_opa(&s_st.bar_indicator, LV_OPA_COVER);
    lv_style_set_radius(&s_st.bar_indicator, LV_RADIUS_CIRCLE);

    lv_style_set_bg_opa(&s_st.transparent, LV_OPA_TRANSP);
}

static void theme_apply_cb(lv_theme_t *th, lv_obj_t *obj)
{
    (void)th;
    if (lv_obj_get_parent(obj) == NULL) {
        lv_obj_add_style(obj, &s_st.screen, 0);
    } else if (lv_obj_check_type(obj, &lv_obj_class)) {
        lv_obj_add_style(obj, &s_st.card, 0);
    } else if (lv_obj_check_type(obj, &lv_button_class)) {
        lv_obj_add_style(obj, &s_st.button, 0);
        lv_obj_add_style(obj, &s_st.button_pressed, LV_STATE_PRESSED);
        lv_obj_add_style(obj, &s_st.button_checked, LV_STATE_CHECKED);
        lv_obj_add_style(obj, &s_st.button_disabled, LV_STATE_DISABLED);
    } else if (lv_obj_check_type(obj, &lv_bar_class)) {
        lv_obj_add_style(obj, &s_st.bar, 0);
        lv_obj_add_style(obj, &s_st.bar_indicator, LV_PART_INDICATOR);
    } else if (lv_obj_check_type(obj, &lv_tileview_class)) {
        lv_obj_add_style(obj, &s_st.transparent, 0);
    }
    /* lv_label, lv_tileview_tile, anything else: nothing */
}

static lv_theme_t s_theme;

void ui_theme_lvgl_init(lv_display_t *disp)
{
    s_disp = disp;
    ui_type_set_typeface(ui_switch(UI_SWITCH_TYPEFACE)); /* (a theme applied before ui_init changed the table only) */
    lv_style_t *all[] = {&s_st.screen, &s_st.card, &s_st.button, &s_st.button_pressed, &s_st.button_checked,
                         &s_st.button_disabled, &s_st.bar, &s_st.bar_indicator, &s_st.transparent};
    for (size_t i = 0; i < sizeof all / sizeof all[0]; i++) lv_style_init(all[i]);
    styles_set();

    memset(&s_theme, 0, sizeof s_theme);
    s_theme.apply_cb = theme_apply_cb; /* no parent: LVGL's default theme is not applied underneath */
    s_theme.disp = disp;
    s_theme.font_small = ui_font(UI_TYPE_TEXT_S);
    s_theme.font_normal = s_theme.font_large = ui_font(UI_TYPE_TEXT_M);
    s_theme.color_primary = ui_color(UI_TK_ACCENT);
    s_theme.color_secondary = ui_color(UI_TK_ACCENT);
    lv_display_set_theme(disp, &s_theme);
    /* lv_display_set_theme() re-themes screens[0], which in LVGL 9.2 is the bottom layer: give it back its
     * creation state (no style, transparent) and re-theme the active screen, styled by the default theme so far */
    lv_obj_remove_style_all(lv_display_get_layer_bottom(disp));
    lv_theme_apply(lv_display_get_screen_active(disp));
    s_ready = true;
    const ui_theme_t *t = ui_theme_current();
    ESP_LOGI(TAG, "theme %s (sw %u %u %u %u)", t->id[0] ? t->id : "\"\"", t->sw[0], t->sw[1], t->sw[2], t->sw[3]);
}

/* ------------------------------------------------------------------------------------------------ applying */
static void restyle(void *ctx)
{
    (void)ctx;
    /* the whole screen first, so every object's own invalidation below falls inside it */
    lv_obj_invalidate(lv_display_get_screen_active(s_disp));
    ui_type_set_typeface(ui_switch(UI_SWITCH_TYPEFACE)); /* the word roles' face; labels re-measure below */
    styles_set();
    for (int k = 0; k < TK_KINDS; k++)
        for (int i = 0; i < UI_TK_COUNT; i++)
            if (s_tok_made[k][i]) tok_set(k, (ui_token_t)i);
    s_theme.color_primary = s_theme.color_secondary = ui_color(UI_TK_ACCENT);
    lv_obj_report_style_change(NULL); /* every object re-reads its styles (and the radius set) */
}

static void repaint(void *ctx)
{
    (void)ctx;
    lv_obj_invalidate(lv_display_get_screen_active(s_disp)); /* every layer, the whole screen: one full repaint */
    s_repaints++;
}

static const ui_theme_ops_t OPS = {.restyle = restyle, .repaint = repaint, .ctx = NULL};

bool ui_theme_apply(const ui_theme_t *t)
{
    if (!t) return false;
    if (!s_ready) return ui_theme_core_apply(t, NULL); /* before ui_init: the table only (main task) */
    if (!lvgl_port_lock(0)) return false;
    bool changed = ui_theme_core_apply(t, &OPS);
    lvgl_port_unlock();
    if (changed) ESP_LOGI(TAG, "theme %s applied", t->id[0] ? t->id : "\"\"");
    return changed;
}

bool ui_theme_apply_builtin(const char *id)
{
    const ui_builtin_theme_t *b = ui_theme_builtin(id);
    if (!b) return false;
    ui_theme_t t;
    ui_theme_from_builtin(&t, b);
    ui_theme_apply(&t);
    return true;
}

/* ------------------------------------------------------------------------------------------------ dbg.theme */
__attribute__((weak)) bool ui_theme_dbg_provenance(m80_cbor_writer_t *w)
{
    (void)w;
    return false;
}

static bool is_default(const ui_theme_t *t)
{
    const ui_builtin_theme_t *d = ui_theme_builtin(UI_THEME_DEFAULT_ID); /* (not UI_BUILTIN_THEMES: one copy only) */
    return memcmp(t->rgb565, d->rgb565, sizeof t->rgb565) == 0 && memcmp(t->sw, d->switches, sizeof t->sw) == 0;
}

static int get_theme(void *ctx, const m80_msg_t *m, m80_reply_t *r)
{
    (void)ctx;
    (void)m;
    if (s_ready && !lvgl_port_lock(1000)) return M80_ERR_BUSY; /* a consistent snapshot of the table */
    ui_theme_t t = *ui_theme_current();
    uint32_t repaints = s_repaints;
    if (s_ready) lvgl_port_unlock();

    m80_cbor_writer_t *w = &r->w;
    m80_cbor_map_begin(w);
    m80_cbor_kv_text(w, "id", t.id);
    m80_cbor_kv_text(w, "scheme", t.scheme == UI_SCHEME_LIGHT ? "light" : "dark");
    m80_cbor_put_text(w, "sw");
    m80_cbor_array_begin(w);
    for (int i = 0; i < UI_SWITCH_COUNT; i++) m80_cbor_put_uint(w, t.sw[i]);
    m80_cbor_array_end(w);
    m80_cbor_kv_uint(w, "repaints", repaints);
    if (!ui_theme_dbg_provenance(w)) {
        bool def = is_default(&t);
        m80_cbor_kv_text(w, "source", def ? "default" : "pick");
        m80_cbor_put_text(w, "why");
        if (def) m80_cbor_put_text(w, "no_section");
        else m80_cbor_put_null(w);
        m80_cbor_kv_uint(w, "colors", 0);
        m80_cbor_kv_uint(w, "alt", 0);
        m80_cbor_put_text(w, "stored");
        m80_cbor_put_null(w);
        m80_cbor_put_text(w, "wp");
        m80_cbor_put_null(w);
    }
    m80_cbor_map_end(w);
    return 0;
}

static int set_theme(void *ctx, const m80_msg_t *m, m80_cbor_item_t value, m80_reply_t *r)
{
    (void)ctx;
    (void)m;
    m80_cbor_item_t v;
    char id[UI_THEME_ID_MAX + 1];
    if (m80_cbor_type(value) != M80_CBOR_MAP || !m80_cbor_map_get(value, "id", &v) ||
        !m80_cbor_get_text_buf(v, id, sizeof id)) {
        r->err_msg = "id";
        return M80_ERR_BAD_PAYLOAD;
    }
    if (!ui_theme_apply_builtin(id)) {
        r->err_msg = "not a built-in theme";
        return M80_ERR_NOT_FOUND;
    }
    return 0;
}
M80_SETTING(dbg_theme, .key = "dbg.theme", .get = get_theme, .set = set_theme);
