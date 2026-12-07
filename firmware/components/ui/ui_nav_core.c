/* The navigation's portable core (ui_nav_core.h): geometry and touch rules. Portable C, host-tested. */
#include "ui_nav_core.h"
#include <stdlib.h>
#include <string.h>
#include "ui_nav_icons.h"

static int clamp_n(int n) { return n < 1 ? 1 : n > UI_NAV_PAGES_MAX ? UI_NAV_PAGES_MAX : n; }

/* ------------------------------------------------------------------------------------------------ geometry */
ui_nav_rect_t ui_nav_row(int n)
{
    n = clamp_n(n);
    ui_nav_rect_t r = {236 - 8 * n, UI_NAV_ROW_Y, 16 * n + 8, UI_NAV_MARK_H};
    return r;
}

ui_nav_rect_t ui_nav_mark(int n, int cur, int k)
{
    n = clamp_n(n);
    ui_nav_rect_t row = ui_nav_row(n);
    int x = row.x;
    for (int j = 0; j < k && j < n; j++) x += (j == cur ? UI_NAV_MARK_CUR_W : UI_NAV_MARK_W) + UI_NAV_MARK_GAP;
    ui_nav_rect_t r = {x, UI_NAV_ROW_Y, k == cur ? UI_NAV_MARK_CUR_W : UI_NAV_MARK_W, UI_NAV_MARK_H};
    return r;
}

int ui_nav_mark_radius(int badge) { return badge < UI_NAV_MARK_H / 2 ? badge : UI_NAV_MARK_H / 2; }

ui_nav_rect_t ui_nav_target(int n, int k)
{
    n = clamp_n(n);
    const int a = k * UI_NAV_STRIP_W / n, b = (k + 1) * UI_NAV_STRIP_W / n;
    ui_nav_rect_t r = {UI_NAV_STRIP_X + a, UI_NAV_STRIP_Y, b - a, UI_NAV_STRIP_H};
    return r;
}

ui_nav_rect_t ui_nav_pill(int n, int k)
{
    const ui_nav_rect_t t = ui_nav_target(n, k);
    const int w = t.w - 8 < UI_NAV_PILL_W ? t.w - 8 : UI_NAV_PILL_W;
    ui_nav_rect_t r = {t.x + (t.w - w) / 2, t.y + (t.h - UI_NAV_PILL_H) / 2, w, UI_NAV_PILL_H};
    return r;
}

bool ui_nav_in_strip(int x, int y)
{
    return x >= UI_NAV_STRIP_X && x < UI_NAV_STRIP_X + UI_NAV_STRIP_W && y >= UI_NAV_STRIP_Y &&
           y < UI_NAV_STRIP_Y + UI_NAV_STRIP_H;
}

int ui_nav_target_at(int n, int x, int y)
{
    if (!ui_nav_in_strip(x, y)) return -1;
    n = clamp_n(n);
    for (int k = 0; k < n; k++) {
        const ui_nav_rect_t t = ui_nav_target(n, k);
        if (x >= t.x && x < t.x + t.w) return k;
    }
    return -1;
}

bool ui_nav_in_band(int x, int y)
{
    return x >= UI_NAV_BAND_X && x < UI_NAV_BAND_X + UI_NAV_BAND_W && y >= UI_NAV_BAND_Y && y < UI_NAV_SCREEN;
}

const char *ui_nav_glyph_for(const char *page_name)
{
    static const struct {
        const char *page, *glyph;
    } MAP[] = {{"home", "home"}, {"stats", "chart"}, {"deck", "grid"}, {"settings", "cog"}};
    for (size_t i = 0; page_name && i < sizeof MAP / sizeof MAP[0]; i++)
        if (strcmp(page_name, MAP[i].page) == 0) return MAP[i].glyph;
    return "plug";
}

const ui_nav_icon_t *ui_nav_icon_find(const char *name, int size)
{
    for (size_t i = 0; name && i < UI_NAV_ICON_COUNT; i++)
        if (UI_NAV_ICONS[i].size == size && strcmp(UI_NAV_ICONS[i].name, name) == 0) return &UI_NAV_ICONS[i];
    return NULL;
}

/* ------------------------------------------------------------------------------------------------ one press */
void ui_nav_touch_down(ui_nav_touch_t *t, int x, int y, bool strip_open)
{
    memset(t, 0, sizeof *t);
    t->down = true;
    t->x0 = t->x = x;
    t->y0 = t->y = y;
    t->mode = strip_open && !ui_nav_in_strip(x, y) ? UI_NAV_PRESS_WITHHELD : UI_NAV_PRESS_PAGE;
}

static void track(ui_nav_touch_t *t, int x, int y)
{
    t->x = x;
    t->y = y;
    const int dx = abs(x - t->x0), dy = abs(y - t->y0);
    if (dx > t->maxdev) t->maxdev = dx;
    if (dy > t->maxdev) t->maxdev = dy;
}

ui_nav_act_t ui_nav_touch_move(ui_nav_touch_t *t, int x, int y, bool strip_open, bool can_open)
{
    if (!t->down) return UI_NAV_ACT_NONE;
    track(t, x, y);
    const int up = t->y0 - y, side = abs(x - t->x0);
    if (t->mode == UI_NAV_PRESS_PAGE && !strip_open && can_open && t->y0 >= UI_NAV_SWIPE_UP_Y &&
        up >= UI_NAV_SWIPE_UP_MIN && up > side) {
        t->mode = UI_NAV_PRESS_TAKEN;
        return UI_NAV_ACT_OPEN;
    }
    return UI_NAV_ACT_NONE;
}

void ui_nav_touch_pager_drag(ui_nav_touch_t *t)
{
    if (!t->down || t->mode != UI_NAV_PRESS_PAGE) return;
    t->mode = UI_NAV_PRESS_TAKEN;
    t->pager_drag = true;
}

int ui_nav_swipe_dir(const ui_nav_touch_t *t)
{
    const int dx = t->x - t->x0, dy = t->y - t->y0;
    if (abs(dx) < UI_NAV_SWIPE_MIN || abs(dx) <= abs(dy)) return 0;
    return dx < 0 ? -1 : 1;
}

static ui_nav_act_t swipe_act(const ui_nav_touch_t *t)
{
    const int d = ui_nav_swipe_dir(t);
    return d < 0 ? UI_NAV_ACT_NEXT : d > 0 ? UI_NAV_ACT_PREV : UI_NAV_ACT_NONE;
}

ui_nav_act_t ui_nav_touch_up(ui_nav_touch_t *t, bool strip_open, bool home_band)
{
    if (!t->down) return UI_NAV_ACT_NONE;
    t->down = false;
    switch (t->mode) {
    case UI_NAV_PRESS_WITHHELD: {
        const ui_nav_act_t a = swipe_act(t);
        return a != UI_NAV_ACT_NONE ? a : UI_NAV_ACT_CLOSE;
    }
    case UI_NAV_PRESS_TAKEN:
        return t->pager_drag ? swipe_act(t) : UI_NAV_ACT_NONE;
    default:
        if (!strip_open && home_band && t->maxdev < UI_NAV_TAP_SLOP && ui_nav_in_band(t->x0, t->y0) &&
            ui_nav_in_band(t->x, t->y))
            return UI_NAV_ACT_OPEN;
        return UI_NAV_ACT_NONE;
    }
}

int ui_nav_step(int cur, int n, ui_nav_act_t act)
{
    if (act == UI_NAV_ACT_NEXT) return cur + 1 < n ? cur + 1 : -1;
    if (act == UI_NAV_ACT_PREV) return cur > 0 && cur - 1 < n ? cur - 1 : -1;
    return -1;
}
