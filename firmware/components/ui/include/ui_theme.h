/*
 * The theme seam (docs/contracts/theme "Applying a theme on the device", docs/EXTENDING.md "Theme seam"): the UI's
 * colours are runtime data. One token table -- the 49 colours of the generated ui_tokens.h, indexed by UI_TK_*, plus
 * the four switches -- starts as the compiled-in default theme (UI_BUILTIN_THEMES[UI_BUILTIN_THEME_DEFAULT],
 * Graphite) and is swapped as a whole by ui_theme_apply(). Every screen draws from it, through the shared LVGL styles
 * of ui_screen.h, so applying a theme restyles everything at once with exactly one full repaint.
 *
 * This header is portable C (no LVGL): the table, the built-in lookup and the apply/no-op logic are host-tested
 * (test_host/test_ui_theme.c). ui_theme_apply() itself is the device half (ui_theme.c, LVGL).
 *
 * Fixed surfaces never read this table: safe mode and the ambient clock use UI_FIXED_*, text over an image uses
 * UI_IMAGE_* (ui_tokens.h).
 */
#pragma once
#include <stdbool.h>
#include <stdint.h>
#include "m80_reg.h"
#include "ui_tokens.h"

#ifdef __cplusplus
extern "C" {
#endif

#define UI_THEME_ID_MAX 32 /* bytes, as in theme.cbor "id" */

/*
 * The typeface switch value "alexandria" is renderable: its fonts (text-s, text-m, clock-l, clock-s) are compiled in
 * (contract request 9; ui_type.h). Applying a theme whose typeface differs swaps the word roles' face inside the one
 * full repaint (ui_fonts.h).
 */
#define UI_THEME_HAVE_ALEXANDRIA 1

/** A resolved theme as the device holds it: what a theme.cbor section or a built-in boils down to. */
typedef struct {
    char id[UI_THEME_ID_MAX + 1];  /* NUL-terminated; "" when unknown (an id that does not fit reads as "") */
    uint8_t scheme;                /* ui_scheme_t; carried for diagnostics, never used to pick a colour */
    uint8_t sw[UI_SWITCH_COUNT];   /* indexed by ui_switch_t: ui_tile_style_t, ui_radius_set_t, ui_bar_style_t,
                                      ui_typeface_t */
    uint16_t rgb565[UI_TK_COUNT];  /* indexed by ui_token_t */
} ui_theme_t;

/* ------------------------------------------------------------------------------------------------ built-ins */

/** The built-in theme with this id ("graphite", "slate", "midnight", "ember", "paper"), or NULL. Exact match. */
const ui_builtin_theme_t *ui_theme_builtin(const char *id);
/** A built-in as a ui_theme_t. */
void ui_theme_from_builtin(ui_theme_t *out, const ui_builtin_theme_t *b);

/* ------------------------------------------------------------------------------------------------ the table */
/*
 * Reads of the current table. Call them where LVGL may be called (the LVGL task, or another task holding the LVGL
 * lock): ui_theme_apply() swaps the table under that lock. An id >= UI_TK_COUNT reads as UI_TK_TEXT; a switch id
 * >= UI_SWITCH_COUNT reads as 0; a radius id >= UI_RADIUS_COUNT reads as 0 px.
 */
uint16_t ui_tk_rgb565(ui_token_t tk);
uint32_t ui_tk_rgb888(ui_token_t tk);       /* the RGB565 word expanded back to 8 bits per channel (0xRRGGBB) */
uint8_t ui_switch(ui_switch_t sw);          /* the value in effect (unknown or unrenderable values -> default) */
uint8_t ui_radius(ui_radius_t r);           /* px of radius r in the set the "radius" switch selects */
/** The whole current table (id, scheme, switches in effect, colours). */
const ui_theme_t *ui_theme_current(void);

/** RGB565 -> 0xRRGGBB with bit replication (theme contract, resolution step 5); exact for every resolved colour. */
uint32_t ui_rgb565_to_rgb888(uint16_t c);

/* ------------------------------------------------------------------------------------------------ applying */
/*
 * ui_theme_apply(t): make t the current table. Callable from any task: it takes the LVGL lock (recursively, so the
 * LVGL task may call it too). If any colour or switch differs from the current table, the shared styles are
 * re-initialised, every UI_ON_THEME listener runs and the whole screen is invalidated once -- one full repaint on
 * the next LVGL refresh (none while rendering is paused; resuming redraws everything anyway). An identical table
 * is a no-op: nothing is restyled or drawn, only the id and scheme are taken over. Switch values are applied as
 * the firmware can render them (an unknown value becomes the switch's default). A typeface change makes the type
 * roles' fonts (ui_fonts.h) draw the other face before the repaint. Returns true when something was restyled.
 * Before ui_init() it only sets the table (call it
 * from the main task's boot phases then); ui_init() styles from whatever table is current.
 */
bool ui_theme_apply(const ui_theme_t *t);
/** ui_theme_apply() of the built-in with this id; false (and nothing changes) if there is none. */
bool ui_theme_apply_builtin(const char *id);

/*
 * Theme listeners, for anything styled by hand rather than through the shared styles (a canvas, a tinted image,
 * a colour computed in code). fn runs after the table and the shared styles are updated and before the repaint,
 * with the LVGL lock held, on the task that called ui_theme_apply(); restyle your objects there (their own
 * invalidation is merged into the one full repaint). Not called for a no-op apply. Order: ascending `order`, ties
 * by id.
 *
 *   static void deck_restyle(const ui_theme_t *t) { ...lv_obj_set_style_*(obj, ui_color(UI_TK_...), ...)... }
 *   UI_ON_THEME(deck_restyle, 1000, deck_restyle);
 */
typedef struct ui_theme_listener {
    struct ui_theme_listener *next; /* registry use */
    const char *id;                 /* set by the macro */
    int order;
    void (*fn)(const ui_theme_t *t);
} ui_theme_listener_t;

#define UI_ON_THEME(id_, order_, fn_)                                                                              \
    static ui_theme_listener_t ui_theme_listener_##id_;                                                           \
    M80_REG_CTOR(ui_theme_listener_##id_##_ctor) { ui_theme_listen(&ui_theme_listener_##id_); }                   \
    static ui_theme_listener_t ui_theme_listener_##id_ = { .id = #id_, .order = (order_), .fn = (fn_) }

/** Add a listener (UI_ON_THEME does this before app_main; may also be called later, LVGL lock held). */
void ui_theme_listen(ui_theme_listener_t *l);

/* ------------------------------------------------------------------------------------------------ diagnostics */
/*
 * GET dbg.theme (link task) answers {"id", "scheme" ("dark"/"light"), "sw" [4 x uint, in effect], "repaints" (full
 * repaints caused by applying themes since boot), and the provenance keys of the theme contract "source", "why",
 * "colors", "alt", "stored", "wp"}. The provenance is the theme component's to know: it defines this function to
 * write those six keys and return true. The seam's weak default returns false, and the seam then writes its own
 * view: "source" "default" (and "why" "no_section") while the default theme's colours and switches are in effect,
 * else "pick"; "colors" 0, "alt" 0, "stored" null, "wp" null.
 * SET dbg.theme {"id": "<built-in id>"} applies that built-in (tests); ERR 4 for an id that is not a built-in.
 */
bool ui_theme_dbg_provenance(m80_cbor_writer_t *w);

/* ------------------------------------------------------------------------------------------------ portable core */
/*
 * What ui_theme_apply() runs under the LVGL lock, with the device's restyle (re-initialise the shared styles) and
 * repaint (invalidate the screen) as callbacks; host tests pass counting fakes. Sanitises t into the table, and
 * only if a colour or switch changed: restyle(), every listener, repaint() -- in that order, each exactly once.
 * Returns whether that happened.
 */
typedef struct {
    void (*restyle)(void *ctx);
    void (*repaint)(void *ctx);
    void *ctx;
} ui_theme_ops_t;
bool ui_theme_core_apply(const ui_theme_t *t, const ui_theme_ops_t *ops);
/** Back to the default theme without restyling or notifying (boot state; host tests). */
void ui_theme_core_reset(void);
/** The value of switch sw that would be in effect for v: v if this firmware knows and can render it, else the
 *  default theme's value. */
uint8_t ui_theme_switch_in_effect(ui_switch_t sw, uint8_t v);

#ifdef __cplusplus
}
#endif
