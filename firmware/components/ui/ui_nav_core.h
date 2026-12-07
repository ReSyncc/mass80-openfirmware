/*
 * The navigation's portable core (host-tested, test_host/test_ui_nav.c): the geometry of the page indicator and the
 * navigation strip, and the touch rules that open, use and close the strip and change the page. ui_nav.c draws what
 * this decides and feeds it the touches. Specs: design/patterns/navigation.md, design/screens/keyboard/navigation.md,
 * design/components/keyboard/{page-indicator,navigation-strip}.md. Screen coordinates, x right, y down.
 *
 * Touch rules, per press (a finger down to its lift):
 *   - strip closed, on a pager page that is shown and not a sub-page ("can open"):
 *       a swipe up from the bottom edge (down at y >= 440, at least 24 px up, more up than sideways) opens the strip
 *       as soon as it is recognised, and the press is taken from the page (the page sees it cancelled);
 *       on Home, a tap (moved less than UI_NAV_TAP_SLOP) inside the indicator band (x 16-464, y 424-480) opens it on
 *       release (nothing else on Home is tappable there; the press itself still reaches Home, so a hold there is
 *       still the safe-mode hold);
 *   - a horizontal drag that LVGL gives to the pager (it would have scrolled the pager) is taken from the page at
 *       once; on release, at least UI_NAV_SWIPE_MIN px sideways and more sideways than vertical, it cuts to the
 *       neighbouring page (finger to the left: the next page), never past either end (no wrap);
 *   - strip open: a press inside the strip goes to its targets (a tap on a target: that page, then the strip closes;
 *       on the current page's target: it closes); a press outside is withheld from the page; on release a horizontal
 *       swipe (as above) changes page and keeps the strip open, anything else (a tap) closes the strip.
 */
#pragma once
#include <stdbool.h>
#include <stddef.h>

#ifdef __cplusplus
extern "C" {
#endif

/* ---- geometry (screen px; design/screens/keyboard/navigation.md "Layout") ---- */
#define UI_NAV_PAGES_MAX 8      /* UI_MAX_SCREENS */
#define UI_NAV_ROW_Y 460        /* page indicator: 4 high at y 460..463, centred */
#define UI_NAV_MARK_H 4
#define UI_NAV_MARK_W 8         /* other pages */
#define UI_NAV_MARK_CUR_W 24    /* the current page */
#define UI_NAV_MARK_GAP 8       /* space.2 */
#define UI_NAV_STRIP_X 16
#define UI_NAV_STRIP_Y 400
#define UI_NAV_STRIP_W 448
#define UI_NAV_STRIP_H 64
#define UI_NAV_PILL_W 72        /* current / pressed pill: min(72, target - 8) x 48, centred in the target */
#define UI_NAV_PILL_H 48
#define UI_NAV_GLYPH 28
#define UI_NAV_BAND_X 16        /* indicator band (opens the strip on Home): 16, 424, 448 x 56 */
#define UI_NAV_BAND_Y 424
#define UI_NAV_BAND_W 448
#define UI_NAV_SWIPE_UP_Y 440   /* swipe-up start band: y 440..479 */
#define UI_NAV_SWIPE_UP_MIN 24  /* px of travel up */
#define UI_NAV_SWIPE_MIN 48     /* px sideways for a page swipe (not in the design: this firmware's choice) */
#define UI_NAV_TAP_SLOP 10      /* a tap moves less than this from where it went down (LVGL's scroll limit) */
#define UI_NAV_SCREEN 480

typedef struct {
    int x, y, w, h;
} ui_nav_rect_t;

/** The indicator row for n pages (2..8): x = 236 - 8 n, y 460, w = 16 n + 8, h 4. n is clamped to 1..8. */
ui_nav_rect_t ui_nav_row(int n);
/** Mark k (0-based) of n with page cur current: 24 x 4 for cur, 8 x 4 for the others, 8 apart, inside the row. */
ui_nav_rect_t ui_nav_mark(int n, int cur, int k);
/** The marks' corner radius: radius.badge capped at half the mark height (2). */
int ui_nav_mark_radius(int badge);
/** Strip target k of n: x 16 + floor(k 448 / n) to 16 + floor((k + 1) 448 / n), y 400, h 64 (contiguous). */
ui_nav_rect_t ui_nav_target(int n, int k);
/** The pill in target k of n: min(72, target width - 8) x 48, centred in the target (y 408..455). */
ui_nav_rect_t ui_nav_pill(int n, int k);
/** The target index under (x, y) while the strip is open, or -1 outside the strip. */
int ui_nav_target_at(int n, int x, int y);
bool ui_nav_in_strip(int x, int y);
bool ui_nav_in_band(int x, int y);

/** The strip glyph of a page by its ui_screen_t name: "home" -> home, "stats" -> chart, "deck" -> grid, "settings"
 *  -> cog, any other (a plugin page) -> plug (design/screens/keyboard/navigation.md "Page order"). */
const char *ui_nav_glyph_for(const char *page_name);

/* ---- one press ---- */
typedef enum {
    UI_NAV_PRESS_PAGE = 0,  /* goes to the page (and to the strip's targets when it is open and the press is on it) */
    UI_NAV_PRESS_WITHHELD,  /* strip open, the press is outside it: the page never sees it */
    UI_NAV_PRESS_TAKEN,     /* recognised as navigation while down (swipe up, pager drag): the page saw it cancelled */
} ui_nav_press_mode_t;

typedef struct {
    bool down;
    int x0, y0;             /* where it went down */
    int x, y;               /* where it is now (or was lifted) */
    int maxdev;             /* the largest |dx| or |dy| from (x0, y0) so far */
    ui_nav_press_mode_t mode;
    bool pager_drag;        /* LVGL gave the drag to the pager (it was taken from the page) */
} ui_nav_touch_t;

typedef enum {
    UI_NAV_ACT_NONE = 0,
    UI_NAV_ACT_OPEN,        /* open the strip */
    UI_NAV_ACT_CLOSE,       /* close the strip */
    UI_NAV_ACT_NEXT,        /* cut to the next page (strip state unchanged) */
    UI_NAV_ACT_PREV,        /* cut to the previous page (strip state unchanged) */
} ui_nav_act_t;

/** A finger landed at (x, y): the press mode (WITHHELD when the strip is open and (x, y) is outside it). */
void ui_nav_touch_down(ui_nav_touch_t *t, int x, int y, bool strip_open);
/** The finger is at (x, y). Returns UI_NAV_ACT_OPEN once, when this move makes the press a swipe up that opens the
 *  strip (strip closed, can_open, a PAGE press that went down at y >= 440, now at least 24 px up and more up than
 *  sideways); the press is then TAKEN. Otherwise NONE. */
ui_nav_act_t ui_nav_touch_move(ui_nav_touch_t *t, int x, int y, bool strip_open, bool can_open);
/** LVGL gave this press's drag to the pager: it is TAKEN (a page swipe decided at the lift). */
void ui_nav_touch_pager_drag(ui_nav_touch_t *t);
/** The finger lifted (at the last point seen). What to do; home_band: Home is the page shown and the strip may open
 *  (can_open) -- the band tap's condition. */
ui_nav_act_t ui_nav_touch_up(ui_nav_touch_t *t, bool strip_open, bool home_band);
/** The direction of a page swipe in this press: -1 (finger to the left: next page), +1 (previous), 0 none. */
int ui_nav_swipe_dir(const ui_nav_touch_t *t);
/** The page after a swipe act from cur of n, or -1 when there is none (no wrap). */
int ui_nav_step(int cur, int n, ui_nav_act_t act);

#ifdef __cplusplus
}
#endif
