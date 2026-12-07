/*
 * The navigation on the device (design/patterns/navigation.md; design/screens/keyboard/navigation.md;
 * design/components/keyboard/{page-indicator,navigation-strip}.md): the page indicator and the navigation strip over
 * the bottom of the pager, the swipe that cuts to the neighbouring page, and the touches that open, use and close the
 * strip. The rules are ui_nav_core.c's (host-tested); this file draws and feeds them.
 *
 * Both objects are children of the ui root, above the pager: they move with the pixel shift, hide with the UI under
 * the ambient clock, sit under every overlay on lv_layer_top() (a Settings sub-page or confirmation, the toast, the
 * level bar) and lv_layer_sys() (the start-up screen). Every part is drawn in LV_EVENT_DRAW_MAIN from the theme's
 * tokens at that moment, so a theme change (one full repaint) recolours and re-rounds them with no code here.
 *
 *   indicator   one mark per pager page at y 460 (ui_nav_row): the current page 24 x 4 in accent, the others 8 x 4 in
 *               track -- on Home over an image (imaging_bg_on_image) in image.track. It is chrome: shown while the
 *               chrome is (protect: hidden 10 s after the last touch, shown on a touch) and the strip is closed and
 *               the page is not in a sub-page of its own (a Quick Actions folder, ui_screen_t.sub_page). No touch
 *               target of its own.
 *   strip       16, 400, 448 x 64 in surface-2 with a line rim (radius.card), one target per page across it, each a
 *               28 px glyph (ui_nav_icons.c) in text-2; the current page's glyph in accent on a raise pill
 *               (radius.control), a pressed target's glyph in text on a raise pill while held. Opens with a swipe up
 *               from the bottom edge or a tap on the indicator band on Home; closes when the chrome hides (10 s
 *               after the last touch, or a toast or the level bar hiding it), at once after a selection, on a tap
 *               outside it (withheld from the page), when something covers the page or the display leaves ON
 *               (dimmed, off, ambient) or the page enters a sub-page.
 *   page swipe  LVGL decides who a drag belongs to (sliders and folder pages keep theirs, LV_OBJ_FLAG_SCROLL_CHAIN);
 *               when it gives a drag to the pager, the press is taken from the page (PRESS_LOST, then the input waits
 *               for the lift) and the pager never scrolls: the lift decides, and a page change is a cut (one full
 *               repaint, no slide).
 *
 * Touch path: nav_read() wraps the pointer's read callback outermost (M80_PHASE_UI order 1300: after power's wake
 * swallow, safe mode's home hold and Home's corner-panel rule, so a press any of them swallowed never reaches the
 * navigation -- the first touch on a dark screen only wakes it). LVGL task only.
 *
 * dbg.ui keys (appstate): "nav" -- "indicator", "strip" or "hidden" (what the navigation draws now); "dock" -- kept for
 * the tests and tools that read it: "shown" while the indicator or the strip is drawn, else "hidden".
 * GET dbg.nav: {"pages": [names], "glyphs": [names], "current": i, "nav": as above, "pressed": target or -1,
 * "on_image": bool, "sub_page": bool, "can_open": bool, "row": [x, y, w, h], "targets": [[x, w], ...], "pill": [w, h],
 * "opens": n, "selects": n, "swipes": n, "withheld": n} -- counters since boot.
 */
#include <string.h>
#include "ui.h"
#include "ui_screen.h"
#include "ui_internal.h"
#include "ui_nav_core.h"
#include "ui_nav_icons.h"
#include "appstate.h"
#include "esp_log.h"
#include "esp_lvgl_port.h"

static const char *TAG = "ui.nav";

/* Weak references (these components REQUIRES ui, so ui cannot require them; both are linked into every image):
 * imaging-fw's "Home is drawn over an image" (imaging.h) and power's display state (power_core.h, 0 = POWER_ON). */
extern bool imaging_bg_on_image(void) __attribute__((weak));
extern int power_core_state(void) __attribute__((weak));

static lv_obj_t *s_ind;                        /* the indicator row */
static lv_obj_t *s_strip;                      /* the strip body; the targets are its children */
static lv_obj_t *s_target[UI_NAV_PAGES_MAX];
static int s_n;                                /* pager pages */
static bool s_strip_open;
static int s_pressed = -1;                     /* strip target held, -1 none */
static const char *s_published;                /* the "nav" value last published */
static bool s_cutting;                         /* a cut of ours is scrolling the pager */
static ui_nav_touch_t s_touch;                 /* the press in progress */
static lv_obj_t *s_press_obj;                  /* what LVGL pressed for it (indev PRESSED), to cancel it */
static uint32_t s_opens, s_selects, s_swipes, s_withheld;

/* ------------------------------------------------------------------------------------------------ state */
static int cur(void) { return ui_pager_active(); }

static bool sub_page(void)
{
    const ui_screen_t *s = ui_pager_screen(cur());
    return s && s->sub_page && s->sub_page();
}

static bool on_image(void)
{
    const ui_screen_t *s = ui_pager_screen(cur());
    return s && strcmp(s->name, "home") == 0 && imaging_bg_on_image && imaging_bg_on_image();
}

/* A page swipe or the strip may act: a pager page of two or more is what the screen shows. */
static bool nav_allowed(void) { return s_n >= 2 && ui_pager_page_shown() && !sub_page(); }

static bool can_open(void) { return nav_allowed() && !(power_core_state && power_core_state() != 0); }

static void set_hidden(lv_obj_t *o, bool hidden)
{
    if (o && hidden != lv_obj_has_flag(o, LV_OBJ_FLAG_HIDDEN)) {
        if (hidden) lv_obj_add_flag(o, LV_OBJ_FLAG_HIDDEN); /* (invalidates the object's area) */
        else lv_obj_remove_flag(o, LV_OBJ_FLAG_HIDDEN);
    }
}

/* What shows follows the chrome, the strip and the page; publishes dbg.ui "nav" and "dock" when it changes. */
static void apply(void)
{
    if (!s_ind) return;
    const bool strip = s_strip_open;
    const bool ind = !strip && !ui_chrome_hidden() && !sub_page();
    set_hidden(s_strip, !strip);
    set_hidden(s_ind, !ind);
    const char *v = strip ? "strip" : ind ? "indicator" : "hidden";
    if (v != s_published) {
        s_published = v;
        appstate_set_ui_text("nav", v);
        appstate_set_ui_text("dock", strip || ind ? "shown" : "hidden");
    }
}

static void strip_set_open(bool open)
{
    if (open == s_strip_open) return;
    s_strip_open = open;
    s_pressed = -1;
    if (open) s_opens++;
    ESP_LOGI(TAG, "strip %s", open ? "open" : "closed");
    apply();
}

/* ------------------------------------------------------------------------------------------------ drawing */
static const lv_image_dsc_t *glyph_dsc(int k)
{
    static lv_image_dsc_t dsc[UI_NAV_PAGES_MAX]; /* static: LVGL may key caches by the source pointer */
    const ui_screen_t *s = ui_pager_screen(k);
    if (!s || k < 0 || k >= UI_NAV_PAGES_MAX) return NULL;
    lv_image_dsc_t *d = &dsc[k];
    if (!d->data) {
        const ui_nav_icon_t *ic = ui_nav_icon_find(ui_nav_glyph_for(s->name), UI_NAV_GLYPH);
        if (!ic) return NULL;
        d->header.magic = LV_IMAGE_HEADER_MAGIC;
        d->header.cf = LV_COLOR_FORMAT_A8;
        d->header.w = ic->size;
        d->header.h = ic->size;
        d->header.stride = ic->size;
        d->data_size = (uint32_t)ic->size * ic->size;
        d->data = ic->a8;
    }
    return d;
}

/* r (screen geometry) moved by the object's offset from where it sits at rest (the pixel shift moves the root) */
static lv_area_t at(lv_obj_t *o, ui_nav_rect_t rest_origin, ui_nav_rect_t r)
{
    lv_area_t a;
    lv_obj_get_coords(o, &a);
    const int dx = a.x1 - rest_origin.x, dy = a.y1 - rest_origin.y;
    lv_area_t b = {r.x + dx, r.y + dy, r.x + dx + r.w - 1, r.y + dy + r.h - 1};
    return b;
}

static void fill(lv_layer_t *layer, const lv_area_t *a, lv_color_t c, lv_opa_t opa, int radius)
{
    lv_draw_rect_dsc_t d;
    lv_draw_rect_dsc_init(&d);
    d.bg_color = c;
    d.bg_opa = opa;
    d.radius = radius;
    lv_draw_rect(layer, &d, a);
}

static void ind_draw(lv_event_t *e)
{
    lv_obj_t *o = lv_event_get_current_target(e);
    lv_layer_t *layer = lv_event_get_layer(e);
    const int c = cur(), r = ui_nav_mark_radius(ui_radius(UI_RADIUS_BADGE));
    const bool img = on_image();
    const ui_nav_rect_t row = ui_nav_row(s_n);
    for (int k = 0; k < s_n; k++) {
        const lv_area_t a = at(o, row, ui_nav_mark(s_n, c, k));
        if (k == c) fill(layer, &a, ui_color(UI_TK_ACCENT), LV_OPA_COVER, r);
        else if (img) fill(layer, &a, lv_color_hex(UI_IMAGE_TRACK_RGB888), UI_IMAGE_TRACK_OPA, r);
        else fill(layer, &a, ui_color(UI_TK_TRACK), LV_OPA_COVER, r);
    }
}

static void strip_draw(lv_event_t *e)
{
    lv_obj_t *o = lv_event_get_current_target(e);
    lv_area_t a;
    lv_obj_get_coords(o, &a);
    lv_draw_rect_dsc_t d;
    lv_draw_rect_dsc_init(&d);
    d.bg_color = ui_color(UI_TK_SURFACE_2);
    d.bg_opa = LV_OPA_COVER;
    d.border_color = ui_color(UI_TK_LINE);
    d.border_width = UI_SIZE_HAIRLINE;
    d.border_opa = LV_OPA_COVER;
    d.radius = ui_radius(UI_RADIUS_CARD);
    lv_draw_rect(lv_event_get_layer(e), &d, &a);
}

static void target_draw(lv_event_t *e)
{
    lv_obj_t *o = lv_event_get_current_target(e);
    lv_layer_t *layer = lv_event_get_layer(e);
    const int k = (int)(intptr_t)lv_event_get_user_data(e), c = cur();
    const ui_nav_rect_t t = ui_nav_target(s_n, k);
    const bool current = k == c, pressed = k == s_pressed && !current;
    if (current || pressed) {
        const lv_area_t p = at(o, t, ui_nav_pill(s_n, k));
        fill(layer, &p, ui_color(UI_TK_RAISE), LV_OPA_COVER, ui_radius(UI_RADIUS_CONTROL));
    }
    const lv_image_dsc_t *g = glyph_dsc(k);
    if (!g) return;
    const ui_nav_rect_t gr = {t.x + (t.w - UI_NAV_GLYPH) / 2, t.y + (t.h - UI_NAV_GLYPH) / 2, UI_NAV_GLYPH,
                              UI_NAV_GLYPH};
    const lv_area_t ga = at(o, t, gr);
    lv_draw_image_dsc_t img;
    lv_draw_image_dsc_init(&img);
    img.src = g;
    img.recolor = ui_color(current ? UI_TK_ACCENT : pressed ? UI_TK_TEXT : UI_TK_TEXT_2);
    img.recolor_opa = LV_OPA_COVER;
    lv_draw_image(layer, &img, &ga);
}

static void invalidate_pill(int k)
{
    if (k < 0 || k >= s_n || !s_target[k]) return;
    const ui_nav_rect_t t = ui_nav_target(s_n, k);
    lv_area_t p = at(s_target[k], t, ui_nav_pill(s_n, k));
    lv_obj_invalidate_area(s_target[k], &p);
}

/* ------------------------------------------------------------------------------------------------ the strip's targets */
static void target_event(lv_event_t *e)
{
    const lv_event_code_t code = lv_event_get_code(e);
    const int k = (int)(intptr_t)lv_event_get_user_data(e);
    if (code == LV_EVENT_PRESSED) {
        s_pressed = k;
        if (k != cur()) invalidate_pill(k); /* the pressed look: the pill box only */
    } else if (code == LV_EVENT_RELEASED || code == LV_EVENT_PRESS_LOST) {
        if (s_pressed == k) {
            s_pressed = -1;
            if (k != cur()) invalidate_pill(k);
        }
    } else if (code == LV_EVENT_CLICKED) {
        /* a tap on a target: that page (a cut) and the strip closes; on the current page's target it only closes */
        s_selects++;
        if (k != cur() && nav_allowed()) ui_pager_cut(k);
        strip_set_open(false);
    }
}

/* ------------------------------------------------------------------------------------------------ the pager's drag */
/* The press in progress is taken from the page: the pressed object hears PRESS_LOST (as when a press slides off it, so
 * the Deck, sliders and buttons cancel), and the input ignores the finger until it lifts. LVGL task. */
static void take_press(lv_indev_t *in, lv_obj_t *act)
{
    if (act && lv_obj_is_valid(act)) lv_obj_send_event(act, LV_EVENT_PRESS_LOST, in);
    s_press_obj = NULL;
    lv_indev_reset(in, NULL);
    lv_indev_wait_release(in);
}

static void pager_scroll_begin(lv_event_t *e)
{
    if (s_cutting || lv_event_get_param(e)) return; /* our own cut, or an animation */
    lv_indev_t *in = lv_indev_active();
    if (!in || lv_indev_get_scroll_obj(in) != ui_pager_obj()) return;
    /* a finger drags the pager: no slide; the lift decides (ui_nav_touch_up) */
    ui_nav_touch_pager_drag(&s_touch);
    take_press(in, lv_indev_get_active_obj());
}

void ui_nav_cutting(bool cutting) { s_cutting = cutting; }

/* ------------------------------------------------------------------------------------------------ acts */
static void act_async(void *p)
{
    const ui_nav_act_t act = (ui_nav_act_t)(intptr_t)p;
    switch (act) {
    case UI_NAV_ACT_OPEN:
        if (can_open()) strip_set_open(true);
        break;
    case UI_NAV_ACT_CLOSE:
        strip_set_open(false);
        break;
    case UI_NAV_ACT_NEXT:
    case UI_NAV_ACT_PREV: {
        const int to = ui_nav_step(cur(), s_n, act);
        if (to >= 0 && nav_allowed()) {
            s_swipes++;
            ui_pager_cut(to); /* the strip, if open, stays open: its pill moves with the page */
        }
        break;
    }
    default:
        break;
    }
}

static void post(ui_nav_act_t act)
{
    if (act != UI_NAV_ACT_NONE) lv_async_call(act_async, (void *)(intptr_t)act);
}

/* ------------------------------------------------------------------------------------------------ the touch path */
static lv_indev_read_cb_t s_prev_read;

static void nav_read(lv_indev_t *indev, lv_indev_data_t *data)
{
    s_prev_read(indev, data);
    if (!s_ind) return;
    const bool pressed = data->state == LV_INDEV_STATE_PRESSED;
    /* in the UI's own coordinates: the pixel shift moves the strip with everything else (up to 3 px) */
    int32_t dx, dy;
    ui_display_get_offset(&dx, &dy);
    const int x = (int)(data->point.x - dx), y = (int)(data->point.y - dy);
    if (pressed && !s_touch.down) {
        ui_nav_touch_down(&s_touch, x, y, s_strip_open);
        s_press_obj = NULL;
        if (s_touch.mode == UI_NAV_PRESS_WITHHELD) s_withheld++;
    } else if (pressed) {
        /* (can_open() looks at the layers: only asked while a swipe up may be under way) */
        const bool may_open = s_touch.mode == UI_NAV_PRESS_PAGE && !s_strip_open &&
                              s_touch.y0 >= UI_NAV_SWIPE_UP_Y && can_open();
        if (ui_nav_touch_move(&s_touch, x, y, s_strip_open, may_open) == UI_NAV_ACT_OPEN) {
            take_press(indev, s_press_obj); /* a swipe up: the page under the finger never acts on it */
            strip_set_open(true);
        }
    } else if (s_touch.down) {
        const bool band = can_open() && ui_home_shown();
        post(ui_nav_touch_up(&s_touch, s_strip_open, band));
    }
    if (pressed && s_touch.mode == UI_NAV_PRESS_WITHHELD) data->state = LV_INDEV_STATE_RELEASED;
}

/* LVGL's PRESSED for the press in progress names the object it pressed (event param), to cancel it on a swipe up. */
static void indev_event(lv_event_t *e)
{
    if (lv_event_get_code(e) == LV_EVENT_PRESSED) s_press_obj = (lv_obj_t *)lv_event_get_param(e);
}

static void nav_input(m80_link_t *link)
{
    (void)link;
    for (lv_indev_t *i = lv_indev_get_next(NULL); i; i = lv_indev_get_next(i)) {
        if (lv_indev_get_type(i) == LV_INDEV_TYPE_POINTER && !s_prev_read && lv_indev_get_read_cb(i)) {
            s_prev_read = lv_indev_get_read_cb(i);
            lv_indev_set_read_cb(i, nav_read);
            lv_indev_add_event_cb(i, indev_event, LV_EVENT_PRESSED, NULL);
        }
    }
    if (!s_prev_read) ESP_LOGW(TAG, "no touch input: the navigation gestures are off");
}
/* outermost: after power (1000), safe mode's home hold (1100) and Home's corner-panel rule (1200) */
M80_INIT(nav_input, M80_PHASE_UI, 1300, nav_input);

/* ------------------------------------------------------------------------------------------------ from ui.c */
void ui_nav_create(lv_obj_t *root, lv_obj_t *pager, int n)
{
    s_n = n < UI_NAV_PAGES_MAX ? n : UI_NAV_PAGES_MAX;
    lv_obj_add_event_cb(pager, pager_scroll_begin, LV_EVENT_SCROLL_BEGIN, NULL);

    const ui_nav_rect_t row = ui_nav_row(s_n);
    s_ind = ui_box(root);
    lv_obj_set_pos(s_ind, row.x, row.y);
    lv_obj_set_size(s_ind, row.w, row.h);
    lv_obj_add_event_cb(s_ind, ind_draw, LV_EVENT_DRAW_MAIN, NULL);

    s_strip = ui_box(root);
    lv_obj_set_pos(s_strip, UI_NAV_STRIP_X, UI_NAV_STRIP_Y);
    lv_obj_set_size(s_strip, UI_NAV_STRIP_W, UI_NAV_STRIP_H);
    lv_obj_add_event_cb(s_strip, strip_draw, LV_EVENT_DRAW_MAIN, NULL);
    for (int k = 0; k < s_n; k++) {
        const ui_nav_rect_t t = ui_nav_target(s_n, k);
        lv_obj_t *o = ui_box(s_strip);
        lv_obj_set_pos(o, t.x - UI_NAV_STRIP_X, t.y - UI_NAV_STRIP_Y);
        lv_obj_set_size(o, t.w, t.h);
        lv_obj_add_flag(o, LV_OBJ_FLAG_CLICKABLE);
        lv_obj_add_event_cb(o, target_draw, LV_EVENT_DRAW_MAIN, (void *)(intptr_t)k);
        lv_obj_add_event_cb(o, target_event, LV_EVENT_ALL, (void *)(intptr_t)k);
        s_target[k] = o;
    }
    lv_obj_add_flag(s_strip, LV_OBJ_FLAG_HIDDEN);
    s_published = NULL;
    apply();
    ESP_LOGI(TAG, "navigation: %d pages, indicator %d..%d", s_n, row.x, row.x + row.w);
}

void ui_nav_page_changed(void)
{
    /* the indicator's current mark and the strip's pill move in the same frame as the page (a cut repaints them) */
    if (s_ind) lv_obj_invalidate(s_ind);
    if (s_strip && s_strip_open) lv_obj_invalidate(s_strip);
    apply();
}

void ui_nav_chrome_changed(bool hidden)
{
    if (hidden) strip_set_open(false); /* 10 s after the last touch, or a toast / the level bar taking the box */
    apply();
}

void ui_nav_refresh(void)
{
    if (!s_ind) return;
    if (s_strip_open && !can_open()) strip_set_open(false); /* covered, dimmed, off, a sub-page */
    apply();
}

/* ------------------------------------------------------------------------------------------------ dbg.nav */
static void put_rect(m80_cbor_writer_t *w, ui_nav_rect_t r)
{
    m80_cbor_array_begin(w);
    m80_cbor_put_int(w, r.x);
    m80_cbor_put_int(w, r.y);
    m80_cbor_put_int(w, r.w);
    m80_cbor_put_int(w, r.h);
    m80_cbor_array_end(w);
}

static int get_nav(void *ctx, const m80_msg_t *m, m80_reply_t *r)
{
    (void)ctx;
    (void)m;
    const bool locked = s_ind != NULL;
    if (locked && !lvgl_port_lock(1000)) return M80_ERR_BUSY;
    m80_cbor_writer_t *w = &r->w;
    m80_cbor_map_begin(w);
    m80_cbor_put_text(w, "pages");
    m80_cbor_array_begin(w);
    for (int k = 0; k < s_n; k++) m80_cbor_put_text(w, ui_pager_screen(k)->name);
    m80_cbor_array_end(w);
    m80_cbor_put_text(w, "glyphs");
    m80_cbor_array_begin(w);
    for (int k = 0; k < s_n; k++) m80_cbor_put_text(w, ui_nav_glyph_for(ui_pager_screen(k)->name));
    m80_cbor_array_end(w);
    m80_cbor_kv_int(w, "current", locked ? cur() : -1);
    m80_cbor_kv_text(w, "nav", s_published ? s_published : "hidden");
    m80_cbor_kv_int(w, "pressed", s_pressed);
    m80_cbor_kv_bool(w, "on_image", locked && on_image());
    m80_cbor_kv_bool(w, "sub_page", locked && sub_page());
    m80_cbor_kv_bool(w, "can_open", locked && can_open());
    m80_cbor_put_text(w, "row");
    put_rect(w, ui_nav_row(s_n));
    m80_cbor_put_text(w, "targets");
    m80_cbor_array_begin(w);
    for (int k = 0; k < s_n; k++) {
        const ui_nav_rect_t t = ui_nav_target(s_n, k);
        m80_cbor_array_begin(w);
        m80_cbor_put_int(w, t.x);
        m80_cbor_put_int(w, t.w);
        m80_cbor_array_end(w);
    }
    m80_cbor_array_end(w);
    const ui_nav_rect_t p = ui_nav_pill(s_n, 0);
    m80_cbor_put_text(w, "pill");
    m80_cbor_array_begin(w);
    m80_cbor_put_int(w, p.w);
    m80_cbor_put_int(w, p.h);
    m80_cbor_array_end(w);
    m80_cbor_kv_uint(w, "opens", s_opens);
    m80_cbor_kv_uint(w, "selects", s_selects);
    m80_cbor_kv_uint(w, "swipes", s_swipes);
    m80_cbor_kv_uint(w, "withheld", s_withheld);
    m80_cbor_map_end(w);
    if (locked) lvgl_port_unlock();
    return 0;
}
M80_SETTING(dbg_nav, .key = "dbg.nav", .get = get_nav);
