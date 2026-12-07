/*
 * home on the device, outside the screen (docs/contracts/home/README.md "Seams" H1 and H3, "The profile section
 * home.cbor", "Diagnostics and test hooks"):
 *
 *   registries   home_widget_register (kinds unique: a second registration of a kind is a registry conflict, logged
 *                at boot and ignored) and home_corner_register (one item; a second is a conflict), both from
 *                constructors before app_main; test builds may put a fake in front (home_test.c)
 *   section      PROFILE_SECTION(home_section, .name = "home", .max_bytes = 1024, .order = 200): every activation is
 *                read with home_section_read() (home_core.c) and kept, with a generation the screen polls;
 *                home_media_enabled() is its `media`
 *   dbg.home     GET: the screen's state (home_screen_dbg); SET {"widget": kind, "on_image"?, "entry"?: hex} builds
 *                that one widget alone in a panel at 16, 132 on a full-screen frame on lv_layer_top() (theme bg, or a
 *                black backdrop with on_image), refreshed every UI_REFRESH_MS and rebuilt when its height or
 *                layout_gen changes; {"close": true} removes it; ERR 4 for an unregistered kind
 *   dbg.home_act SET {"path": text | null}: home-fw's own section activation with that file on the card as home.cbor
 *
 * Tasks: registrations before app_main; activations on the main task (boot, before the UI) and the link task; the
 * screen reads on the LVGL task. The section store has its own mutex (a leaf).
 */
#include <errno.h>
#include <stdio.h>
#include <string.h>
#include <sys/stat.h>
#include "board_pins.h"
#include "esp_log.h"
#include "esp_lvgl_port.h"
#include "freertos/FreeRTOS.h"
#include "freertos/semphr.h"
#include "home_internal.h"
#include "m80_reg.h"
#include "profile.h"
#include "ui_screen.h"

static const char *TAG = "home";

#define CONFLICTS_MAX 4

/* ------------------------------------------------------------------------------------------------ registries */
static home_widget_t *s_widgets;   /* registration order */
static home_corner_t *s_corner;
static const char *s_conflict[CONFLICTS_MAX];
static int s_conflicts;
static home_widget_t *s_override_w; /* test builds: in front of the registered widget of its kind */
static home_corner_t *s_override_c;

static void conflict(const char *what)
{
    if (s_conflicts < CONFLICTS_MAX) s_conflict[s_conflicts] = what;
    s_conflicts++;
}

static home_widget_t *registered(const char *kind)
{
    for (home_widget_t *w = s_widgets; w; w = w->next)
        if (w->kind && kind && strcmp(w->kind, kind) == 0) return w;
    return NULL;
}

void home_widget_register(home_widget_t *w)
{
    if (!w || !w->kind || !w->kind[0] || registered(w->kind)) {
        conflict(w && w->kind ? w->kind : "(a widget without a kind)");
        return;
    }
    home_widget_t **p = &s_widgets;
    while (*p) p = &(*p)->next;
    w->next = NULL;
    *p = w;
}

home_widget_t *home_widget_of(const char *kind)
{
    if (s_override_w && kind && strcmp(s_override_w->kind, kind) == 0) return s_override_w;
    return registered(kind);
}

home_widget_t *home_widget_first(void) { return s_widgets; }

void home_widget_override(const char *kind, home_widget_t *w)
{
    (void)kind;
    s_override_w = w;
}

void home_corner_register(home_corner_t *c)
{
    if (!c || s_corner) {
        conflict(c && c->id ? c->id : "(a second corner item)");
        return;
    }
    c->next = NULL;
    s_corner = c;
}

home_corner_t *home_corner_item(void) { return s_override_c ? s_override_c : s_corner; }

void home_corner_override(home_corner_t *c) { s_override_c = c; }

/* ------------------------------------------------------------------------------------------------ the section */
static SemaphoreHandle_t s_mu;
static StaticSemaphore_t s_mu_buf;
static home_section_t s_sec;        /* the active one */
static uint32_t s_sec_gen;
static volatile bool s_media = true;

/* Before the boot activation (profile_boot, M80_PHASE_SETTINGS 900); also reports the registrations' conflicts, which
 * ran before logging worked. */
static void home_boot(m80_link_t *link)
{
    (void)link;
    s_mu = xSemaphoreCreateMutexStatic(&s_mu_buf);
    home_section_default(&s_sec, HOME_SEC_NONE);
    for (int i = 0; i < s_conflicts && i < CONFLICTS_MAX; i++)
        ESP_LOGE(TAG, "registry conflict: home %s registered twice, the second one is ignored", s_conflict[i]);
}
M80_INIT(home_boot, M80_PHASE_SETTINGS, 100, home_boot);

uint32_t home_section_get(home_section_t *out)
{
    xSemaphoreTake(s_mu, portMAX_DELAY);
    *out = s_sec;
    const uint32_t gen = s_sec_gen;
    xSemaphoreGive(s_mu);
    return gen;
}

void home_section_activate(home_in_status_t st, const uint8_t *data, size_t len)
{
    static home_section_t next; /* (activations come one at a time: the main task at boot, then the link task) */
    home_section_read(st, data, len, &next);
    xSemaphoreTake(s_mu, portMAX_DELAY);
    const bool same = home_section_equal(&next, &s_sec);
    s_sec = next;
    if (!same) s_sec_gen++;
    s_media = next.media;
    xSemaphoreGive(s_mu);
    ESP_LOGI(TAG, "section %s: media %s, %u entr%s%s", home_sec_status_name(next.status), next.media ? "on" : "off",
             (unsigned)next.n, next.n == 1 ? "y" : "ies", same ? " (unchanged)" : "");
}

bool home_media_enabled(void) { return s_media; }

static home_in_status_t in_status(profile_section_status_t st)
{
    switch (st) {
    case PROFILE_SECTION_NONE: return HOME_IN_NONE;
    case PROFILE_SECTION_ABSENT: return HOME_IN_ABSENT;
    case PROFILE_SECTION_PRESENT: return HOME_IN_PRESENT;
    case PROFILE_SECTION_TOO_LARGE: return HOME_IN_TOO_LARGE;
    default: return HOME_IN_UNREADABLE;
    }
}

static void home_on_activate(void *ctx, const profile_activation_t *a, const profile_section_data_t *d)
{
    (void)ctx, (void)a;
    home_section_activate(in_status(d->status), d->data, d->len);
}
PROFILE_SECTION(home_section, .name = HOME_SECTION_NAME, .max_bytes = HOME_SECTION_MAX, .order = HOME_SECTION_ORDER,
                .on_activate = home_on_activate);

/* ------------------------------------------------------------------------------------------------ dbg.home_act */
#define CARD_PATH_MAX 300

static int set_home_act(void *ctx, const m80_msg_t *m, m80_cbor_item_t value, m80_reply_t *r)
{
    (void)ctx, (void)m;
    static uint8_t file[HOME_SECTION_MAX];  /* link task: one request at a time */
    static const char *const ST[] = {"none", "absent", "present", "too_large", "unreadable"};
    m80_cbor_item_t v;
    char path[256];
    bool has_path = false;
    if (m80_cbor_type(value) != M80_CBOR_MAP || !m80_cbor_map_get(value, "path", &v)) {
        r->err_msg = "path";
        return M80_ERR_BAD_PAYLOAD;
    }
    if (m80_cbor_type(v) == M80_CBOR_TEXT) {
        if (!m80_cbor_get_text_buf(v, path, sizeof path) || path[0] != '/') {
            r->err_msg = "path";
            return M80_ERR_BAD_PAYLOAD;
        }
        has_path = true;
    } else if (!(m80_cbor_type(v) == M80_CBOR_SIMPLE && v.n == 1 && v.p[0] == 0xf6)) { /* null */
        r->err_msg = "path";
        return M80_ERR_BAD_PAYLOAD;
    }
    profile_section_status_t st = PROFILE_SECTION_ABSENT;
    size_t len = 0;
    if (has_path) {
        char full[CARD_PATH_MAX];
        snprintf(full, sizeof full, "%s%s", BOARD_SD_MOUNT_POINT, path);
        struct stat sb;
        if (stat(full, &sb) != 0) {
            st = errno == ENOENT ? PROFILE_SECTION_ABSENT : PROFILE_SECTION_UNREADABLE;
        } else if (S_ISDIR(sb.st_mode)) {
            st = PROFILE_SECTION_UNREADABLE;
        } else if (sb.st_size > (off_t)HOME_SECTION_MAX) {
            st = PROFILE_SECTION_TOO_LARGE;
        } else {
            FILE *f = fopen(full, "rb");
            st = PROFILE_SECTION_UNREADABLE;
            if (f) {
                len = fread(file, 1, (size_t)sb.st_size, f);
                if (!ferror(f) && len == (size_t)sb.st_size) st = PROFILE_SECTION_PRESENT;
                fclose(f);
            }
        }
    }
    const profile_activation_t a = {.source = PROFILE_SOURCE_CACHE, .has_host = true};
    const profile_section_data_t d = {.status = st, .data = st == PROFILE_SECTION_PRESENT ? file : NULL,
                                      .len = st == PROFILE_SECTION_PRESENT ? len : 0};
    home_on_activate(NULL, &a, &d); /* exactly as the profile component calls it */
    ESP_LOGI(TAG, "dbg.home_act: %s -> %s", has_path ? path : "-", ST[st]);
    return 0;
}
M80_SETTING(dbg_home_act, .key = "dbg.home_act", .set = set_home_act);

/* ------------------------------------------------------------------------------------------------ dbg.home */
static struct {
    home_widget_t *w;       /* the widget built alone, or NULL */
    lv_obj_t *frame, *panel;
    lv_timer_t *timer;
    home_look_t look;
    uint8_t entry[HOME_SECTION_MAX];
    size_t len;
    bool has_entry;
    int h;
    uint32_t gen;
} T; /* LVGL task (or under the LVGL lock) */

static const uint8_t *t_entry(void) { return T.has_entry ? T.entry : NULL; }
static int t_height(void) { return T.w->height ? T.w->height(T.w->ctx, t_entry(), T.len) : 0; }
static uint32_t t_gen(void) { return T.w->layout_gen ? T.w->layout_gen(T.w->ctx) : 0; }

static void t_build(void)
{
    T.h = t_height();
    T.gen = t_gen();
    if (T.h <= 0) return;
    lv_obj_t *p = ui_box(T.frame);
    lv_obj_set_pos(p, HOME_X0, HOME_WIDGETS_Y);
    lv_obj_set_size(p, HOME_PANEL_W, T.h);
    home_panel_style(p, T.look.on_image);
    T.panel = p;
    if (T.w->build) T.w->build(T.w->ctx, p, t_entry(), T.len, &T.look);
}

static void t_unbuild(void)
{
    if (!T.panel) return;
    if (T.w->release) T.w->release(T.w->ctx);
    lv_obj_delete(T.panel);
    T.panel = NULL;
}

static void t_tick(lv_timer_t *t)
{
    (void)t;
    if (!T.w) return;
    home_strip_observe();
    if (t_height() != T.h || t_gen() != T.gen) {
        t_unbuild();
        t_build();
    } else if (T.panel && T.w->refresh) {
        T.w->refresh(T.w->ctx, &T.look);
    }
}

static void t_close(void)
{
    if (!T.w) return;
    lv_timer_delete(T.timer);
    t_unbuild();
    lv_obj_delete(T.frame);
    memset(&T, 0, sizeof T);
}

static void t_open(home_widget_t *w, bool on_image, const uint8_t *entry, size_t len, bool has_entry)
{
    t_close();
    T.w = w;
    T.look.on_image = on_image;
    if (has_entry) memcpy(T.entry, entry, len);
    T.len = len;
    T.has_entry = has_entry;
    lv_obj_t *f = ui_box(lv_layer_top());
    lv_obj_set_size(f, UI_SIZE_CANVAS, UI_SIZE_CANVAS);
    if (on_image) {
        lv_obj_set_style_bg_color(f, lv_color_black(), 0);
        lv_obj_set_style_bg_opa(f, LV_OPA_COVER, 0);
    } else {
        lv_obj_add_style(f, ui_style_bg(UI_TK_BG), 0);
    }
    lv_obj_add_flag(f, LV_OBJ_FLAG_CLICKABLE); /* takes the touches the widget does not: the pager does not move */
    lv_obj_move_to_index(f, 0);               /* under the toast and protect's overlays on lv_layer_top() */
    T.frame = f;
    t_build();
    T.timer = lv_timer_create(t_tick, UI_REFRESH_MS, NULL);
}

static int hexval(char c)
{
    if (c >= '0' && c <= '9') return c - '0';
    if (c >= 'a' && c <= 'f') return c - 'a' + 10;
    if (c >= 'A' && c <= 'F') return c - 'A' + 10;
    return -1;
}

static int get_dbg_home(void *ctx, const m80_msg_t *m, m80_reply_t *r)
{
    (void)ctx, (void)m;
    if (!lvgl_port_lock(1000)) return M80_ERR_BUSY;
    home_screen_dbg(&r->w);
    lvgl_port_unlock();
    return 0;
}

static int set_dbg_home(void *ctx, const m80_msg_t *m, m80_cbor_item_t value, m80_reply_t *r)
{
    (void)ctx, (void)m;
    m80_cbor_item_t v;
    if (m80_cbor_type(value) != M80_CBOR_MAP) {
        r->err_msg = "value";
        return M80_ERR_BAD_PAYLOAD;
    }
    bool close;
    if (m80_cbor_map_get(value, "close", &v)) {
        if (!m80_cbor_get_bool(v, &close)) {
            r->err_msg = "close";
            return M80_ERR_BAD_PAYLOAD;
        }
        if (close) {
            if (!lvgl_port_lock(1000)) return M80_ERR_BUSY;
            t_close();
            lvgl_port_unlock();
        }
        return 0;
    }
    char kind[32];
    if (!m80_cbor_map_get(value, "widget", &v) || !m80_cbor_get_text_buf(v, kind, sizeof kind)) {
        r->err_msg = "widget";
        return M80_ERR_BAD_PAYLOAD;
    }
    bool on_image = false;
    if (m80_cbor_map_get(value, "on_image", &v) && !m80_cbor_get_bool(v, &on_image)) {
        r->err_msg = "on_image";
        return M80_ERR_BAD_PAYLOAD;
    }
    static uint8_t entry[HOME_SECTION_MAX]; /* link task: one request at a time */
    size_t len = 0;
    bool has_entry = false;
    if (m80_cbor_map_get(value, "entry", &v)) {
        const char *s;
        size_t n;
        if (!m80_cbor_get_text(v, &s, &n) || n % 2 || n / 2 > HOME_SECTION_MAX) {
            r->err_msg = "entry";
            return M80_ERR_BAD_PAYLOAD;
        }
        for (size_t i = 0; i < n / 2; i++) {
            int hi = hexval(s[2 * i]), lo = hexval(s[2 * i + 1]);
            if (hi < 0 || lo < 0) {
                r->err_msg = "entry";
                return M80_ERR_BAD_PAYLOAD;
            }
            entry[i] = (uint8_t)(hi << 4 | lo);
        }
        len = n / 2;
        has_entry = true;
    }
    if (!lvgl_port_lock(1000)) return M80_ERR_BUSY;
    home_widget_t *w = home_widget_of(kind);
    if (w) t_open(w, on_image, entry, len, has_entry);
    lvgl_port_unlock();
    if (!w) {
        r->err_msg = "unknown widget";
        return M80_ERR_NOT_FOUND;
    }
    return 0;
}
M80_SETTING(dbg_home, .key = "dbg.home", .get = get_dbg_home, .set = set_dbg_home);
