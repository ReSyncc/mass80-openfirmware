/*
 * Test builds only (CONFIG_M80_SD_TEST_ROWS, on with firmware/build.sh test): rows and report keys registered the
 * way theme-fw and power-fw2 register theirs, so tests/test_m80fw_settings_device_rows.py proves contributed rows of
 * every kind, a LINK row's sub-page and reporting before those features merge.
 *
 *   main   tst_button (250, "Press" pill: reports tst.key), tst_switch (350, caption), tst_link (450, sub-page with
 *          a "Close" pill that calls sd_subpage_close)
 *   about  tst_action (500, "Run" pill; disabled on request)
 *   keys   tst.key (label "Test": a refusal toasts "Test failed: <reason>"), tst.quiet (no label: no toast);
 *          value: the text set with dbg.sd_test ("" = nothing to report: the slot is cleared quietly)
 *   dbg.sd_test   GET {"value", "presses", "actions", "switch", "subpages", "reported", "outcomes": [[outcome,
 *                 reason | null]] of tst.key, "quiet": [...] of tst.quiet}; SET {"value"?: text, "change"?: key
 *                 (sd_changed, result in "reported"), "disabled"?: bool, "clear"?: true, "toast"?: [kind, text]
 *                 (sd_toast as another feature calls it)}
 * sd_test_dup.c registers the same row id and wire key a second time (reported at boot, ignored).
 */
#include "sdkconfig.h"
#if CONFIG_M80_SD_TEST_ROWS
#include <stdio.h>
#include <string.h>
#include "esp_log.h"
#include "m80_reg.h"
#include "sd_test_rows.h"
#include "sd_ui.h"
#include "settings_device.h"

static const char *TAG = "settings_device";

static char s_value[33] = "paper";
static volatile int s_presses, s_actions, s_switch, s_subpages, s_reported = -1;
static volatile bool s_disabled;
#define MAX_OUT 8
typedef struct {
    int n;
    struct {
        int o;
        char reason[49];
    } v[MAX_OUT];
} outs_t;
static outs_t s_out, s_qout; /* (link task writes, link task reads in dbg) */

bool sd_test_encode(void *ctx, m80_cbor_writer_t *w)
{
    (void)ctx;
    if (!s_value[0]) return false;
    m80_cbor_put_text(w, s_value);
    return true;
}

void sd_test_outcome(void *ctx, sd_outcome_t o, const char *reason)
{
    outs_t *out = ctx ? (outs_t *)ctx : &s_out;
    ESP_LOGI(TAG, "test key outcome %d%s%s", (int)o, reason ? ": " : "", reason ? reason : "");
    if (out->n < MAX_OUT) {
        out->v[out->n].o = (int)o;
        snprintf(out->v[out->n].reason, sizeof out->v[out->n].reason, "%s", reason ? reason : "");
        out->n++;
    }
}

SD_KEY(tst_key, .key = "tst.key", .label = "Test", .encode = sd_test_encode, .outcome = sd_test_outcome, .ctx = &s_out);
SD_KEY(tst_quiet, .key = "tst.quiet", .label = NULL, .encode = sd_test_encode, .outcome = sd_test_outcome,
       .ctx = &s_qout);

void sd_test_press(void *ctx)
{
    (void)ctx;
    s_presses++;
    s_reported = sd_changed("tst.key");
}

static int switch_level(void *ctx)
{
    (void)ctx;
    return s_switch;
}

static void switch_set(void *ctx, int level, bool released)
{
    (void)ctx;
    if (released) s_switch = level ? 1 : 0;
}

static void link_value(void *ctx, char *buf, size_t n)
{
    (void)ctx;
    snprintf(buf, n, "Sub-page");
}

static void close_pressed(lv_event_t *e)
{
    (void)e;
    if (sd_tap_ok()) sd_subpage_close(); /* as a picker does right after a pick */
}

static void link_build(void *ctx, lv_obj_t *body)
{
    (void)ctx;
    s_subpages++;
    lv_obj_t *l = sd_label(body, UI_TYPE_MONO_S, UI_TK_MUTED, "TEST SUB-PAGE");
    lv_obj_set_pos(l, 0, 0);
    lv_obj_t *p = sd_pill(body, "Close");
    lv_obj_set_pos(p, 0, 40);
    lv_obj_add_event_cb(p, close_pressed, LV_EVENT_CLICKED, NULL);
}

static void action_pressed(void *ctx)
{
    (void)ctx;
    s_actions++;
}

static bool action_enabled(void *ctx)
{
    (void)ctx;
    return !s_disabled;
}

SD_ROW(tst_button, SD_TEST_BUTTON_FIELDS);
SD_ROW(tst_switch, .page = SD_PAGE_MAIN, .order = 350, .kind = SD_ROW_SWITCH, .label = "Test switch",
       .caption = "For tests", .glyph = "awake", .hue = UI_HUE_ORANGE, .level = switch_level, .on_level = switch_set,
       .enabled = action_enabled);
SD_ROW(tst_link, .page = SD_PAGE_MAIN, .order = 450, .kind = SD_ROW_LINK, .label = "Test page", .glyph = "theme",
       .hue = UI_HUE_PINK, .value = link_value, .build_subpage = link_build);
SD_ROW(tst_action, .page = SD_PAGE_ABOUT, .order = 500, .kind = SD_ROW_ACTION, .label = "Test action",
       .caption = "Takes 0 seconds", .glyph = "ghosting", .hue = UI_HUE_TEAL, .button = "Run", .on_press = action_pressed,
       .enabled = action_enabled);

static void put_outs(m80_cbor_writer_t *w, const char *k, const outs_t *o)
{
    m80_cbor_put_text(w, k);
    m80_cbor_array_begin(w);
    for (int i = 0; i < o->n; i++) {
        m80_cbor_array_begin(w);
        m80_cbor_put_uint(w, (uint64_t)o->v[i].o);
        if (o->v[i].o == SD_OUTCOME_REJECTED) m80_cbor_put_text(w, o->v[i].reason);
        else m80_cbor_put_null(w);
        m80_cbor_array_end(w);
    }
    m80_cbor_array_end(w);
}

static int get_dbg(void *ctx, const m80_msg_t *m, m80_reply_t *r)
{
    (void)ctx;
    (void)m;
    m80_cbor_writer_t *w = &r->w;
    m80_cbor_map_begin(w);
    m80_cbor_kv_text(w, "value", s_value);
    m80_cbor_kv_int(w, "presses", s_presses);
    m80_cbor_kv_int(w, "actions", s_actions);
    m80_cbor_kv_int(w, "switch", s_switch);
    m80_cbor_kv_int(w, "subpages", s_subpages);
    m80_cbor_kv_int(w, "reported", s_reported);
    put_outs(w, "outcomes", &s_out);
    put_outs(w, "quiet", &s_qout);
    m80_cbor_map_end(w);
    return 0;
}

static int set_dbg(void *ctx, const m80_msg_t *m, m80_cbor_item_t value, m80_reply_t *r)
{
    (void)ctx;
    (void)m;
    m80_cbor_item_t v;
    char key[24];
    bool b;
    if (m80_cbor_type(value) != M80_CBOR_MAP) return M80_ERR_BAD_PAYLOAD;
    if (m80_cbor_map_get(value, "clear", &v) && m80_cbor_get_bool(v, &b) && b) {
        s_out.n = s_qout.n = 0;
        s_presses = s_actions = 0;
        s_reported = -1;
    }
    if (m80_cbor_map_get(value, "value", &v) && !m80_cbor_get_text_buf(v, s_value, sizeof s_value)) {
        r->err_msg = "value";
        return M80_ERR_BAD_PAYLOAD;
    }
    if (m80_cbor_map_get(value, "disabled", &v) && m80_cbor_get_bool(v, &b)) s_disabled = b;
    if (m80_cbor_map_get(value, "toast", &v)) {
        m80_cbor_item_t k, t;
        uint64_t kind;
        char text[96];
        if (!m80_cbor_array_at(v, 0, &k) || !m80_cbor_get_uint(k, &kind) || !m80_cbor_array_at(v, 1, &t) ||
            !m80_cbor_get_text_buf(t, text, sizeof text)) {
            r->err_msg = "toast";
            return M80_ERR_BAD_PAYLOAD;
        }
        sd_toast((sd_toast_kind_t)kind, text);
    }
    if (m80_cbor_map_get(value, "change", &v)) {
        if (!m80_cbor_get_text_buf(v, key, sizeof key)) {
            r->err_msg = "change";
            return M80_ERR_BAD_PAYLOAD;
        }
        s_reported = sd_changed(key); /* as if the person changed it on the keyboard */
    }
    return 0;
}
M80_SETTING(dbg_sd_test, .key = "dbg.sd_test", .get = get_dbg, .set = set_dbg);

#endif /* CONFIG_M80_SD_TEST_ROWS */
