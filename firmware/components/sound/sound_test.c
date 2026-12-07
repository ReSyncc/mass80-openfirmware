/*
 * Test builds only (CONFIG_M80_SOUND_TEST, on with firmware/build.sh test): a further row of the sound panel (seam S2),
 * so the panel's 272 px form and the row's place are tested before any feature registers one (README "Acceptance
 * tests": "272 with a test-build further row"; the golden sound-panel-rows). It looks like the design's "Slider row"
 * (sound-panel.md, the reference sound-panel-rows: Screen brightness at 70 %), drawn, not interactive, and is offered
 * only while dbg.sound_test says so:
 *
 *   SET dbg.sound_test {"row": bool}
 *   GET dbg.sound_test {"row": bool, "builds": uint, "refreshes": uint, "releases": uint}
 *
 * Row-relative (row x 0 = screen x 32, y 0 = screen 332): icon tile 0, 16, 40 x 40 with sun (20 px, color.text-2);
 * title 56, 4 "Screen brightness" (type.text-m); value right edge 416, y 6, "70%" (type.mono-s); bar 56, 38, 360 x 20;
 * thumb drawn 12 x 36 at y 30. NEVER in an image meant for a keyboard.
 */
#include "sdkconfig.h"
#if CONFIG_M80_SOUND_TEST
#include "esp_lvgl_port.h"
#include "m80_reg.h"
#include "sound_ui.h"

#define LEVEL 70

static struct {
    bool on;
    uint32_t builds, refreshes, releases;
    home_look_t look;
} T;

static void row_draw(lv_event_t *e)
{
    lv_layer_t *layer = lv_event_get_layer(e);
    lv_area_t a;
    lv_obj_get_coords(lv_event_get_current_target(e), &a);
    const bool img = T.look.on_image;
    lv_area_t tile = {a.x1, a.y1 + 16, a.x1 + 39, a.y1 + 55};
    const sound_paint_t line = SOUND_TK(UI_TK_LINE);
    if (img) sound_fill(layer, &tile, SOUND_IMG(CONTROL), ui_radius(UI_RADIUS_CONTROL), NULL);
    else sound_fill(layer, &tile, SOUND_TK(UI_TK_SURFACE_2), ui_radius(UI_RADIUS_CONTROL), &line);
    sound_glyph(layer, "sun", 20, &tile, img ? SOUND_IMG(TEXT_2) : SOUND_TK(UI_TK_TEXT_2));
    sound_text(layer, "Screen brightness", UI_TYPE_TEXT_M, img ? SOUND_IMG(TEXT) : SOUND_TK(UI_TK_TEXT), a.x1 + 56,
               a.y1 + 4, 260, LV_TEXT_ALIGN_LEFT);
    sound_text(layer, "70%", UI_TYPE_MONO_S, img ? SOUND_IMG(TEXT) : SOUND_TK(UI_TK_TEXT), a.x1 + 316, a.y1 + 6, 100,
               LV_TEXT_ALIGN_RIGHT);
    sound_bar(layer, a.x1 + 56, a.y1 + 38, 360, 20, LEVEL, true, SOUND_TK(UI_TK_ACCENT),
              img ? SOUND_IMG(TRACK) : SOUND_TK(UI_TK_TRACK));
    sound_thumb(layer, a.x1 + 56 + sound_thumb_x(LEVEL, 360, sound_solid()), a.y1 + 30,
                img ? SOUND_IMG(TEXT) : SOUND_TK(UI_TK_TEXT), img ? SOUND_IMG(PANEL) : SOUND_TK(UI_TK_SURFACE));
}

static bool tr_shown(void *ctx)
{
    (void)ctx;
    return T.on;
}

static void tr_build(void *ctx, lv_obj_t *row, const home_look_t *look)
{
    (void)ctx;
    T.look = *look;
    T.builds++;
    lv_obj_t *o = ui_box(row);
    lv_obj_set_pos(o, 0, 0);
    lv_obj_set_size(o, SOUND_ROW_W, SOUND_ROW_H);
    lv_obj_add_event_cb(o, row_draw, LV_EVENT_DRAW_MAIN, NULL);
}

static void tr_refresh(void *ctx, const home_look_t *look)
{
    (void)ctx, (void)look;
    T.refreshes++;
}

static void tr_release(void *ctx)
{
    (void)ctx;
    T.releases++;
}

SOUND_ROW(test_brightness, .order = 100, .shown = tr_shown, .build = tr_build, .refresh = tr_refresh,
          .release = tr_release);

static int get_test(void *ctx, const m80_msg_t *m, m80_reply_t *r)
{
    (void)ctx, (void)m;
    m80_cbor_map_begin(&r->w);
    m80_cbor_kv_bool(&r->w, "row", T.on);
    m80_cbor_kv_uint(&r->w, "builds", T.builds);
    m80_cbor_kv_uint(&r->w, "refreshes", T.refreshes);
    m80_cbor_kv_uint(&r->w, "releases", T.releases);
    m80_cbor_map_end(&r->w);
    return 0;
}

static int set_test(void *ctx, const m80_msg_t *m, m80_cbor_item_t value, m80_reply_t *r)
{
    (void)ctx, (void)m;
    m80_cbor_item_t v;
    bool on;
    if (!m80_cbor_map_get(value, "row", &v) || !m80_cbor_get_bool(v, &on)) {
        r->err_msg = "row";
        return M80_ERR_BAD_PAYLOAD;
    }
    if (!lvgl_port_lock(1000)) return M80_ERR_BUSY;
    T.on = on;
    lvgl_port_unlock();
    return 0;
}
M80_SETTING(dbg_sound_test, .key = "dbg.sound_test", .get = get_test, .set = set_test);
#endif /* CONFIG_M80_SOUND_TEST */
