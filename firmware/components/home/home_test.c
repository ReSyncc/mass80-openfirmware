/*
 * Test builds only (CONFIG_M80_HOME_TEST, on with firmware/build.sh test): a fake large widget of kind "media" and a
 * fake corner item, so Home's stacking with media, the artwork background and the corner rules (docs/contracts/home/
 * README.md "Acceptance tests": "a test-build fake of kind media", "a fake large widget (test build) that asks for
 * artwork", "With a test-build corner item") are proven before media-fw and sound-fw merge. They are put in front of
 * whatever is registered (home_widget_override / home_corner_override), so a real media widget or sound item merged
 * later does not take their place in these tests, and are off until dbg.home_test turns them on:
 *
 *   SET dbg.home_test {"media": {"h": uint, "gen"?: uint (0), "art"?: hex | null (none)} | null,
 *                      "corner": {"visible": bool, "panel_h"?: uint, "close_ms"?: uint} | null, "reset"?: true}
 *   GET dbg.home_test {"media": {"on", "h", "builds", "releases", "refreshes", "presses"},
 *                      "corner": {"on", "visible", "builds", "releases", "refreshes", "panel_builds", "panel_releases",
 *                                 "panel_refreshes", "panel_presses"}}
 *
 * The fake media panel: "FAKE MEDIA" at 16, 16 and a 120 x 14 button at its bottom right (panel 296, h - 18), whose
 * clicks are counted ("presses"). The fake target: a 20 x 20 accent square at 26, 18 in the 72 x 56 target. The fake
 * panel: "PANEL" at 16, 16 and a 120 x 40 button at 16, 60 (counted: "panel_presses").
 * NEVER in an image meant for a keyboard.
 */
#include "sdkconfig.h"
#if CONFIG_M80_HOME_TEST
#include <string.h>
#include "esp_lvgl_port.h"
#include "home_internal.h"
#include "m80_reg.h"
#include "ui_screen.h"

static struct {
    bool on;
    int h;
    uint32_t gen;
    bool art;
    uint8_t sha[32];
    uint32_t builds, releases, refreshes, presses;
} M;

static struct {
    bool on, visible;
    int panel_h;
    uint32_t builds, releases, refreshes, panel_builds, panel_releases, panel_refreshes, panel_presses;
} C;

/* ------------------------------------------------------------------------------------------------ fake media */
static int fm_height(void *ctx, const uint8_t *entry, size_t len)
{
    (void)ctx, (void)entry, (void)len;
    return M.h;
}

static uint32_t fm_gen(void *ctx)
{
    (void)ctx;
    return M.gen;
}

static bool fm_background(void *ctx, uint8_t sha[32])
{
    (void)ctx;
    if (!M.art) return false;
    memcpy(sha, M.sha, 32);
    return true;
}

static void fm_click(lv_event_t *e)
{
    (void)e;
    M.presses++;
}

static void fm_build(void *ctx, lv_obj_t *panel, const uint8_t *entry, size_t len, const home_look_t *look)
{
    (void)ctx, (void)entry, (void)len;
    M.builds++;
    lv_obj_t *l = ui_label(panel, ui_font(UI_TYPE_TEXT_M), UI_TK_TEXT, "FAKE MEDIA");
    if (look->on_image) lv_obj_set_style_text_color(l, lv_color_hex(UI_IMAGE_TEXT_RGB888), 0);
    lv_obj_set_pos(l, 16, 16);
    lv_obj_t *b = lv_button_create(panel);
    lv_obj_set_pos(b, 296, M.h - 18);
    lv_obj_set_size(b, 120, 14);
    lv_obj_add_event_cb(b, fm_click, LV_EVENT_CLICKED, NULL);
}

static void fm_refresh(void *ctx, const home_look_t *look)
{
    (void)ctx, (void)look;
    M.refreshes++;
}

static void fm_release(void *ctx)
{
    (void)ctx;
    M.releases++;
}

static home_widget_t s_media = {.id = "test_media", .kind = "media", .height = fm_height, .layout_gen = fm_gen,
                                .background = fm_background, .build = fm_build, .refresh = fm_refresh,
                                .release = fm_release};

/* ------------------------------------------------------------------------------------------------ fake corner */
static bool fc_visible(void *ctx)
{
    (void)ctx;
    return C.visible;
}

static void fc_build(void *ctx, lv_obj_t *target, const home_look_t *look)
{
    (void)ctx, (void)look;
    C.builds++;
    lv_obj_t *sq = ui_box(target);
    lv_obj_set_pos(sq, 26, 18);
    lv_obj_set_size(sq, 20, 20);
    lv_obj_add_style(sq, ui_style_bg(UI_TK_ACCENT), 0);
}

static void fc_refresh(void *ctx, const home_look_t *look, bool panel_open)
{
    (void)ctx, (void)look, (void)panel_open;
    C.refreshes++;
}

static void fc_release(void *ctx)
{
    (void)ctx;
    C.releases++;
}

static int fc_panel_height(void *ctx)
{
    (void)ctx;
    return C.panel_h;
}

static void fc_panel_click(lv_event_t *e)
{
    (void)e;
    C.panel_presses++;
}

static void fc_panel_build(void *ctx, lv_obj_t *panel, const home_look_t *look)
{
    (void)ctx;
    C.panel_builds++;
    lv_obj_t *l = ui_label(panel, ui_font(UI_TYPE_TEXT_M), UI_TK_TEXT, "PANEL");
    if (look->on_image) lv_obj_set_style_text_color(l, lv_color_hex(UI_IMAGE_TEXT_RGB888), 0);
    lv_obj_set_pos(l, 16, 16);
    lv_obj_t *b = lv_button_create(panel);
    lv_obj_set_pos(b, 16, 60);
    lv_obj_set_size(b, 120, 40);
    lv_obj_add_event_cb(b, fc_panel_click, LV_EVENT_CLICKED, NULL);
}

static void fc_panel_refresh(void *ctx, const home_look_t *look)
{
    (void)ctx, (void)look;
    C.panel_refreshes++;
}

static void fc_panel_release(void *ctx)
{
    (void)ctx;
    C.panel_releases++;
}

static home_corner_t s_corner = {.id = "test_corner", .visible = fc_visible, .build = fc_build, .refresh = fc_refresh,
                                 .release = fc_release, .panel_height = fc_panel_height,
                                 .panel_build = fc_panel_build, .panel_refresh = fc_panel_refresh,
                                 .panel_release = fc_panel_release};

/* ------------------------------------------------------------------------------------------------ dbg.home_test */
static int hexval(char c)
{
    if (c >= '0' && c <= '9') return c - '0';
    if (c >= 'a' && c <= 'f') return c - 'a' + 10;
    if (c >= 'A' && c <= 'F') return c - 'A' + 10;
    return -1;
}

static bool is_null(m80_cbor_item_t v) { return m80_cbor_type(v) == M80_CBOR_SIMPLE && v.n == 1 && v.p[0] == 0xf6; }

static bool get_u(m80_cbor_item_t map, const char *key, uint64_t *out)
{
    m80_cbor_item_t v;
    return !m80_cbor_map_get(map, key, &v) || m80_cbor_get_uint(v, out);
}

static int set_home_test(void *ctx, const m80_msg_t *m, m80_cbor_item_t value, m80_reply_t *r)
{
    (void)ctx, (void)m;
    m80_cbor_item_t v, x;
    if (m80_cbor_type(value) != M80_CBOR_MAP) {
        r->err_msg = "value";
        return M80_ERR_BAD_PAYLOAD;
    }
    if (!lvgl_port_lock(1000)) return M80_ERR_BUSY;
    int err = 0;
    bool b;
    if (m80_cbor_map_get(value, "reset", &v) && m80_cbor_get_bool(v, &b) && b) {
        M.builds = M.releases = M.refreshes = M.presses = 0;
        C.builds = C.releases = C.refreshes = C.panel_builds = C.panel_releases = C.panel_refreshes = 0;
        C.panel_presses = 0;
    }
    if (m80_cbor_map_get(value, "media", &v)) {
        uint64_t h = 0, gen = 0; /* each SET says it all: an absent gen is 0, an absent art none */
        if (is_null(v)) {
            M.on = false;
            home_widget_override("media", NULL);
        } else if (m80_cbor_type(v) != M80_CBOR_MAP || !m80_cbor_map_get(v, "h", &x) || !m80_cbor_get_uint(x, &h) ||
                   h > 400 || !get_u(v, "gen", &gen)) {
            r->err_msg = "media";
            err = M80_ERR_BAD_PAYLOAD;
        } else {
            M.h = (int)h;
            M.gen = (uint32_t)gen;
            M.art = false;
            if (m80_cbor_map_get(v, "art", &x)) {
                const char *s;
                size_t n;
                if (is_null(x)) {
                    M.art = false;
                } else if (m80_cbor_get_text(x, &s, &n) && n == 64) {
                    for (int i = 0; i < 32; i++) M.sha[i] = (uint8_t)(hexval(s[2 * i]) << 4 | hexval(s[2 * i + 1]));
                    M.art = true;
                } else {
                    r->err_msg = "art";
                    err = M80_ERR_BAD_PAYLOAD;
                }
            }
            M.on = true;
            home_widget_override("media", &s_media);
        }
    }
    if (!err && m80_cbor_map_get(value, "corner", &v)) {
        uint64_t ph = C.panel_h ? (uint64_t)C.panel_h : 200, close_ms = s_corner.panel_close_ms;
        bool vis = false;
        if (is_null(v)) {
            C.on = false;
            home_corner_override(NULL);
        } else if (m80_cbor_type(v) != M80_CBOR_MAP || !m80_cbor_map_get(v, "visible", &x) ||
                   !m80_cbor_get_bool(x, &vis) || !get_u(v, "panel_h", &ph) || !get_u(v, "close_ms", &close_ms)) {
            r->err_msg = "corner";
            err = M80_ERR_BAD_PAYLOAD;
        } else {
            C.visible = vis;
            C.panel_h = (int)ph;
            s_corner.panel_close_ms = (uint32_t)close_ms;
            C.on = true;
            home_corner_override(&s_corner);
        }
    }
    lvgl_port_unlock();
    return err;
}

static int get_home_test(void *ctx, const m80_msg_t *m, m80_reply_t *r)
{
    (void)ctx, (void)m;
    m80_cbor_writer_t *w = &r->w;
    m80_cbor_map_begin(w);
    m80_cbor_put_text(w, "media");
    m80_cbor_map_begin(w);
    m80_cbor_kv_bool(w, "on", M.on);
    m80_cbor_kv_uint(w, "h", (uint64_t)M.h);
    m80_cbor_kv_uint(w, "builds", M.builds);
    m80_cbor_kv_uint(w, "releases", M.releases);
    m80_cbor_kv_uint(w, "refreshes", M.refreshes);
    m80_cbor_kv_uint(w, "presses", M.presses);
    m80_cbor_map_end(w);
    m80_cbor_put_text(w, "corner");
    m80_cbor_map_begin(w);
    m80_cbor_kv_bool(w, "on", C.on);
    m80_cbor_kv_bool(w, "visible", C.visible);
    m80_cbor_kv_uint(w, "builds", C.builds);
    m80_cbor_kv_uint(w, "releases", C.releases);
    m80_cbor_kv_uint(w, "refreshes", C.refreshes);
    m80_cbor_kv_uint(w, "panel_builds", C.panel_builds);
    m80_cbor_kv_uint(w, "panel_releases", C.panel_releases);
    m80_cbor_kv_uint(w, "panel_refreshes", C.panel_refreshes);
    m80_cbor_kv_uint(w, "panel_presses", C.panel_presses);
    m80_cbor_map_end(w);
    m80_cbor_map_end(w);
    return 0;
}
M80_SETTING(dbg_home_test, .key = "dbg.home_test", .get = get_home_test, .set = set_home_test);

#endif /* CONFIG_M80_HOME_TEST */
