/*
 * Home (docs/contracts/home/README.md "On the device: Home"; design/screens/keyboard/home.md,
 * design/patterns/home-widgets.md, design/components/keyboard/{clock,chip,widget-panel,image-background}.md): the
 * first pager page, a lock screen -- the time over the background, the computer chip, and the widgets the computer's
 * profile section home.cbor names, stacked in panels from y 132.
 *
 * Layouts (dbg.home "state"):
 *   none      no computer (appstate_linked() false): color.bg, no image, no widget, chip "NO COMPUTER" (off dot, muted),
 *             the large time and date
 *   idle      linked, no widget shown: the background, the chip centred at y 16 (cut at 288 px while the corner item
 *             shows), the large time box 16, 140, 448 x 136, the large date at y 288
 *   widgets   linked, a widget shown (or the corner item's panel open): the compact time box 16, 16, 448 x 78, the date
 *             line at y 100 (date, 16 px, chip; the pair centred on x 240), the panels from y 132, 12 apart
 * Time unknown (appstate_time_valid() false): "--:--" in muted in the time box in use; large: "TIME NOT SET" in place
 * of the date; compact: the chip alone on the date line (the design; docs/contracts/home/README.md, "States and layout").
 *
 * Repaint (the contract's "Repaint"): a layout change -- the widgets shown, a widget's height or layout_gen, the
 * background, idle <-> widgets, linked <-> no computer, the corner panel opening or closing -- is one full repaint:
 * the background is asked of imaging-fw first; once it is READY or FAILED (or after 1 s, decision H8: then the layout
 * goes first and the image follows with one more repaint) it is committed in the same LVGL call that deletes the old
 * panels (release), places the clock, date and chip for the new layout and look, draws the panels and builds the
 * widgets. Otherwise each built widget's refresh runs and only its own boxes change; the clock repaints its box once a
 * minute, the date once a day, the chip on a name or link change. Panels are drawn once per layout and never by Home
 * again. When imaging-fw commits a change of its own (wallpaper rotation, a selection that appears or goes) and the
 * on-image set no longer matches, Home rebuilds in the same frame (a display LV_EVENT_REFR_START listener), so that
 * repaint stays one.
 *
 * Over an image every colour Home draws is from the on-image set (UI_IMAGE_*): clock image.text, date and chip
 * image.text-2, "--:--" image.muted; the chip's dot stays color.ok. With no image: theme tokens.
 *
 * The corner item (home_corner.h, H3; rules 1 to 8): the target at 392, 10 above everything of Home's while its
 * visible() is true (never with no computer); a tap toggles its panel, which replaces the widgets (the widgets layout,
 * the background frozen); while it is open a press anywhere else closes it and is not delivered (this file wraps the
 * touch read, outermost), a press on it restarts its close timer; it also closes on panel_close_ms without a touch,
 * the display leaving ON, the link going, visible() false, Home no longer shown, home_corner_panel_close().
 *
 * Published: dbg.ui "clock", "date", "link" (the chip's text), "strip1".."strip3" (home_strip.c); GET dbg.clock.
 * LVGL task only (create, refresh, the listeners), except home_corner_panel_open().
 */
#include <stdio.h>
#include <string.h>
#include <time.h>
#include "appstate.h"
#include "clock.h"
#include "esp_log.h"
#include "esp_timer.h"
#include "home_internal.h"
#include "imaging.h"
#include "power_core.h"
#include "profile.h"
#include "ui.h"
#include "ui_screen.h"

static const char *TAG = "home";

enum { MODE_NONE = 0, MODE_IDLE, MODE_WIDGETS };
static const char *const MODE_NAME[] = {"none", "idle", "widgets"};
static const char *const BG_NAME[] = {"none", "wallpaper", "artwork"};

/* geometry (screen px; design/screens/keyboard/home.md "Layout") */
#define CLOCK_L_Y 140
#define CLOCK_S_Y 16
#define DATE_L_Y 288
#define LINE_Y 100            /* the date line */
#define LINE_GAP 16           /* between the date and the chip */
#define CHIP_IDLE_Y 16
#define CHIP_IDLE_H 24
#define CHIP_LINE_H 20
#define CHIP_TEXT_X 16        /* dot 8, gap 8 (space.2) */
#define BG_WAIT_MS 1000       /* decision H8 */
#define SHOWN_MAX (HOME_SHOWN_MAX + 1)

typedef struct {
    home_widget_t *w;
    int entry;                /* index in s_sec, -1 for media */
    int16_t y, h;
    uint32_t gen;
    uint32_t hash;            /* of the entry's bytes: a changed entry is a changed layout */
} item_t;

typedef struct {
    int mode;
    bool panel;               /* the corner item's panel replaces the widgets */
    bool on_image;
    int n;
    item_t item[SHOWN_MAX];
} layout_t;

typedef struct {
    int mode;                 /* imaging_bg_mode_t */
    bool has;
    uint8_t sha[32];
} bg_t;

static struct {
    lv_obj_t *page;
    lv_obj_t *clock_box[2], *clock[2]; /* [0] large, [1] compact */
    home_ink_t clock_ink[2];
    lv_obj_t *date_box, *date[2];      /* [0] the large date (in its 448 px box), [1] the date line's */
    home_ink_t date_ink[2];
    lv_obj_t *chip, *chip_dot, *chip_text;
    home_ink_t chip_ink;
    ui_token_t dot_tk;
    lv_obj_t *panel[SHOWN_MAX];
    lv_obj_t *target, *cpanel;
    home_corner_t *target_c, *cpanel_c; /* the item they were built for */
    layout_t built;
    bool built_valid, in_rebuild;
    bg_t asked;
    bool asked_valid, bg_pending;
    uint32_t bg_t0;
    volatile bool panel_open;
    uint32_t panel_touch_ms;
    uint32_t repaints;
    int strip_slots;                   /* "strip<k>" published so far */
} H;

static home_section_t s_sec;           /* the active section as last read (LVGL task) */

static uint32_t now_ms(void) { return (uint32_t)(esp_timer_get_time() / 1000); }

static void set_hidden(lv_obj_t *o, bool hidden)
{
    if (hidden == lv_obj_has_flag(o, LV_OBJ_FLAG_HIDDEN)) return;
    if (hidden) lv_obj_add_flag(o, LV_OBJ_FLAG_HIDDEN);
    else lv_obj_remove_flag(o, LV_OBJ_FLAG_HIDDEN);
}

/* ------------------------------------------------------------------------------------------------ colours */
void home_ink_init(home_ink_t *k, lv_obj_t *obj, int tk0)
{
    *k = (home_ink_t){.obj = obj, .tk = tk0};
}

void home_ink_set(home_ink_t *k, int tk, bool on_image, uint32_t rgb)
{
    if (tk != k->tk) {
        lv_obj_replace_style(k->obj, ui_style_text((ui_token_t)k->tk), ui_style_text((ui_token_t)tk), 0);
        k->tk = tk;
    }
    if (on_image && (!k->image || rgb != k->rgb)) {
        lv_obj_set_style_text_color(k->obj, lv_color_hex(rgb), 0);
        k->image = true;
        k->rgb = rgb;
    } else if (!on_image && k->image) {
        lv_obj_remove_local_style_prop(k->obj, LV_STYLE_TEXT_COLOR, 0);
        k->image = false;
    }
}

void home_panel_style(lv_obj_t *p, bool on_image)
{
    lv_obj_set_style_radius(p, ui_radius(UI_RADIUS_FRAME), 0);
    lv_obj_set_style_border_width(p, UI_SIZE_HAIRLINE, 0);
    /* the rim is drawn inside the edge and is no padding: a widget places its parts from the panel's own top left, as
     * the design measures them (LVGL would start the content after the border) */
    lv_obj_set_style_pad_all(p, -UI_SIZE_HAIRLINE, 0);
    if (on_image) {
        lv_obj_set_style_bg_color(p, lv_color_hex(UI_IMAGE_PANEL_RGB888), 0);
        lv_obj_set_style_bg_opa(p, UI_IMAGE_PANEL_OPA, 0);
        lv_obj_set_style_border_color(p, lv_color_hex(UI_IMAGE_LINE_RGB888), 0);
        lv_obj_set_style_border_opa(p, UI_IMAGE_LINE_OPA, 0);
    } else {
        lv_obj_add_style(p, ui_style_bg(UI_TK_SURFACE), 0);
        lv_obj_add_style(p, ui_style_border(UI_TK_LINE), 0);
    }
}

/* ------------------------------------------------------------------------------------------------ texts */
/* The width of s[0..n) in the chip's and the date's role (type.mono-s with its tracking), as LVGL lays it out. */
static int mono_width(void *ctx, const char *s, size_t n)
{
    (void)ctx;
    char buf[HOME_CHIP_TEXT + 8];
    if (n >= sizeof buf) n = sizeof buf - 1;
    memcpy(buf, s, n);
    buf[n] = '\0';
    lv_point_t sz;
    lv_text_get_size(&sz, buf, ui_font(UI_TYPE_MONO_S), ui_type_info(UI_TYPE_MONO_S)->tracking, 0, LV_COORD_MAX,
                     LV_TEXT_FLAG_NONE);
    return (int)sz.x;
}

/* The clock, the date and the chip for the layout drawn now: their texts, colours and places. Only what changed is
 * touched (a minute repaints the time box, a day the date, a name or link change the chip). */
static void texts(void)
{
    const bool known = appstate_time_valid(); /* a TIME_SET, or kept across a restart (docs/contracts/clock/) */
    const bool linked = H.built.mode != MODE_NONE;
    const bool compact = H.built.mode == MODE_WIDGETS;
    const bool img = H.built.on_image;
    char clk[8] = "--:--", date[48] = "";
    struct tm tm;
    if (known) {
        const time_t now = time(NULL);
        localtime_r(&now, &tm);
        clock_format_hm(clk, sizeof clk, tm.tm_hour, tm.tm_min, clock_h12());
        if (compact) home_date_short(&tm, date, sizeof date);
        else home_date_long(&tm, date, sizeof date);
    }

    /* the time: in the box of the layout in use; "--:--" is a placeholder, in muted */
    const int c = compact ? 1 : 0;
    set_hidden(H.clock_box[c ^ 1], true);
    set_hidden(H.clock_box[c], false);
    home_ink_set(&H.clock_ink[c], known ? UI_TK_TEXT : UI_TK_MUTED, img,
                 known ? UI_IMAGE_TEXT_RGB888 : UI_IMAGE_MUTED_RGB888);
    ui_label_update(H.clock[c], clk, "clock");

    /* the chip's text: the computer's name, or NO COMPUTER */
    char name[HOME_CHIP_TEXT], shown[HOME_CHIP_TEXT + 4];
    if (linked) {
        char prof[50] = "", host[64] = "";
        profile_active_name(prof, sizeof prof);
        appstate_get_host_name(host, sizeof host);
        home_chip_name(prof, host, name, sizeof name);
    } else {
        snprintf(name, sizeof name, "NO COMPUTER");
    }

    /* the date and the room it leaves the chip */
    int date_w = 0;
    if (!compact) {
        set_hidden(H.date[1], true);
        set_hidden(H.date_box, false);
        home_ink_set(&H.date_ink[0], known ? UI_TK_TEXT_2 : UI_TK_MUTED, img, UI_IMAGE_TEXT_2_RGB888);
        ui_label_update(H.date[0], known ? date : "TIME NOT SET", "date");
    } else {
        set_hidden(H.date_box, true);
        set_hidden(H.date[1], !known);
        home_ink_set(&H.date_ink[1], UI_TK_TEXT_2, img, UI_IMAGE_TEXT_2_RGB888);
        ui_label_update(H.date[1], date, "date");
        if (known) date_w = mono_width(NULL, date, strlen(date));
    }
    int room = HOME_BOX_W;
    if (!compact && H.target) room = HOME_CHIP_IDLE_MAX_W_CORNER;     /* rule 3: the idle chip ends by x 384 */
    if (compact && known) room = HOME_BOX_W - date_w - LINE_GAP;
    const int text_w = home_cut(name, room - CHIP_TEXT_X, mono_width, NULL, shown, sizeof shown);
    const int chip_w = CHIP_TEXT_X + text_w;
    ui_label_update(H.chip_text, shown, "link");
    home_ink_set(&H.chip_ink, linked ? UI_TK_TEXT_2 : UI_TK_MUTED, img && linked, UI_IMAGE_TEXT_2_RGB888);
    const ui_token_t dot = linked ? UI_TK_OK : UI_TK_OFF;
    if (dot != H.dot_tk) {
        lv_obj_replace_style(H.chip_dot, ui_style_bg(H.dot_tk), ui_style_bg(dot), 0);
        H.dot_tk = dot;
    }

    /* places */
    if (!compact) {
        lv_obj_set_size(H.chip, chip_w, CHIP_IDLE_H);
        lv_obj_set_pos(H.chip, HOME_X0 + (HOME_BOX_W - chip_w) / 2, CHIP_IDLE_Y);
        lv_obj_set_pos(H.chip_dot, 0, (CHIP_IDLE_H - 8) / 2);
        lv_obj_set_pos(H.chip_text, CHIP_TEXT_X, (CHIP_IDLE_H - UI_TYPE_LINE_MONO_S) / 2);
    } else {
        const int pair = known ? date_w + LINE_GAP + chip_w : chip_w;
        const int x0 = HOME_X0 + (HOME_BOX_W - pair) / 2;
        if (known) lv_obj_set_pos(H.date[1], x0, LINE_Y);
        lv_obj_set_size(H.chip, chip_w, CHIP_LINE_H);
        lv_obj_set_pos(H.chip, known ? x0 + date_w + LINE_GAP : x0, LINE_Y);
        lv_obj_set_pos(H.chip_dot, 0, (CHIP_LINE_H - 8) / 2);
        lv_obj_set_pos(H.chip_text, CHIP_TEXT_X, 0);
    }
}

/* ------------------------------------------------------------------------------------------------ layouts */
static uint32_t fnv(const uint8_t *p, size_t n)
{
    uint32_t h = 2166136261u;
    for (size_t i = 0; i < n; i++) h = (h ^ p[i]) * 16777619u;
    return h;
}

/* What Home should show now, and the background it should ask for. */
static void compute(layout_t *L, bg_t *bg)
{
    memset(L, 0, sizeof *L);
    memset(bg, 0, sizeof *bg);
    if (!appstate_linked()) {
        L->mode = MODE_NONE;
        bg->mode = IMAGING_BG_NONE;                 /* decision I9 (imaging contract) */
        return;
    }
    if (H.panel_open) {                             /* rule 5: no widget built; the background as it was */
        L->mode = MODE_WIDGETS;
        L->panel = true;
        *bg = H.asked;
        return;
    }
    home_widget_t *ws[1 + HOME_ENTRIES_MAX];
    int ent[1 + HOME_ENTRIES_MAX], h[1 + HOME_ENTRIES_MAX], y[1 + HOME_ENTRIES_MAX], n = 0;
    home_widget_t *media = s_sec.media ? home_widget_of("media") : NULL;
    ws[n] = media;                                  /* media first, on or off with the section's media */
    ent[n] = -1;
    h[n++] = media && media->height ? media->height(media->ctx, NULL, 0) : 0;
    for (int i = 0; i < s_sec.n; i++) {
        if (strcmp(s_sec.entry[i].kind, "media") == 0) continue;   /* media is not a list entry */
        home_widget_t *w = home_widget_of(s_sec.entry[i].kind);    /* an unregistered kind takes no room */
        ws[n] = w;
        ent[n] = i;
        h[n++] = w && w->height ? w->height(w->ctx, home_entry_bytes(&s_sec, i), s_sec.entry[i].len) : 0;
    }
    home_stack(h, n, y);
    for (int k = 0; k < n && L->n < SHOWN_MAX; k++) {
        if (y[k] < 0) continue;
        item_t *it = &L->item[L->n++];
        it->w = ws[k];
        it->entry = ent[k];
        it->y = (int16_t)y[k];
        it->h = (int16_t)h[k];
        it->gen = ws[k]->layout_gen ? ws[k]->layout_gen(ws[k]->ctx) : 0;
        it->hash = ent[k] >= 0 ? fnv(home_entry_bytes(&s_sec, ent[k]), s_sec.entry[ent[k]].len) : 0;
    }
    L->mode = L->n ? MODE_WIDGETS : MODE_IDLE;
    bg->mode = IMAGING_BG_WALLPAPER;                /* theme-fw's selection; none selected = no image */
    home_widget_t *first = L->n ? L->item[0].w : NULL;   /* asked of the first widget only */
    if (first && first->background && first->background(first->ctx, bg->sha)) {
        bg->mode = IMAGING_BG_ARTWORK;
        bg->has = true;
    }
}

static bool layout_equal(const layout_t *a, const layout_t *b)
{
    if (a->mode != b->mode || a->panel != b->panel || a->n != b->n) return false;
    for (int k = 0; k < a->n; k++) {
        const item_t *x = &a->item[k], *y = &b->item[k];
        if (x->w != y->w || x->y != y->y || x->h != y->h || x->gen != y->gen || x->hash != y->hash) return false;
    }
    return true;
}

static bool bg_equal(const bg_t *a, const bg_t *b)
{
    return a->mode == b->mode && a->has == b->has && (!a->has || memcmp(a->sha, b->sha, 32) == 0);
}

/* ------------------------------------------------------------------------------------------------ the corner */
static lv_obj_t *panel_create(int y, int h, bool on_image)
{
    lv_obj_t *p = ui_box(H.page);
    lv_obj_set_pos(p, HOME_X0, y);
    lv_obj_set_size(p, HOME_PANEL_W, h);
    home_panel_style(p, on_image);
    return p;
}

static void toggle_async(void *p);

static void on_target_click(lv_event_t *e)
{
    (void)e;
    lv_async_call(toggle_async, NULL); /* not from the target's own event: the toggle deletes it */
}

static void target_destroy(void)
{
    if (!H.target) return;
    if (H.target_c && H.target_c->release) H.target_c->release(H.target_c->ctx);
    lv_obj_delete(H.target);
    H.target = NULL;
    H.target_c = NULL;
}

static void target_create(home_corner_t *c)
{
    lv_obj_t *t = ui_box(H.page);
    lv_obj_set_pos(t, HOME_CORNER_X, HOME_CORNER_Y);
    lv_obj_set_size(t, HOME_CORNER_W, HOME_CORNER_H);
    lv_obj_add_flag(t, LV_OBJ_FLAG_CLICKABLE);
    lv_obj_add_event_cb(t, on_target_click, LV_EVENT_CLICKED, NULL);
    H.target = t;
    H.target_c = c;
    const home_look_t look = {.on_image = H.built.on_image};
    if (c->build) c->build(c->ctx, t, &look);
    lv_obj_move_foreground(t); /* above every other Home object (rule 2) */
}

static bool corner_wanted(home_corner_t **out)
{
    home_corner_t *c = home_corner_item();
    *out = c;
    return c && H.built.mode != MODE_NONE && c->visible && c->visible(c->ctx);
}

/* Rule 2: the target follows visible() -- only its own area (and the idle chip, rule 3) repaints. */
static void corner_target_tick(void)
{
    home_corner_t *c;
    const bool vis = corner_wanted(&c);
    if (H.target && (!vis || H.target_c != c)) target_destroy();
    if (vis && !H.target) target_create(c);
    if (H.target && H.target_c->refresh) {
        const home_look_t look = {.on_image = H.built.on_image};
        H.target_c->refresh(H.target_c->ctx, &look, H.panel_open);
    }
}

/* ------------------------------------------------------------------------------------------------ rebuild */
static void teardown(void)
{
    for (int k = 0; k < SHOWN_MAX; k++) {
        if (!H.panel[k]) continue;
        home_widget_t *w = H.built.item[k].w;
        if (w && w->release) w->release(w->ctx);
        lv_obj_delete(H.panel[k]);
        H.panel[k] = NULL;
    }
    if (H.cpanel) {
        if (H.cpanel_c && H.cpanel_c->panel_release) H.cpanel_c->panel_release(H.cpanel_c->ctx);
        lv_obj_delete(H.cpanel);
        H.cpanel = NULL;
        H.cpanel_c = NULL;
    }
    target_destroy();
}

/* One full repaint: the old panels go (release), the clock, date and chip take the new layout and look, the panels are
 * drawn and the widgets built, the target rebuilt -- all in this one LVGL call, then the page is invalidated once. */
static void rebuild(const layout_t *L)
{
    H.in_rebuild = true;
    teardown();
    H.built = *L;
    H.built_valid = true;
    const home_look_t look = {.on_image = L->on_image};
    if (L->panel) {
        home_corner_t *c = home_corner_item();
        int h = c && c->panel_height ? c->panel_height(c->ctx) : 0;
        if (h > HOME_WIDGETS_END - HOME_CORNER_PANEL_Y) h = HOME_WIDGETS_END - HOME_CORNER_PANEL_Y;
        if (c && h > 0) {
            H.cpanel = panel_create(HOME_CORNER_PANEL_Y, h, L->on_image);
            lv_obj_add_flag(H.cpanel, LV_OBJ_FLAG_CLICKABLE);       /* it takes the presses its controls do not ... */
            lv_obj_remove_flag(H.cpanel, LV_OBJ_FLAG_SCROLL_CHAIN); /* ... and a drag on it never moves the pager */
            H.cpanel_c = c;
            if (c->panel_build) c->panel_build(c->ctx, H.cpanel, &look);
        }
    }
    int slot = 0;
    for (int k = 0; k < L->n; k++) {
        const item_t *it = &L->item[k];
        H.panel[k] = panel_create(it->y, it->h, L->on_image);
        const uint8_t *entry = it->entry >= 0 ? home_entry_bytes(&s_sec, it->entry) : NULL;
        const size_t len = it->entry >= 0 ? s_sec.entry[it->entry].len : 0;
        if (it->w->build) it->w->build(it->w->ctx, H.panel[k], entry, len, &look);
        if (strcmp(it->w->kind, "stats") == 0) home_strip_set_slot(H.panel[k], ++slot);
    }
    for (int k = slot + 1; k <= H.strip_slots; k++) {   /* strips that went: their dbg.ui text empties */
        char key[24];
        snprintf(key, sizeof key, "strip%d", k);
        appstate_set_ui_text(key, "");
    }
    if (slot > H.strip_slots) H.strip_slots = slot;
    corner_target_tick();
    texts();
    lv_obj_invalidate(H.page);
    H.repaints++;
    H.in_rebuild = false;
    ESP_LOGI(TAG, "layout %s%s: %d widget%s, %s (repaint %u)", MODE_NAME[L->mode], L->panel ? " (corner panel)" : "",
             L->n, L->n == 1 ? "" : "s", L->on_image ? "on an image" : "no image", (unsigned)H.repaints);
}

/* the layout Home should show now, on the drawn background */
static void rebuild_now(void)
{
    layout_t L;
    bg_t bg;
    compute(&L, &bg);
    L.on_image = imaging_bg_on_image();
    rebuild(&L);
}

static void refresh_built(void)
{
    const home_look_t look = {.on_image = H.built.on_image};
    for (int k = 0; k < H.built.n; k++) {
        home_widget_t *w = H.built.item[k].w;
        bool seen = false; /* a kind shown in several panels refreshes once (it updates all of its panels) */
        for (int j = 0; j < k; j++) seen = seen || H.built.item[j].w == w;
        if (!seen && H.panel[k] && w->refresh) w->refresh(w->ctx, &look);
    }
    if (H.cpanel && H.cpanel_c && H.cpanel_c->panel_refresh) H.cpanel_c->panel_refresh(H.cpanel_c->ctx, &look);
}

/* ------------------------------------------------------------------------------------------------ panel open / close */
static void panel_open(void)
{
    if (H.panel_open || !H.target) return;
    H.panel_open = true;
    H.panel_touch_ms = now_ms();
    layout_t L;
    bg_t bg;
    compute(&L, &bg);
    L.on_image = H.built.on_image; /* the background stays what it is */
    rebuild(&L);
}

static void panel_close(void)
{
    if (!H.panel_open) return;
    H.panel_open = false;
    rebuild_now(); /* the layout Home had, its widgets, the current background */
}

static void toggle_async(void *p)
{
    (void)p;
    if (!H.target) return;
    if (H.panel_open) panel_close();
    else panel_open();
}

static void close_async(void *p)
{
    (void)p;
    panel_close();
}

bool home_corner_panel_open(void) { return H.panel_open; }

void home_corner_panel_close(void) { panel_close(); }

/* rule 7: what closes the panel, every refresh */
static void corner_close_tick(uint32_t now)
{
    if (!H.panel_open) return;
    home_corner_t *c = home_corner_item();
    const bool vis = c && c == H.cpanel_c && appstate_linked() && c->visible && c->visible(c->ctx);
    const bool idle = c && c->panel_close_ms && now - H.panel_touch_ms >= c->panel_close_ms;
    if (!vis || idle || power_core_state() != POWER_ON || !ui_home_shown()) panel_close();
}

/* ------------------------------------------------------------------------------------------------ the touch rule */
static lv_indev_read_cb_t s_prev_read;
static bool s_was_pressed, s_swallow, s_on_panel;

static bool inside(lv_obj_t *o, const lv_point_t *p)
{
    if (!o) return false;
    lv_area_t a;
    lv_obj_get_coords(o, &a);
    return p->x >= a.x1 && p->x <= a.x2 && p->y >= a.y1 && p->y <= a.y2;
}

/* Rule 6: while the panel is open, a press on it restarts its close timer (and is delivered), a press on the target
 * is delivered (a tap closes, rule 4), and a press anywhere else closes it and is reported to LVGL as "released" until
 * the finger lifts: no button is pressed and the pager does not move. Runs outermost (after power's and safe mode's
 * wrappers), LVGL task. */
static void home_read(lv_indev_t *indev, lv_indev_data_t *data)
{
    s_prev_read(indev, data);
    const bool pressed = data->state == LV_INDEV_STATE_PRESSED;
    if (pressed && !s_was_pressed) {
        s_swallow = s_on_panel = false;
        if (H.panel_open) {
            if (inside(H.cpanel, &data->point)) {
                s_on_panel = true;
            } else if (!inside(H.target, &data->point)) {
                s_swallow = true;
                lv_async_call(close_async, NULL);
            }
        }
    }
    if (s_on_panel && (pressed || s_was_pressed)) H.panel_touch_ms = now_ms(); /* press, drag, release */
    s_was_pressed = pressed;
    if (!pressed) {
        s_swallow = false;
        s_on_panel = false;
    } else if (s_swallow) {
        data->state = LV_INDEV_STATE_RELEASED;
    }
}

static void home_input(m80_link_t *link)
{
    (void)link;
    for (lv_indev_t *i = lv_indev_get_next(NULL); i; i = lv_indev_get_next(i)) {
        if (lv_indev_get_type(i) == LV_INDEV_TYPE_POINTER && !s_prev_read && lv_indev_get_read_cb(i)) {
            s_prev_read = lv_indev_get_read_cb(i);
            lv_indev_set_read_cb(i, home_read);
        }
    }
    if (!s_prev_read) ESP_LOGW(TAG, "no touch input: the corner panel's touch rule is off");
}
M80_INIT(home_input, M80_PHASE_UI, 1200, home_input); /* after power (1000) and safe mode's home hold (1100) */

/* ------------------------------------------------------------------------------------------------ the look follows */
/* imaging-fw committed a change of its own (a wallpaper selection that appeared or went): its invalidation is about to
 * be drawn; restyle in that same frame. */
static void on_refr_start(lv_event_t *e)
{
    (void)e;
    if (!H.built_valid || H.in_rebuild || imaging_bg_on_image() == H.built.on_image) return;
    rebuild_now();
}

/* A theme change: the shared styles follow by themselves; the panels' corners are a local style (radius.frame). */
static void home_restyle(const ui_theme_t *t)
{
    (void)t;
    const int32_t r = ui_radius(UI_RADIUS_FRAME);
    for (int k = 0; k < SHOWN_MAX; k++)
        if (H.panel[k]) lv_obj_set_style_radius(H.panel[k], r, 0);
    if (H.cpanel) lv_obj_set_style_radius(H.cpanel, r, 0);
}
UI_ON_THEME(home_restyle, 1000, home_restyle);

/* ------------------------------------------------------------------------------------------------ the screen */
static void refresh(void)
{
    if (!H.page) return;
    home_strip_observe();
    home_section_get(&s_sec);
    const uint32_t now = now_ms();
    corner_close_tick(now);

    layout_t L;
    bg_t bg;
    compute(&L, &bg);
    if (!H.panel_open && (!H.asked_valid || !bg_equal(&bg, &H.asked))) {
        imaging_bg_request((imaging_bg_mode_t)bg.mode, bg.has ? bg.sha : NULL);
        H.asked = bg;
        H.asked_valid = true;
        H.bg_pending = true;
        H.bg_t0 = now;
    }
    const bool settled = imaging_bg_status() != IMAGING_PENDING;
    if (H.bg_pending && !settled && now - H.bg_t0 < BG_WAIT_MS) {
        refresh_built(); /* the image is loading: the layout waits for it (up to 1 s) */
    } else {
        bool drew = false;
        if (H.bg_pending && settled) {
            drew = imaging_bg_commit();
            H.bg_pending = false;
        }
        L.on_image = imaging_bg_on_image();
        if (!H.built_valid || !layout_equal(&L, &H.built) || L.on_image != H.built.on_image) {
            rebuild(&L);
        } else {
            if (drew) H.repaints++; /* the image changed behind the same layout: imaging-fw's one repaint */
            refresh_built();
        }
    }
    corner_target_tick();
    texts();
}

static lv_obj_t *boxed_label(int32_t x, int32_t y, int32_t w, int32_t h, ui_type_t role, ui_token_t tk,
                             lv_obj_t **label)
{
    lv_obj_t *box = ui_box(H.page);
    lv_obj_set_pos(box, x, y);
    lv_obj_set_size(box, w, h);
    lv_obj_t *l = ui_label(box, ui_font(role), tk, "");
    lv_obj_set_size(l, w, h);
    lv_obj_set_style_text_align(l, LV_TEXT_ALIGN_CENTER, 0);
    lv_label_set_long_mode(l, LV_LABEL_LONG_CLIP);
    *label = l;
    return box;
}

static void create(lv_obj_t *page)
{
    H.page = page;
    imaging_bg_create(page); /* the background: the page's first child, behind everything Home draws */

    /* the time boxes: fixed, between the margins; the label fills its box (which clips its invalidation: a minute
     * repaints exactly the box, whatever the run's width) */
    H.clock_box[0] = boxed_label(HOME_X0, CLOCK_L_Y, HOME_BOX_W, UI_TYPE_LINE_CLOCK_L, UI_TYPE_CLOCK_L, UI_TK_TEXT,
                                 &H.clock[0]);
    H.clock_box[1] = boxed_label(HOME_X0, CLOCK_S_Y, HOME_BOX_W, UI_TYPE_LINE_CLOCK_S, UI_TYPE_CLOCK_S, UI_TK_TEXT,
                                 &H.clock[1]);
    lv_obj_add_flag(H.clock_box[1], LV_OBJ_FLAG_HIDDEN);
    /* the large date in its 448 px row; the date line's date is placed with the chip */
    H.date_box = boxed_label(HOME_X0, DATE_L_Y, HOME_BOX_W, UI_TYPE_LINE_MONO_S, UI_TYPE_MONO_S, UI_TK_TEXT_2,
                             &H.date[0]);
    H.date[1] = ui_label(page, ui_font(UI_TYPE_MONO_S), UI_TK_TEXT_2, "");
    lv_obj_add_flag(H.date[1], LV_OBJ_FLAG_HIDDEN);
    /* the chip: dot and name */
    H.chip = ui_box(page);
    H.dot_tk = UI_TK_OFF;
    H.chip_dot = ui_box(H.chip);
    lv_obj_set_size(H.chip_dot, 8, 8);
    lv_obj_set_style_radius(H.chip_dot, LV_RADIUS_CIRCLE, 0);
    lv_obj_add_style(H.chip_dot, ui_style_bg(H.dot_tk), 0);
    H.chip_text = ui_label(H.chip, ui_font(UI_TYPE_MONO_S), UI_TK_MUTED, "");
    for (int i = 0; i < 2; i++) {
        home_ink_init(&H.clock_ink[i], H.clock[i], UI_TK_TEXT);
        home_ink_init(&H.date_ink[i], H.date[i], UI_TK_TEXT_2);
    }
    home_ink_init(&H.chip_ink, H.chip_text, UI_TK_MUTED);

    /* the first layout (no computer yet): drawn before the start-up screen's cut, not counted as a repaint */
    home_section_get(&s_sec);
    rebuild_now();
    H.repaints = 0;
    lv_display_add_event_cb(lv_obj_get_display(page), on_refr_start, LV_EVENT_REFR_START, NULL);
}

UI_SCREEN(home,
    .order = UI_ORDER_HOME,
    .name = "home",
    .title = "Home",
    .icon = LV_SYMBOL_HOME,
    .create = create,
    .refresh = refresh);

/* GET dbg.clock: the clock text ("--:--" while the time is unknown) */
M80_SETTING(dbg_clock, .key = "dbg.clock", .get = ui_get_text_setting, .ctx = (void *)"clock");

/* ------------------------------------------------------------------------------------------------ dbg.home */
void home_screen_dbg(m80_cbor_writer_t *w)
{
    static home_section_t sec; /* (LVGL lock held: one reader at a time) */
    home_section_get(&sec);
    m80_cbor_map_begin(w);
    m80_cbor_kv_text(w, "state", MODE_NAME[H.built.mode]);
    m80_cbor_kv_text(w, "section", home_sec_status_name(sec.status));
    m80_cbor_kv_bool(w, "media", sec.media);
    m80_cbor_kv_bool(w, "h12", clock_h12());
    m80_cbor_put_text(w, "widgets");
    m80_cbor_array_begin(w);
    for (int k = 0; k < H.built.n; k++) {
        m80_cbor_map_begin(w);
        m80_cbor_kv_text(w, "kind", H.built.item[k].w->kind);
        m80_cbor_kv_uint(w, "y", (uint64_t)H.built.item[k].y);
        m80_cbor_kv_uint(w, "h", (uint64_t)H.built.item[k].h);
        m80_cbor_map_end(w);
    }
    m80_cbor_array_end(w);
    m80_cbor_kv_text(w, "bg", BG_NAME[H.asked_valid ? H.asked.mode : IMAGING_BG_NONE]);
    m80_cbor_kv_bool(w, "on_image", H.built.on_image);
    m80_cbor_kv_uint(w, "repaints", H.repaints);
    m80_cbor_put_text(w, "corner");
    home_corner_t *c = home_corner_item();
    if (c) {
        m80_cbor_map_begin(w);
        m80_cbor_kv_text(w, "id", c->id ? c->id : "");
        m80_cbor_kv_bool(w, "visible", H.target != NULL);
        m80_cbor_kv_bool(w, "panel", H.panel_open);
        m80_cbor_map_end(w);
    } else {
        m80_cbor_put_null(w);
    }
    m80_cbor_map_end(w);
}
