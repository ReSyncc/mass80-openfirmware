/*
 * The keyboard's Settings page (docs/contracts/settings-device/README.md "The Settings page (firmware)";
 * design/screens/keyboard/settings.md): the last pager screen, its rows from the SD_ROW registry (sd_rows.h), the
 * sub-page frame and the confirmation page, and the dbg.settings key of the seam.
 *
 *   main page     a pager page (UI_SCREEN, order 900): header "SETTINGS" and the chip, then the SD_PAGE_MAIN rows
 *                 from y 48 in (order, id) order; it scrolls only if more rows are contributed than fit.
 *   sub-page      a LINK row opens a level: a full-screen frame (bg) on lv_layer_top() -- above the pager and the
 *                 dock, under the toast and protect's overlays (ambient screen, refresh pass) -- with the header
 *                 (Back + the row's name, the chip) and a 448 x 408 body at (16, 56) that the row's build_subpage
 *                 fills. Nothing under it takes touches: a swipe does nothing. It follows the pixel shift.
 *   confirmation  the same frame without a header (Restart, sd_own_is_confirm); Cancel is the way back.
 *
 * Rows are drawn per kind (list-row.md, slider.md, switch.md, button.md) and polled every UI_REFRESH_MS through
 * their level / value / enabled callbacks; an unchanged value draws nothing. CHOICE rows (list-row.md "Choice"): no icon
 * tile, the title at x 0, the 20 px check in accent at the right of the row in force (level 1); a tap on another row of
 * the list picks it on release (on_level(ctx, 1, true)) and the list is polled at once, so the check moves in the same
 * frame (the two 20 x 20 boxes repaint); a tap on the row in force does nothing. A value is shown as given (LINK: muted);
 * for INFO rows (key-value) and DETAIL rows (a 32 px fact: the label as a muted key in mono caps; the value cut with
 * "..." past 320 px) it is the strong part, and two marks of this component's own rows are understood: a leading
 * '\1' / '\2' draws the ok / off dot (About, Computer), and a '\t' splits the strong part from a muted rest
 * ("12.4\tOF 29.7 GB").
 */
#include "sdkconfig.h"
#include <stdio.h>
#include <string.h>
#include "esp_log.h"
#include "esp_lvgl_port.h"
#include "appstate.h"
#include "sd_fmt.h"
#include "sd_internal.h"
#include "sd_rows.h"
#include "sd_ui.h"
#include "ui.h"
#include "ui_screen.h"

static const char *TAG = "settings_device";

/* ------------------------------------------------------------------------------------------------ registry */
static sd_rank_t s_rank[SD_MAX_ROWS]; /* sorted by (page, order, id); filled by constructors before app_main */
static sd_ranks_t s_ranks = {.v = s_rank, .n = 0, .cap = SD_MAX_ROWS, .what = "row"};
static sd_row_t *s_rows[SD_MAX_ROWS];  /* the same rows, typed */
static size_t s_nrows;

void sd_row_register(sd_row_t *r)
{
    if (!r || !sd_ranks_insert(&s_ranks, r, r->page, r->order, r->id)) return;
    s_nrows = s_ranks.n;
    for (size_t i = 0; i < s_nrows; i++) s_rows[i] = s_ranks.v[i].item;
    for (size_t i = 0; i < s_nrows; i++) s_rows[i]->next = i + 1 < s_nrows ? s_rows[i + 1] : NULL;
}

static const sd_row_t *row_by_id(const char *id)
{
    for (size_t i = 0; i < s_nrows; i++)
        if (strcmp(s_rows[i]->id ? s_rows[i]->id : "", id) == 0) return s_rows[i];
    return NULL;
}

/* ------------------------------------------------------------------------------------------------ rows */
#define MAX_BUILT 12 /* rows shown on one page */
#define VALUE_MAX 64

typedef struct {
    const sd_row_t *row;
    lv_obj_t *obj, *icon, *title, *vbox, *dot, *strong, *muted, *chev, *ctrl;
    ui_token_t title_tk, strong_tk, muted_tk;
    int tx;              /* title x */
    int level;           /* shown level (slider, switch); -1 before the first poll */
    int drag;            /* slider: the level last sent while dragging; -1 when not dragging */
    int dot_on;          /* -1 no dot, 0 off, 1 ok */
    bool enabled;
    bool polled;
    char value[VALUE_MAX];
} row_ui_t;

typedef struct {
    row_ui_t rows[MAX_BUILT];
    size_t n;
} row_list_t;

static int row_height(const sd_row_t *r)
{
    if (r->kind == SD_ROW_SLIDER) return SD_ROW_H_SLIDER;
    if (r->kind == SD_ROW_DETAIL) return SD_ROW_H_DETAIL;
    if (r->kind == SD_ROW_INFO && !r->glyph) return SD_ROW_H_KV;
    return SD_ROW_H;
}

static bool has_value(const sd_row_t *r)
{
    return r->kind == SD_ROW_LINK || r->kind == SD_ROW_INFO || r->kind == SD_ROW_DETAIL || r->kind == SD_ROW_SLIDER;
}

/* the title's colour when enabled: a detail row's key is muted */
static ui_token_t title_tk(const sd_row_t *r) { return r->kind == SD_ROW_DETAIL ? UI_TK_MUTED : UI_TK_TEXT; }

static bool row_enabled(const sd_row_t *r) { return !r->enabled || r->enabled(r->ctx); }

/* The title is one line, cut with "..." 16 px before what sits at its right. */
static void fit_title(row_ui_t *u)
{
    int right = 0;
    switch (u->row->kind) {
    case SD_ROW_SWITCH: right = 64; break;
    case SD_ROW_BUTTON:
    case SD_ROW_ACTION: right = u->ctrl ? lv_obj_get_width(u->ctrl) : 0; break;
    case SD_ROW_LINK:
    case SD_ROW_CHOICE: right = 20; break; /* the chevron; the check (kept clear whether shown or not) */
    default: break;
    }
    if (u->vbox && !lv_obj_has_flag(u->vbox, LV_OBJ_FLAG_HIDDEN)) {
        lv_obj_update_layout(u->vbox);
        int vw = lv_obj_get_width(u->vbox);
        if (vw > 0) right += vw + (u->row->kind == SD_ROW_LINK ? UI_SPACE_2 : 0);
    }
    int w = SD_W - u->tx - (right ? right + UI_SPACE_4 : 0);
    if (w < 0) w = 0;
    if (lv_obj_get_width(u->title) != w) lv_obj_set_width(u->title, w);
}

static void set_value(row_ui_t *u, const char *v)
{
    if (strncmp(u->value, v, sizeof u->value - 1) == 0) return;
    snprintf(u->value, sizeof u->value, "%s", v);
    int dot = -1;
    if (v[0] == '\1') dot = 1, v++;
    else if (v[0] == '\2') dot = 0, v++;
    char strong[VALUE_MAX];
    const char *tab = strchr(v, '\t');
    size_t sn = tab ? (size_t)(tab - v) : strlen(v);
    if (sn >= sizeof strong) sn = sizeof strong - 1;
    memcpy(strong, v, sn);
    strong[sn] = 0;
    const char *muted = tab ? tab + 1 : "";
    if (dot != u->dot_on) {
        if (dot < 0) {
            lv_obj_add_flag(u->dot, LV_OBJ_FLAG_HIDDEN);
        } else {
            lv_obj_replace_style(u->dot, ui_style_bg(u->dot_on == 1 ? UI_TK_OK : UI_TK_OFF),
                                 ui_style_bg(dot ? UI_TK_OK : UI_TK_OFF), 0);
            lv_obj_remove_flag(u->dot, LV_OBJ_FLAG_HIDDEN);
        }
        u->dot_on = dot;
    }
    lv_label_set_text(u->strong, strong);
    if (u->row->kind == SD_ROW_DETAIL) { /* one line, cut with "..." at its end past SD_DETAIL_VALUE_W */
        int rest = (dot >= 0 ? 8 + UI_SPACE_2 : 0) + (muted[0] ? sd_text_w(UI_TYPE_MONO_S, muted) + UI_SPACE_2 : 0);
        int room = SD_DETAIL_VALUE_W - rest;
        if (room < 0) room = 0;
        if (sd_text_w(UI_TYPE_MONO_S, strong) > room) lv_obj_set_size(u->strong, room, UI_TYPE_LINE_MONO_S);
        else lv_obj_set_size(u->strong, LV_SIZE_CONTENT, LV_SIZE_CONTENT);
    }
    if (strong[0]) lv_obj_remove_flag(u->strong, LV_OBJ_FLAG_HIDDEN);
    else lv_obj_add_flag(u->strong, LV_OBJ_FLAG_HIDDEN);
    lv_label_set_text(u->muted, muted);
    if (muted[0]) lv_obj_remove_flag(u->muted, LV_OBJ_FLAG_HIDDEN);
    else lv_obj_add_flag(u->muted, LV_OBJ_FLAG_HIDDEN);
    if (strong[0] || muted[0] || dot >= 0) lv_obj_remove_flag(u->vbox, LV_OBJ_FLAG_HIDDEN);
    else lv_obj_add_flag(u->vbox, LV_OBJ_FLAG_HIDDEN);
    fit_title(u);
}

static void apply_enabled(row_ui_t *u, bool en)
{
    const sd_row_t *r = u->row;
    u->enabled = en;
    ui_token_t t = en ? title_tk(r) : UI_TK_OFF;
    sd_label_tk(u->title, u->title_tk, t);
    u->title_tk = t;
    if (u->strong) {
        ui_token_t s = en ? (r->kind == SD_ROW_LINK ? UI_TK_MUTED : UI_TK_TEXT) : UI_TK_OFF;
        sd_label_tk(u->strong, u->strong_tk, s);
        u->strong_tk = s;
    }
    if (u->muted) {
        ui_token_t m = en ? UI_TK_MUTED : UI_TK_OFF;
        sd_label_tk(u->muted, u->muted_tk, m);
        u->muted_tk = m;
    }
    if (u->icon) sd_icon_tile_disabled(u->icon, !en);
    if (u->chev) sd_glyph_tk(u->chev, en ? UI_TK_MUTED : UI_TK_OFF);
    switch (r->kind) {
    case SD_ROW_LINK:
    case SD_ROW_SWITCH: /* the whole row is the target; disabled: no pressed look, a tap does nothing */
    case SD_ROW_CHOICE:
        if (en) lv_obj_add_flag(u->obj, LV_OBJ_FLAG_CLICKABLE);
        else lv_obj_remove_flag(u->obj, LV_OBJ_FLAG_CLICKABLE);
        if (r->kind == SD_ROW_SWITCH) sd_switch_set(u->ctrl, sd_switch_on(u->ctrl), !en);
        if (r->kind == SD_ROW_CHOICE) sd_glyph_tk(u->ctrl, en ? UI_TK_ACCENT : UI_TK_OFF);
        break;
    case SD_ROW_BUTTON:
    case SD_ROW_ACTION: sd_pill_disabled(u->ctrl, !en); break;
    case SD_ROW_SLIDER:
        if (en) lv_obj_add_flag(u->ctrl, LV_OBJ_FLAG_CLICKABLE);
        else lv_obj_remove_flag(u->ctrl, LV_OBJ_FLAG_CLICKABLE);
        if (u->level >= 0) sd_slider_set(u->ctrl, u->level, !en);
        break;
    default: break;
    }
}

static void show_level(row_ui_t *u, int level)
{
    if (u->row->kind == SD_ROW_SLIDER) {
        if (level < 0) level = 0;
        if (level > 100) level = 100;
        if (level == u->level) return;
        u->level = level;
        sd_slider_set(u->ctrl, level, !u->enabled);
        char txt[8];
        snprintf(txt, sizeof txt, "%d%%", level);
        set_value(u, txt);
    } else {
        level = level ? 1 : 0;
        if (level == u->level) return;
        u->level = level;
        if (u->row->kind == SD_ROW_CHOICE) { /* the check: shown on the row in force, nothing on the others */
            if (level) lv_obj_remove_flag(u->ctrl, LV_OBJ_FLAG_HIDDEN);
            else lv_obj_add_flag(u->ctrl, LV_OBJ_FLAG_HIDDEN);
        } else {
            sd_switch_set(u->ctrl, level, !u->enabled);
        }
    }
}

static void row_poll(row_ui_t *u)
{
    const sd_row_t *r = u->row;
    bool en = row_enabled(r);
    if (en != u->enabled || !u->polled) apply_enabled(u, en);
    u->polled = true;
    switch (r->kind) {
    case SD_ROW_SLIDER:
        if (u->drag < 0) show_level(u, r->level ? r->level(r->ctx) : 0); /* (while dragging the finger leads) */
        break;
    case SD_ROW_SWITCH:
    case SD_ROW_CHOICE: show_level(u, r->level ? r->level(r->ctx) : 0); break;
    case SD_ROW_LINK:
    case SD_ROW_INFO:
    case SD_ROW_DETAIL:
        if (r->value) {
            char buf[VALUE_MAX] = "";
            r->value(r->ctx, buf, sizeof buf);
            set_value(u, buf);
        }
        break;
    default: break;
    }
}

/* ---- touch ---- */
static void level_open(int idx, const sd_row_t *row);
static int list_depth(const row_ui_t *u);
static row_list_t *list_of(const row_ui_t *u);
static void list_poll(row_list_t *list);

static void row_clicked(lv_event_t *e)
{
    row_ui_t *u = lv_event_get_user_data(e);
    const sd_row_t *r = u->row;
    if (!u->enabled || !sd_tap_ok()) return;
    if (r->kind == SD_ROW_SWITCH) { /* toggles on release; the knob jumps */
        int v = u->level > 0 ? 0 : 1;
        if (r->on_level) r->on_level(r->ctx, v, true);
        show_level(u, v);
    } else if (r->kind == SD_ROW_CHOICE) { /* picks on release; the row in force does nothing */
        if (u->level > 0) return;
        if (r->on_level) r->on_level(r->ctx, 1, true);
        list_poll(list_of(u)); /* the check leaves the row that had it and lands on this one now */
    } else if (r->kind == SD_ROW_LINK && r->build_subpage) {
        level_open(list_depth(u), r); /* a cut to the sub-page */
    }
}

static void pill_clicked(lv_event_t *e)
{
    row_ui_t *u = lv_event_get_user_data(e);
    if (u->enabled && sd_tap_ok() && u->row->on_press) u->row->on_press(u->row->ctx);
}

static void slider_event(lv_event_t *e)
{
    row_ui_t *u = lv_event_get_user_data(e);
    const sd_row_t *r = u->row;
    lv_event_code_t code = lv_event_get_code(e);
    if (!u->enabled) return;
    if (code == LV_EVENT_PRESSED || code == LV_EVENT_PRESSING) {
        lv_point_t p;
        lv_indev_get_point(lv_indev_active(), &p);
        lv_area_t a;
        lv_obj_get_coords(u->ctrl, &a);
        int level = sd_slider_level_at(p.x - a.x1, 0); /* round(x / 448 x 100); the row limits it (on_level) */
        if (level == u->drag) return;
        u->drag = level;
        if (r->on_level) r->on_level(r->ctx, level, false);
        show_level(u, r->level ? r->level(r->ctx) : level);
    } else if (code == LV_EVENT_RELEASED || code == LV_EVENT_PRESS_LOST) {
        if (u->drag < 0) return;
        int level = u->drag;
        u->drag = -1;
        if (r->on_level) r->on_level(r->ctx, level, true); /* release stores (and reports) */
        show_level(u, r->level ? r->level(r->ctx) : level);
    }
}

/* ---- building ---- */
static void row_build(lv_obj_t *parent, const sd_row_t *r, int y, row_ui_t *u)
{
    memset(u, 0, sizeof *u);
    u->row = r;
    u->level = -1;
    u->drag = -1;
    u->dot_on = -1;
    u->enabled = true;
    u->title_tk = title_tk(r);
    const int h = row_height(r);
    lv_obj_t *o = ui_box(parent);
    lv_obj_set_pos(o, 0, y);
    lv_obj_set_size(o, SD_W, h);
    u->obj = o;
    sd_hairline(o, 0, 0, SD_W); /* every row has one at its top */

    if (r->glyph && r->kind != SD_ROW_CHOICE) { /* (a choice row has no icon tile: its title starts at x 0) */
        u->icon = sd_icon_tile(o, r->glyph, r->hue);
        lv_obj_set_pos(u->icon, 0, 16);
        u->tx = 56;
    }
    if (r->kind == SD_ROW_DETAIL) { /* the key: mono-s, upper case, muted */
        char key[32];
        sd_fmt_upper(key, sizeof key, r->label ? r->label : "");
        u->title = sd_label(o, UI_TYPE_MONO_S, u->title_tk, key);
    } else {
        u->title = sd_label(o, UI_TYPE_TEXT_M, u->title_tk, r->label ? r->label : "");
    }
    lv_label_set_long_mode(u->title, LV_LABEL_LONG_DOT);
    const int tline = r->kind == SD_ROW_DETAIL ? UI_TYPE_LINE_MONO_S : UI_TYPE_LINE_TEXT_M;
    lv_obj_set_size(u->title, SD_W - u->tx, tline);
    int ty = (h - tline) / 2;               /* 24 in a 72 row, 16 in a 56 row, 6 in a 32 row */
    if (r->kind == SD_ROW_SLIDER) ty = 24;  /* centred on the 40 px icon tile */
    else if (r->caption) ty = 14;
    lv_obj_set_pos(u->title, u->tx, ty);
    if (r->caption && r->kind != SD_ROW_SLIDER) {
        char up[48];
        sd_fmt_upper(up, sizeof up, r->caption);
        lv_obj_t *sub = sd_label(o, UI_TYPE_MONO_S, UI_TK_MUTED, up);
        lv_obj_set_pos(sub, u->tx, 38);
    }

    /* the value at the right (LINK, INFO; the slider's readout): [dot] strong [muted], mono-s, gap 8 */
    if (has_value(r)) {
        u->vbox = ui_box(o);
        lv_obj_set_size(u->vbox, LV_SIZE_CONTENT, UI_TYPE_LINE_MONO_S);
        lv_obj_set_flex_flow(u->vbox, LV_FLEX_FLOW_ROW);
        lv_obj_set_flex_align(u->vbox, LV_FLEX_ALIGN_START, LV_FLEX_ALIGN_CENTER, LV_FLEX_ALIGN_CENTER); /* (content width: START; the box itself is aligned right) */
        lv_obj_set_style_pad_column(u->vbox, UI_SPACE_2, 0);
        u->dot = ui_box(u->vbox);
        lv_obj_set_size(u->dot, 8, 8);
        lv_obj_set_style_radius(u->dot, LV_RADIUS_CIRCLE, 0);
        lv_obj_add_style(u->dot, ui_style_bg(UI_TK_OFF), 0);
        lv_obj_add_flag(u->dot, LV_OBJ_FLAG_HIDDEN);
        u->strong_tk = r->kind == SD_ROW_LINK ? UI_TK_MUTED : UI_TK_TEXT;
        u->strong = sd_label(u->vbox, UI_TYPE_MONO_S, u->strong_tk, "");
        u->muted_tk = UI_TK_MUTED;
        u->muted = sd_label(u->vbox, UI_TYPE_MONO_S, UI_TK_MUTED, "");
        if (r->kind == SD_ROW_DETAIL) lv_label_set_long_mode(u->strong, LV_LABEL_LONG_DOT); /* cut past 320 px */
        lv_obj_add_flag(u->strong, LV_OBJ_FLAG_HIDDEN);
        lv_obj_add_flag(u->muted, LV_OBJ_FLAG_HIDDEN);
        lv_obj_add_flag(u->vbox, LV_OBJ_FLAG_HIDDEN);
        if (r->kind == SD_ROW_SLIDER) lv_obj_align(u->vbox, LV_ALIGN_TOP_RIGHT, 0, 26);
        else lv_obj_align(u->vbox, LV_ALIGN_RIGHT_MID, r->kind == SD_ROW_LINK ? -(20 + UI_SPACE_2) : 0, 0);
    }

    switch (r->kind) {
    case SD_ROW_SLIDER:
        u->ctrl = sd_slider(o, r->hue); /* the touch band, y 48..104 of the row */
        lv_obj_set_pos(u->ctrl, 0, 48);
        lv_obj_add_flag(u->ctrl, LV_OBJ_FLAG_CLICKABLE);
        lv_obj_remove_flag(u->ctrl, LV_OBJ_FLAG_SCROLL_CHAIN_HOR | LV_OBJ_FLAG_SCROLL_CHAIN_VER); /* drag, not swipe */
        lv_obj_add_event_cb(u->ctrl, slider_event, LV_EVENT_ALL, u);
        break;
    case SD_ROW_BUTTON:
    case SD_ROW_ACTION:
        u->ctrl = sd_pill(o, r->button ? r->button : "");
        lv_obj_align(u->ctrl, LV_ALIGN_RIGHT_MID, 0, 0);
        lv_obj_add_event_cb(u->ctrl, pill_clicked, LV_EVENT_CLICKED, u);
        lv_obj_update_layout(u->ctrl);
        break;
    case SD_ROW_SWITCH:
        u->ctrl = sd_switch(o);
        lv_obj_align(u->ctrl, LV_ALIGN_RIGHT_MID, 0, 0);
        break;
    case SD_ROW_LINK:
        u->chev = sd_glyph(o, "chevr", 20, UI_TK_MUTED);
        lv_obj_align(u->chev, LV_ALIGN_RIGHT_MID, 0, 0);
        break;
    case SD_ROW_CHOICE: /* the check: 20 x 20, right edge at 448, y 26; hidden until the row is the one in force */
        u->ctrl = sd_glyph(o, "check", 20, UI_TK_ACCENT);
        lv_obj_align(u->ctrl, LV_ALIGN_RIGHT_MID, 0, 0);
        lv_obj_add_flag(u->ctrl, LV_OBJ_FLAG_HIDDEN);
        break;
    default: break;
    }
    if (r->kind == SD_ROW_SWITCH || r->kind == SD_ROW_LINK || r->kind == SD_ROW_CHOICE) {
        sd_tap_target(o);
        lv_obj_add_style(o, ui_style_bg(UI_TK_RAISE), LV_STATE_PRESSED); /* raise from y 1 (the hairline on top) */
        lv_obj_add_event_cb(o, row_clicked, LV_EVENT_CLICKED, u);
    }
    fit_title(u);
    row_poll(u);
}

static void list_build(lv_obj_t *body, sd_page_t page, int max_h, row_list_t *list)
{
    list->n = 0;
    int y = 0;
    for (size_t i = 0; i < s_nrows; i++) {
        const sd_row_t *r = s_rows[i];
        if (r->page != page) continue;
        if (list->n >= MAX_BUILT) {
            ESP_LOGE(TAG, "row %s not shown: more than %d rows on one page", r->id, MAX_BUILT);
            continue;
        }
        row_build(body, r, y, &list->rows[list->n++]);
        y += row_height(r);
    }
    if (y > max_h) { /* more rows than fit (a design question for later): the list scrolls vertically */
        lv_obj_add_flag(body, LV_OBJ_FLAG_SCROLLABLE);
        lv_obj_set_scroll_dir(body, LV_DIR_VER);
        lv_obj_set_scrollbar_mode(body, LV_SCROLLBAR_MODE_OFF);
    }
}

static void list_poll(row_list_t *list)
{
    for (size_t i = 0; i < list->n; i++) row_poll(&list->rows[i]);
}

/* ------------------------------------------------------------------------------------------------ levels */
typedef struct {
    const sd_row_t *row;  /* the LINK row that opened it */
    lv_obj_t *frame, *body;
    sd_chip_t chip;
    row_list_t list;      /* rows built in it (About) */
    bool confirm;
} level_t;

#define MAX_LEVELS 3 /* Keyboard -> About -> a confirmation (docs/contracts/clock/ C-D1): Cancel is back on About */
static level_t s_lv[MAX_LEVELS];
static int s_depth;
static row_list_t s_main;
static sd_chip_t s_main_chip;
static row_list_t *s_building; /* the list sd_rows_fill fills (the level being opened) */
static int32_t s_off_x, s_off_y;

static int list_depth(const row_ui_t *u)
{
    for (int i = 0; i < s_depth; i++)
        if (u >= s_lv[i].list.rows && u < s_lv[i].list.rows + MAX_BUILT) return i + 1;
    return 0;
}

/* the list a built row belongs to: the main page's or an open level's */
static row_list_t *list_of(const row_ui_t *u)
{
    const int d = list_depth(u);
    return d ? &s_lv[d - 1].list : &s_main;
}

static void level_close_top(void)
{
    if (s_depth <= 0) return;
    level_t *L = &s_lv[--s_depth];
    ESP_LOGI(TAG, "sub-page %s closed", L->row->id);
    lv_obj_add_flag(L->frame, LV_OBJ_FLAG_HIDDEN); /* gone at once (one repaint); deleted outside any event */
    lv_obj_delete_async(L->frame);
    memset(L, 0, sizeof *L);
}

static void close_all(void)
{
    while (s_depth > 0) level_close_top();
}

void sd_subpage_close(void) { level_close_top(); }

static void back_pressed(lv_event_t *e)
{
    (void)e;
    if (sd_tap_ok()) level_close_top();
}

static void level_open(int idx, const sd_row_t *row)
{
    if (idx >= MAX_LEVELS) idx = MAX_LEVELS - 1;
    while (s_depth > idx) level_close_top();
    level_t *L = &s_lv[idx];
    memset(L, 0, sizeof *L);
    L->row = row;
    L->confirm = sd_own_is_confirm(row);

    lv_obj_t *f = ui_box(lv_layer_top());
    lv_obj_set_size(f, UI_SIZE_CANVAS, UI_SIZE_CANVAS);
    lv_obj_add_style(f, ui_style_bg(UI_TK_BG), 0);
    lv_obj_add_flag(f, LV_OBJ_FLAG_CLICKABLE); /* takes every touch: nothing under it reacts, a swipe does nothing */
    lv_obj_remove_flag(f, LV_OBJ_FLAG_SCROLL_CHAIN_HOR | LV_OBJ_FLAG_SCROLL_CHAIN_VER);
    lv_obj_move_to_index(f, idx); /* under the toast and protect's overlays on lv_layer_top() */
    lv_obj_set_style_translate_x(f, s_off_x, 0);
    lv_obj_set_style_translate_y(f, s_off_y, 0);
    L->frame = f;

    if (L->confirm) {
        L->body = f;
    } else {
        char name[32];
        sd_fmt_upper(name, sizeof name, row->label ? row->label : "");
        int nw = sd_text_w(UI_TYPE_MONO_S, name);
        lv_obj_t *back = ui_box(f); /* hit area 0, 0, max(56, name right edge + 8), 56; not drawn */
        sd_tap_target(back);
        int bw = SD_X + 20 + UI_SPACE_2 + nw + UI_SPACE_2;
        lv_obj_set_size(back, bw > UI_SIZE_TOUCH_MIN ? bw : UI_SIZE_TOUCH_MIN, UI_SIZE_TOUCH_MIN);
        lv_obj_add_style(back, ui_style_text(UI_TK_TEXT_2), 0);
        lv_obj_add_style(back, ui_style_text(UI_TK_TEXT), LV_STATE_PRESSED); /* back pressed: glyph and name in text */
        lv_obj_t *g = sd_glyph(back, "back", 20, SD_TK_PRESSED_TEXT);
        lv_obj_set_pos(g, SD_X, SD_HDR_Y + 2);
        lv_obj_t *l = sd_label_inherit(back, UI_TYPE_MONO_S, name);
        lv_obj_set_pos(l, SD_X + 20 + UI_SPACE_2, SD_HDR_Y + 2);
        lv_obj_add_event_cb(back, back_pressed, LV_EVENT_CLICKED, NULL);
        sd_chip_create(&L->chip, f, SD_W - (20 + UI_SPACE_2 + nw) - UI_SPACE_4 - 8 - UI_SPACE_2);
        lv_obj_t *body = ui_box(f);
        lv_obj_set_pos(body, SD_X, SD_BODY_Y);
        lv_obj_set_size(body, SD_W, SD_BODY_H);
        lv_obj_remove_flag(body, LV_OBJ_FLAG_SCROLL_CHAIN_HOR | LV_OBJ_FLAG_SCROLL_CHAIN_VER);
        L->body = body;
    }
    s_depth = idx + 1;
    lv_obj_update_layout(L->body); /* build_subpage may measure its body */
    s_building = &L->list;
    row->build_subpage(row->ctx, L->body);
    s_building = NULL;
    ESP_LOGI(TAG, "%s %s opened", L->confirm ? "confirmation" : "sub-page", row->id);
}

void sd_rows_fill(lv_obj_t *body, sd_page_t page)
{
    static row_list_t scratch; /* (called outside a level: rows shown but not polled) */
    lv_obj_update_layout(body);
    int h = lv_obj_get_height(body);
    list_build(body, page, h > 0 ? h : SD_LIST_H, s_building ? s_building : &scratch);
}

/* ------------------------------------------------------------------------------------------------ the screen */
static void create(lv_obj_t *page)
{
    lv_obj_t *hdr = sd_label(page, UI_TYPE_MONO_S, UI_TK_MUTED, "SETTINGS");
    lv_obj_set_pos(hdr, SD_X, SD_HDR_Y + 2); /* the 20 px line centred in the 24 px header row */
    sd_chip_create(&s_main_chip, page, SD_W - sd_text_w(UI_TYPE_MONO_S, "SETTINGS") - UI_SPACE_4 - 8 - UI_SPACE_2);
    lv_obj_t *list = ui_box(page);
    lv_obj_set_pos(list, SD_X, SD_LIST_Y);
    lv_obj_set_size(list, SD_W, SD_LIST_H);
    list_build(list, SD_PAGE_MAIN, SD_LIST_H, &s_main);
}

static void refresh(void)
{
    sd_chip_update(&s_main_chip);
    list_poll(&s_main);
    int32_t dx, dy;
    ui_display_get_offset(&dx, &dy);
    bool moved = dx != s_off_x || dy != s_off_y;
    s_off_x = dx;
    s_off_y = dy;
    for (int i = 0; i < s_depth; i++) {
        level_t *L = &s_lv[i];
        if (moved) { /* the frames follow the pixel shift like the pager does */
            lv_obj_set_style_translate_x(L->frame, dx, 0);
            lv_obj_set_style_translate_y(L->frame, dy, 0);
        }
        sd_chip_update(&L->chip);
        list_poll(&L->list);
    }
}

UI_SCREEN(settings_device,
    .order = 900,
    .name = "settings",
    .title = "Settings",
    .icon = "cog", /* (not drawn) */
    .create = create,
    .refresh = refresh,
    /* the dock would cover the last rows (About at y 368-440 with every v1 row): it stays away while Settings is the
     * current page and returns on the other pages; the swipe is the way back (until the navigation strip of
     * design/screens/keyboard/navigation.md replaces the dock). The sub-pages cover it anyway. */
    .no_dock = true);

/* ------------------------------------------------------------------------------------------------ dbg.settings */
/* GET {"rows", "open", "attached", "pending", "sent", "toast", "toast_drawn"}; SET {"open": "<row id>"} /
 * {"close": true} (README "Seams", dbg.settings); test builds also {"toast": {"kind", "text"}}. Link task. */
static int get_dbg_settings(void *ctx, const m80_msg_t *m, m80_reply_t *r)
{
    (void)ctx;
    (void)m;
    if (!lvgl_port_lock(1000)) return M80_ERR_BUSY;
    const char *open = s_depth ? s_lv[s_depth - 1].row->id : NULL;
    lvgl_port_unlock();
    char toast[96], drawn[100];
    bool shown = sd_toast_now(toast, sizeof toast);
    bool drawn_shown = sd_toast_drawn(drawn, sizeof drawn);     /* after the room rule (toast.md "Room") */
    const char *pending[SD_MAX_KEYS];
    size_t np = sd_core_pending_keys(pending, SD_MAX_KEYS);

    m80_cbor_writer_t *w = &r->w;
    m80_cbor_map_begin(w);
    m80_cbor_put_text(w, "rows");
    m80_cbor_array_begin(w);
    for (size_t i = 0; i < s_nrows; i++) m80_cbor_put_text(w, s_rows[i]->id);
    m80_cbor_array_end(w);
    m80_cbor_put_text(w, "open");
    if (open) m80_cbor_put_text(w, open);
    else m80_cbor_put_null(w);
    m80_cbor_kv_bool(w, "attached", sd_attached());
    m80_cbor_put_text(w, "pending");
    m80_cbor_array_begin(w);
    for (size_t i = 0; i < np; i++) m80_cbor_put_text(w, pending[i]);
    m80_cbor_array_end(w);
    m80_cbor_kv_uint(w, "sent", sd_core_sent());
    m80_cbor_put_text(w, "toast");
    if (shown) m80_cbor_put_text(w, toast);
    else m80_cbor_put_null(w);
    m80_cbor_put_text(w, "toast_drawn");
    if (drawn_shown) m80_cbor_put_text(w, drawn);
    else m80_cbor_put_null(w);
    m80_cbor_map_end(w);
    return 0;
}

static int set_dbg_settings(void *ctx, const m80_msg_t *m, m80_cbor_item_t value, m80_reply_t *r)
{
    (void)ctx;
    (void)m;
    m80_cbor_item_t v;
    if (m80_cbor_type(value) != M80_CBOR_MAP) {
        r->err_msg = "value";
        return M80_ERR_BAD_PAYLOAD;
    }
    if (m80_cbor_map_get(value, "open", &v)) {
        char id[64];
        if (m80_cbor_type(v) != M80_CBOR_TEXT) {
            r->err_msg = "open";
            return M80_ERR_BAD_PAYLOAD;
        }
        const sd_row_t *row = m80_cbor_get_text_buf(v, id, sizeof id) ? row_by_id(id) : NULL;
        if (!row || row->kind != SD_ROW_LINK || !row->build_subpage) {
            r->err_msg = "unknown row";
            return M80_ERR_NOT_FOUND;
        }
        if (!lvgl_port_lock(1000)) return M80_ERR_BUSY;
        level_open(0, row);
        lvgl_port_unlock();
        return 0;
    }
    bool close;
    if (m80_cbor_map_get(value, "close", &v) && m80_cbor_get_bool(v, &close)) {
        if (close) {
            if (!lvgl_port_lock(1000)) return M80_ERR_BUSY;
            close_all();
            lvgl_port_unlock();
        }
        return 0;
    }
#if CONFIG_M80_SD_TEST_ROWS
    /* test builds: raise a toast of any text ("kind": "finished" | "failed" | "info"), e.g. the room rule's long label */
    if (m80_cbor_map_get(value, "toast", &v)) {
        m80_cbor_item_t k, t;
        char kind[12], text[96];
        if (m80_cbor_type(v) != M80_CBOR_MAP || !m80_cbor_map_get(v, "kind", &k) || !m80_cbor_map_get(v, "text", &t) ||
            !m80_cbor_get_text_buf(k, kind, sizeof kind) || !m80_cbor_get_text_buf(t, text, sizeof text)) {
            r->err_msg = "toast";
            return M80_ERR_BAD_PAYLOAD;
        }
        sd_toast(strcmp(kind, "finished") == 0 ? SD_TOAST_FINISHED : strcmp(kind, "info") == 0 ? SD_TOAST_INFO
                                                                                               : SD_TOAST_FAILED, text);
        return 0;
    }
#endif
    r->err_msg = "open";
    return M80_ERR_BAD_PAYLOAD;
}
M80_SETTING(dbg_settings, .key = "dbg.settings", .get = get_dbg_settings, .set = set_dbg_settings);

/* GET dbg.settings_ui (this component's diagnostics, not the seam): what the page shows now --
 *   {"chip": text, "linked": bool, "depth": uint (open levels), "frames": [row id of each open level],
 *    "rows": {"<row id>": {"value": text | null, "level": int | null (slider, switch; choice: 1 = the check shown),
 *                          "enabled": bool, "dot": bool | null,
 *                          "y": screen y of the row's top, "h": its height, "depth": 0 main page, n the n-th
 *                          open frame}, ...}}
 * for the rows built on the main page and in the open levels; "value" is the strong and the muted part joined by a
 * space. Link task (takes the LVGL lock). */
static void put_rows(m80_cbor_writer_t *w, const row_list_t *list, int depth)
{
    for (size_t i = 0; i < list->n; i++) {
        const row_ui_t *u = &list->rows[i];
        m80_cbor_put_text(w, u->row->id);
        m80_cbor_map_begin(w);
        m80_cbor_put_text(w, "value");
        if (u->vbox && u->row->kind != SD_ROW_SLIDER && u->row->value) {
            char v[VALUE_MAX];
            const char *s = u->value + (u->value[0] == '\1' || u->value[0] == '\2');
            snprintf(v, sizeof v, "%s", s);
            char *tab = strchr(v, '\t');
            if (tab) *tab = ' ';
            m80_cbor_put_text(w, tab == v ? v + 1 : v);
        } else {
            m80_cbor_put_null(w);
        }
        m80_cbor_put_text(w, "level");
        if (u->row->kind == SD_ROW_SLIDER || u->row->kind == SD_ROW_SWITCH || u->row->kind == SD_ROW_CHOICE)
            m80_cbor_put_int(w, u->level);
        else m80_cbor_put_null(w);
        m80_cbor_kv_bool(w, "enabled", u->enabled);
        lv_area_t a;
        lv_obj_get_coords(u->obj, &a);
        m80_cbor_kv_int(w, "y", a.y1); /* screen y of the row's top (its hairline) and its height */
        m80_cbor_kv_int(w, "h", lv_area_get_height(&a));
        m80_cbor_kv_int(w, "depth", depth); /* 0: the main page; n: the n-th open frame (About: 1) */
        m80_cbor_put_text(w, "dot");
        if (u->dot_on >= 0) m80_cbor_put_bool(w, u->dot_on == 1);
        else m80_cbor_put_null(w);
        m80_cbor_map_end(w);
    }
}

static int get_dbg_settings_ui(void *ctx, const m80_msg_t *m, m80_reply_t *r)
{
    (void)ctx;
    (void)m;
    if (!lvgl_port_lock(1000)) return M80_ERR_BUSY;
    m80_cbor_writer_t *w = &r->w;
    m80_cbor_map_begin(w);
    m80_cbor_kv_text(w, "chip", s_main_chip.text);
    m80_cbor_kv_bool(w, "linked", s_main_chip.linked == 1);
    m80_cbor_kv_uint(w, "depth", (uint64_t)s_depth);
    m80_cbor_put_text(w, "frames");
    m80_cbor_array_begin(w);
    for (int i = 0; i < s_depth; i++) m80_cbor_put_text(w, s_lv[i].row->id);
    m80_cbor_array_end(w);
    m80_cbor_put_text(w, "rows");
    m80_cbor_map_begin(w);
    put_rows(w, &s_main, 0);
    for (int i = 0; i < s_depth; i++) put_rows(w, &s_lv[i].list, i + 1);
    m80_cbor_map_end(w);
    m80_cbor_map_end(w);
    lvgl_port_unlock();
    return 0;
}
M80_SETTING(dbg_settings_ui, .key = "dbg.settings_ui", .get = get_dbg_settings_ui);
