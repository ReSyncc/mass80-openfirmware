/*
 * Screens and the shared look, for the ui component's own screens and for any feature component that adds one.
 *
 * A screen is one page of the pager: one mark in the page indicator and one glyph in the navigation strip (ui_nav.c;
 * design/screens/keyboard/navigation.md). It self-registers from its own source file:
 *
 *   #include "ui_screen.h"
 *   static void create(lv_obj_t *page) { ... }      // build widgets inside `page` (LVGL task, lock held)
 *   static void refresh(void) { ... }                // every UI_REFRESH_MS on the LVGL task; cheap if unchanged
 *   UI_SCREEN(deck, .order = 300, .name = "deck", .title = "Deck", .icon = LV_SYMBOL_KEYBOARD,
 *             .create = create, .refresh = refresh);
 *   (inside create: ui_label(page, ui_font(UI_TYPE_TEXT_M), UI_TK_TEXT, "Deck") -- a type role and a colour token)
 *
 * (a component adding a screen has REQUIRES ui and is declared with m80_component(), see m80_reg.h.)
 * Pages, marks and strip glyphs follow ascending .order, ties by .name; home is UI_ORDER_HOME, stats UI_ORDER_STATS;
 * Settings (order 900) is the last. The strip glyph follows .name: home, stats (chart), deck (grid), settings (cog),
 * any other name a plugin page (plug).
 * At most UI_MAX_SCREENS are shown (the rest are logged and skipped). Screens read appstate (or their feature's
 * own thread-safe state) in refresh() and publish what they display with ui_label_update(..., key), which makes
 * it readable over the link (GET dbg.ui); GET/SET dbg.screen switches pages by .name.
 */
#pragma once
#include "lvgl.h"
#include "m80_reg.h"
#include "ui_fonts.h"
#include "ui_theme.h"

#ifdef __cplusplus
extern "C" {
#endif

typedef struct ui_screen {
    struct ui_screen *next;      /* registry use */
    int order;                   /* pager position, ascending */
    const char *name;            /* stable id, used by dbg.screen, dbg.nav, the strip glyph and the logs */
    const char *title;           /* the page's name in words (not drawn by the navigation, which shows glyphs) */
    const char *icon;            /* LV_SYMBOL_*; not drawn: no compiled-in font has the symbol glyphs */
    void (*create)(lv_obj_t *page);
    void (*refresh)(void);
    /* No effect since the navigation strip and page indicator replaced the dock (the indicator is 4 px at y 460 and
     * shows on every pager page; the strip opens on demand over the bottom). Kept so registrations compile. */
    bool no_dock;
    /* Optional: true while the page shows a sub-page of its own (a Quick Actions folder): no indicator, no strip, no
     * page swipe (design/screens/keyboard/navigation.md "States"). Polled on the LVGL task every UI_REFRESH_MS while
     * the page is the current one. */
    bool (*sub_page)(void);
} ui_screen_t;

#define UI_ORDER_HOME 100
#define UI_ORDER_STATS 200
#define UI_MAX_SCREENS 8

#define UI_SCREEN(id_, ...)                                                                                        \
    static ui_screen_t ui_screen_##id_;                                                                           \
    M80_REG_CTOR(ui_screen_##id_##_ctor) { ui_screen_register(&ui_screen_##id_); }                               \
    static ui_screen_t ui_screen_##id_ = { __VA_ARGS__ }

/** Add a screen (UI_SCREEN does this before app_main; calling it after ui_init() has no effect). */
void ui_screen_register(ui_screen_t *s);

#define UI_REFRESH_MS 250
/* No bottom area is reserved for navigation: the page indicator (y 460..463) overlays the page and the strip (16, 400,
 * 448 x 64) opens over it on demand (design/foundations/layout.md "Fixed positions"). */

/*
 * Colours come from the theme (ui_theme.h): name a token (UI_TK_*, ui_tokens.h), never a value, and the screen
 * follows every theme change with no code of its own. Roles: design/foundations/colour.md.
 *
 * The ui theme styles every widget it creates for you: a screen is `bg` with `text`; a plain lv_obj with a parent
 * is a card (`surface`, 1 px `line` rim, the card radius of the theme's radius set); lv_button is `surface-2` with
 * `text` (pressed `raise`, checked `accent` / `on-accent`, disabled `off` text); lv_bar is a `track` with an `accent`
 * indicator; lv_tileview is transparent; labels inherit the text colour. Any other LVGL widget class gets nothing
 * from it (no LVGL default theme underneath): style it from tokens yourself.
 *
 * To recolour, add the shared token styles (made on first use, kept in step with the theme):
 *     lv_obj_add_style(obj, ui_style_bg(UI_TK_SURFACE_2), 0);              // bg colour + full opacity
 *     lv_obj_add_style(btn, ui_style_text(UI_TK_ON_ACCENT), LV_STATE_CHECKED);
 *     lv_obj_replace_style(dot, ui_style_bg(UI_TK_OFF), ui_style_bg(UI_TK_OK), 0);   // a state change
 * A colour set as a local style (lv_obj_set_style_*_color(obj, ui_color(tk), ...)) is a snapshot: restyle it in a
 * UI_ON_THEME listener (ui_theme.h). LVGL task / LVGL lock held, like every LVGL call.
 */
lv_color_t ui_color(ui_token_t tk);        /* the token's colour in the current theme */
lv_style_t *ui_style_bg(ui_token_t tk);
lv_style_t *ui_style_text(ui_token_t tk);
lv_style_t *ui_style_border(ui_token_t tk);

/*
 * Type: name a role, never a font object (ui_fonts.h, ui_type.h; roles: design/foundations/type.md). Pass
 * ui_font(UI_TYPE_...) to ui_label() and the label gets the role's face, size, line box and tracking, and follows
 * the theme's typeface. Text with no font of its own inherits type.text-m from the screen.
 */

/* Set a label's text only if it changed (avoids needless redraws), and publish it under `key` (may be NULL; GET
 * dbg.ui shows the text, GET dbg.type the font it is drawn with). */
void ui_label_update(lv_obj_t *label, const char *text, const char *key);
/** Name a label for GET dbg.type without publishing its text (ui_label_update does this itself). key: a literal. */
void ui_label_key(lv_obj_t *label, const char *key);
/** A plain transparent container without scrolling, for layout. */
lv_obj_t *ui_box(lv_obj_t *parent);
/** A label coloured with token tk (ui_style_text). font = ui_font(role): the role's shared style (face + tracking,
 *  following the typeface); any other font is set as given, without tracking. */
lv_obj_t *ui_label(lv_obj_t *parent, const lv_font_t *font, ui_token_t tk, const char *text);

/**
 * M80_SETTING getter returning a published UI text (ctx = its key, as given to ui_label_update) as a CBOR text,
 * "" if nothing was published under it:
 *   M80_SETTING(dbg_clock, .key = "dbg.clock", .get = ui_get_text_setting, .ctx = (void *)"clock");
 */
int ui_get_text_setting(void *ctx, const m80_msg_t *m, m80_reply_t *r);

#ifdef __cplusplus
}
#endif
