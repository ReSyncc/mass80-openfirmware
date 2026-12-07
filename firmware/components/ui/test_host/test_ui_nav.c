/* The navigation's portable core (ui_nav_core.c): the page indicator's and the strip's geometry against the design's
 * tables (design/components/keyboard/page-indicator.md, navigation-strip.md, design/screens/keyboard/navigation.md
 * "Layout"), the strip glyphs, and the touch rules (ui_nav_core.h). The LVGL half (drawing, the read wrapper, the
 * pager's drag) is covered by the emulator (tests/test_m80fw_nav.py). */
#include "tiny_test.h"
#include "ui_nav_core.h"
#include "ui_nav_icons.h"

/* page-indicator.md: Row x 220 212 204 196 188 180 172, width 40 56 72 88 104 120 136 for N = 2..8; y 460, h 4 */
static void test_indicator_row(void)
{
    static const int X[] = {220, 212, 204, 196, 188, 180, 172}, W[] = {40, 56, 72, 88, 104, 120, 136};
    for (int n = 2; n <= 8; n++) {
        const ui_nav_rect_t r = ui_nav_row(n);
        CHECK_EQ_INT(r.x, X[n - 2]);
        CHECK_EQ_INT(r.w, W[n - 2]);
        CHECK_EQ_INT(r.y, 460);
        CHECK_EQ_INT(r.h, 4);
        CHECK_EQ_INT(r.x + r.w / 2, 240);              /* centred */
        CHECK(r.y + r.h <= 464);                       /* inside the 16 px margin */
    }
}

static void test_marks(void)
{
    /* five pages, Home current: 24 + 4 x 8 wide marks, 8 apart, filling the 88 px row exactly */
    for (int n = 2; n <= 8; n++)
        for (int c = 0; c < n; c++) {
            const ui_nav_rect_t row = ui_nav_row(n);
            int x = row.x;
            for (int k = 0; k < n; k++) {
                const ui_nav_rect_t m = ui_nav_mark(n, c, k);
                CHECK_EQ_INT(m.x, x);
                CHECK_EQ_INT(m.w, k == c ? 24 : 8);
                CHECK_EQ_INT(m.h, 4);
                CHECK_EQ_INT(m.y, 460);
                x += m.w + 8;
            }
            CHECK_EQ_INT(x - 8, row.x + row.w);        /* the last mark ends at the row's end */
        }
    const ui_nav_rect_t m = ui_nav_mark(5, 1, 1);      /* Stats current of five: 196 + 8 + 8 = 212 */
    CHECK_EQ_INT(m.x, 212);
    /* corners: radius.badge capped at half the height (2 in every set: sharp 2, soft 6, round 8) */
    CHECK_EQ_INT(ui_nav_mark_radius(2), 2);
    CHECK_EQ_INT(ui_nav_mark_radius(6), 2);
    CHECK_EQ_INT(ui_nav_mark_radius(8), 2);
    CHECK_EQ_INT(ui_nav_mark_radius(1), 1);
}

/* navigation-strip.md: targets contiguous across 16..464, 89 or 90 px for five pages, 56 for eight; pill 72 x 48
 * (48 when targets are 56), centred, y 408..456 */
static void test_strip_targets(void)
{
    for (int n = 2; n <= 8; n++) {
        int x = 16;
        for (int k = 0; k < n; k++) {
            const ui_nav_rect_t t = ui_nav_target(n, k);
            CHECK_EQ_INT(t.x, x);
            CHECK_EQ_INT(t.y, 400);
            CHECK_EQ_INT(t.h, 64);
            CHECK(t.w >= 56);                          /* the touch floor */
            x += t.w;
            const ui_nav_rect_t p = ui_nav_pill(n, k);
            CHECK_EQ_INT(p.w, t.w - 8 < 72 ? t.w - 8 : 72);
            CHECK_EQ_INT(p.h, 48);
            CHECK_EQ_INT(p.y, 408);
            CHECK(p.x >= t.x && p.x + p.w <= t.x + t.w);
            CHECK(p.x - t.x == (t.w - p.w) / 2);
        }
        CHECK_EQ_INT(x, 464);
    }
    static const int W5[] = {89, 90, 89, 90, 90};
    for (int k = 0; k < 5; k++) CHECK_EQ_INT(ui_nav_target(5, k).w, W5[k]);
    for (int k = 0; k < 8; k++) {
        CHECK_EQ_INT(ui_nav_target(8, k).w, 56);
        CHECK_EQ_INT(ui_nav_pill(8, k).w, 48);
    }
    CHECK_EQ_INT(ui_nav_target(4, 1).x, 128);           /* four pages (the emulator's): 112 each */
    CHECK_EQ_INT(ui_nav_target(4, 1).w, 112);
    CHECK_EQ_INT(ui_nav_pill(4, 1).x, 148);
    /* hit test */
    CHECK_EQ_INT(ui_nav_target_at(4, 16, 400), 0);
    CHECK_EQ_INT(ui_nav_target_at(4, 127, 463), 0);
    CHECK_EQ_INT(ui_nav_target_at(4, 128, 432), 1);
    CHECK_EQ_INT(ui_nav_target_at(4, 463, 432), 3);
    CHECK_EQ_INT(ui_nav_target_at(4, 464, 432), -1);
    CHECK_EQ_INT(ui_nav_target_at(4, 15, 432), -1);
    CHECK_EQ_INT(ui_nav_target_at(4, 200, 399), -1);
    CHECK_EQ_INT(ui_nav_target_at(4, 200, 464), -1);
    /* the indicator band on Home: x 16..464, y 424..480 */
    CHECK(ui_nav_in_band(16, 424) && ui_nav_in_band(463, 479));
    CHECK(!ui_nav_in_band(15, 450) && !ui_nav_in_band(464, 450) && !ui_nav_in_band(240, 423));
}

/* navigation.md "Page order" and icons.md: the strip glyphs are compiled in at 28 px */
static void test_glyphs(void)
{
    CHECK_STR(ui_nav_glyph_for("home"), "home");
    CHECK_STR(ui_nav_glyph_for("stats"), "chart");
    CHECK_STR(ui_nav_glyph_for("deck"), "grid");
    CHECK_STR(ui_nav_glyph_for("settings"), "cog");
    CHECK_STR(ui_nav_glyph_for("weather"), "plug");
    CHECK_STR(ui_nav_glyph_for(NULL), "plug");
    static const char *const NAMES[] = {"home", "chart", "grid", "plug", "cog"};
    for (size_t i = 0; i < 5; i++) {
        const ui_nav_icon_t *ic = ui_nav_icon_find(NAMES[i], 28);
        CHECK(ic != NULL);
        CHECK_EQ_INT(ic->size, 28);
        int ink = 0;
        for (int p = 0; p < 28 * 28; p++) ink += ic->a8[p] > 128;
        CHECK(ink > 40);                                /* a drawn glyph, not an empty box */
    }
    CHECK(ui_nav_icon_find("home", 20) == NULL);
    CHECK(ui_nav_icon_find("back", 28) == NULL);
}

/* ---- touch rules ---- */
static ui_nav_act_t drag(ui_nav_touch_t *t, int x0, int y0, int x1, int y1, bool strip, bool can_open, bool *opened)
{
    ui_nav_touch_down(t, x0, y0, strip);
    *opened = false;
    for (int i = 1; i <= 10; i++)
        if (ui_nav_touch_move(t, x0 + (x1 - x0) * i / 10, y0 + (y1 - y0) * i / 10, strip, can_open) ==
            UI_NAV_ACT_OPEN)
            *opened = true;
    return UI_NAV_ACT_NONE;
}

static void test_swipe_up_opens(void)
{
    ui_nav_touch_t t;
    bool opened;
    drag(&t, 240, 470, 240, 400, false, true, &opened);   /* from the bottom edge, 70 px up */
    CHECK(opened);
    CHECK_EQ_INT(t.mode, UI_NAV_PRESS_TAKEN);
    CHECK_EQ_INT(ui_nav_touch_up(&t, true, true), UI_NAV_ACT_NONE);   /* already open; nothing more at the lift */

    drag(&t, 240, 440, 240, 416, false, true, &opened);   /* exactly 440 and 24 px: the minimum */
    CHECK(opened);
    drag(&t, 240, 439, 240, 380, false, true, &opened);   /* down above the start band */
    CHECK(!opened);
    drag(&t, 240, 470, 240, 447, false, true, &opened);   /* 23 px: not enough */
    CHECK(!opened);
    drag(&t, 100, 470, 160, 420, false, true, &opened);   /* more sideways than up */
    CHECK(!opened);
    drag(&t, 240, 470, 240, 400, false, false, &opened);  /* cannot open (a sub-page, covered, dimmed) */
    CHECK(!opened);
    CHECK_EQ_INT(t.mode, UI_NAV_PRESS_PAGE);
    drag(&t, 240, 470, 240, 400, true, true, &opened);    /* already open: that press is withheld, no open */
    CHECK(!opened);
    /* it opens once, when recognised, not again on later moves */
    ui_nav_touch_down(&t, 240, 470, false);
    CHECK_EQ_INT(ui_nav_touch_move(&t, 240, 440, false, true), UI_NAV_ACT_OPEN);
    CHECK_EQ_INT(ui_nav_touch_move(&t, 240, 400, false, true), UI_NAV_ACT_NONE);
}

static void test_page_swipe(void)
{
    ui_nav_touch_t t;
    bool opened;
    /* LVGL gave the drag to the pager: the lift decides, 48 px sideways and more sideways than vertical */
    drag(&t, 420, 200, 60, 200, false, true, &opened);
    ui_nav_touch_pager_drag(&t);
    CHECK_EQ_INT(t.mode, UI_NAV_PRESS_TAKEN);
    CHECK_EQ_INT(ui_nav_touch_up(&t, false, true), UI_NAV_ACT_NEXT);    /* finger to the left: the next page */
    drag(&t, 60, 200, 420, 200, false, true, &opened);
    ui_nav_touch_pager_drag(&t);
    CHECK_EQ_INT(ui_nav_touch_up(&t, false, true), UI_NAV_ACT_PREV);
    drag(&t, 240, 200, 193, 200, false, true, &opened);  /* 47 px: back where it was */
    ui_nav_touch_pager_drag(&t);
    CHECK_EQ_INT(ui_nav_touch_up(&t, false, true), UI_NAV_ACT_NONE);
    drag(&t, 240, 200, 192, 200, false, true, &opened);  /* 48 px */
    ui_nav_touch_pager_drag(&t);
    CHECK_EQ_INT(ui_nav_touch_up(&t, false, true), UI_NAV_ACT_NEXT);
    drag(&t, 240, 100, 180, 170, false, true, &opened);  /* more vertical than sideways at the lift */
    ui_nav_touch_pager_drag(&t);
    CHECK_EQ_INT(ui_nav_touch_up(&t, false, true), UI_NAV_ACT_NONE);
    /* without the pager's drag (a slider, a folder page kept it) a sideways move is the page's own */
    drag(&t, 420, 200, 60, 200, false, true, &opened);
    CHECK_EQ_INT(ui_nav_touch_up(&t, false, true), UI_NAV_ACT_NONE);
    /* a press already taken by the swipe up is not a page swipe */
    drag(&t, 240, 470, 240, 400, false, true, &opened);
    ui_nav_touch_pager_drag(&t);
    CHECK(!t.pager_drag);
    /* no wrap */
    CHECK_EQ_INT(ui_nav_step(0, 4, UI_NAV_ACT_NEXT), 1);
    CHECK_EQ_INT(ui_nav_step(3, 4, UI_NAV_ACT_NEXT), -1);
    CHECK_EQ_INT(ui_nav_step(0, 4, UI_NAV_ACT_PREV), -1);
    CHECK_EQ_INT(ui_nav_step(2, 4, UI_NAV_ACT_PREV), 1);
    CHECK_EQ_INT(ui_nav_step(2, 4, UI_NAV_ACT_OPEN), -1);
}

static void test_strip_open_presses(void)
{
    ui_nav_touch_t t;
    bool opened;
    /* inside the strip: the targets' (delivered, nothing at the lift) */
    ui_nav_touch_down(&t, 184, 432, true);
    CHECK_EQ_INT(t.mode, UI_NAV_PRESS_PAGE);
    CHECK_EQ_INT(ui_nav_touch_up(&t, true, true), UI_NAV_ACT_NONE);
    /* a tap outside: withheld, closes it */
    ui_nav_touch_down(&t, 240, 200, true);
    CHECK_EQ_INT(t.mode, UI_NAV_PRESS_WITHHELD);
    CHECK_EQ_INT(ui_nav_touch_up(&t, true, true), UI_NAV_ACT_CLOSE);
    ui_nav_touch_down(&t, 240, 470, true);              /* below the strip, in the margin: outside too */
    CHECK_EQ_INT(t.mode, UI_NAV_PRESS_WITHHELD);
    /* a swipe outside: withheld, changes page and keeps it open (no CLOSE) */
    drag(&t, 420, 200, 60, 200, true, true, &opened);
    CHECK_EQ_INT(t.mode, UI_NAV_PRESS_WITHHELD);
    CHECK_EQ_INT(ui_nav_touch_up(&t, true, true), UI_NAV_ACT_NEXT);
    drag(&t, 60, 200, 420, 210, true, true, &opened);
    CHECK_EQ_INT(ui_nav_touch_up(&t, true, true), UI_NAV_ACT_PREV);
    /* anything else outside (a vertical drag) is a tap outside */
    drag(&t, 240, 100, 240, 300, true, true, &opened);
    CHECK_EQ_INT(ui_nav_touch_up(&t, true, true), UI_NAV_ACT_CLOSE);
}

static void test_band_tap_on_home(void)
{
    ui_nav_touch_t t;
    ui_nav_touch_down(&t, 240, 450, false);
    ui_nav_touch_move(&t, 245, 452, false, true);        /* jitter under the slop */
    CHECK_EQ_INT(ui_nav_touch_up(&t, false, true), UI_NAV_ACT_OPEN);
    ui_nav_touch_down(&t, 240, 450, false);
    CHECK_EQ_INT(ui_nav_touch_up(&t, false, false), UI_NAV_ACT_NONE);   /* not Home (or cannot open) */
    ui_nav_touch_down(&t, 240, 420, false);              /* above the band */
    CHECK_EQ_INT(ui_nav_touch_up(&t, false, true), UI_NAV_ACT_NONE);
    ui_nav_touch_down(&t, 8, 450, false);                /* in the margin, left of the band */
    CHECK_EQ_INT(ui_nav_touch_up(&t, false, true), UI_NAV_ACT_NONE);
    ui_nav_touch_down(&t, 240, 450, false);
    ui_nav_touch_move(&t, 250, 450, false, true);        /* moved 10 px: not a tap */
    CHECK_EQ_INT(ui_nav_touch_up(&t, false, true), UI_NAV_ACT_NONE);
    ui_nav_touch_down(&t, 240, 450, false);
    CHECK_EQ_INT(ui_nav_touch_up(&t, true, true), UI_NAV_ACT_NONE);     /* (strip open: that press was the strip's) */
    /* a lift without a press does nothing */
    CHECK_EQ_INT(ui_nav_touch_up(&t, false, true), UI_NAV_ACT_NONE);
}

TT_SUITE(run_ui_nav_tests, 1000)
{
    RUN(test_indicator_row);
    RUN(test_marks);
    RUN(test_strip_targets);
    RUN(test_glyphs);
    RUN(test_swipe_up_opens);
    RUN(test_page_swipe);
    RUN(test_strip_open_presses);
    RUN(test_band_tap_on_home);
}
