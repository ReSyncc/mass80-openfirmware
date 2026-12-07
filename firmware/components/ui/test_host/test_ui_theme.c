/* The theme seam's portable half (ui_theme_core.c): the token table, built-in lookup, switch sanitising, and the
 * apply / no-op decision with its restyle -> listeners -> repaint sequence. The LVGL half is covered by the emulator
 * (tests/test_m80fw_theme_seam*.py). */
#include "tiny_test.h"
#include "ui_theme.h"

/* ------------------------------------------------------------------------------------------------ fakes */
static char s_log[256];
static void log_add(const char *what)
{
    size_t n = strlen(s_log);
    snprintf(s_log + n, sizeof s_log - n, "%s%s", n ? " " : "", what);
}
static int s_restyles, s_repaints;
static void fake_restyle(void *ctx) { (void)ctx; s_restyles++; log_add("restyle"); }
static void fake_repaint(void *ctx) { (void)ctx; s_repaints++; log_add("repaint"); }
static const ui_theme_ops_t OPS = {.restyle = fake_restyle, .repaint = fake_repaint, .ctx = NULL};

static const ui_theme_t *s_seen;
static char s_seen_id[UI_THEME_ID_MAX + 1];
static void listener_b(const ui_theme_t *t) { log_add("b"); s_seen = t; memcpy(s_seen_id, t->id, sizeof s_seen_id); }
static void listener_a(const ui_theme_t *t) { (void)t; log_add("a"); }
static void listener_c(const ui_theme_t *t) { (void)t; log_add("c"); }
static ui_theme_listener_t L_B = {.id = "b", .order = 10, .fn = listener_b};
static ui_theme_listener_t L_A = {.id = "a", .order = 10, .fn = listener_a};
static ui_theme_listener_t L_C = {.id = "c", .order = 5, .fn = listener_c};

static void reset(void)
{
    ui_theme_core_reset();
    s_log[0] = 0;
    s_restyles = s_repaints = 0;
    s_seen = NULL;
}

static ui_theme_t builtin(const char *id)
{
    ui_theme_t t;
    ui_theme_from_builtin(&t, ui_theme_builtin(id));
    return t;
}

/* ------------------------------------------------------------------------------------------------ tests */
static void test_default_is_graphite(void)
{
    reset();
    const ui_builtin_theme_t *g = &UI_BUILTIN_THEMES[UI_BUILTIN_THEME_DEFAULT];
    CHECK_STR(g->id, "graphite");
    const ui_theme_t *t = ui_theme_current();
    CHECK_STR(t->id, "graphite");
    CHECK_EQ_INT(t->scheme, UI_SCHEME_DARK);
    for (int i = 0; i < UI_TK_COUNT; i++) {
        CHECK_EQ_INT(ui_tk_rgb565((ui_token_t)i), g->rgb565[i]);
        CHECK_EQ_INT(ui_tk_rgb888((ui_token_t)i), g->rgb888[i]);
    }
    CHECK_EQ_INT(ui_switch(UI_SWITCH_TILE_STYLE), UI_THEME_DEFAULT_TILE_STYLE);
    CHECK_EQ_INT(ui_switch(UI_SWITCH_RADIUS), UI_THEME_DEFAULT_RADIUS);
    CHECK_EQ_INT(ui_switch(UI_SWITCH_BAR_STYLE), UI_THEME_DEFAULT_BAR_STYLE);
    CHECK_EQ_INT(ui_switch(UI_SWITCH_TYPEFACE), UI_THEME_DEFAULT_TYPEFACE);
    CHECK_EQ_INT(ui_radius(UI_RADIUS_TILE), UI_RADIUS_SOFT_TILE);
    CHECK_EQ_INT(ui_radius(UI_RADIUS_CARD), UI_RADIUS_SOFT_CARD);
    CHECK_EQ_INT(ui_radius(UI_RADIUS_BADGE), UI_RADIUS_SOFT_BADGE);
    CHECK_EQ_INT(ui_tk_rgb888(UI_TK_BG), 0x080808); /* graphite bg, as generated */
}

static void test_out_of_range_reads(void)
{
    reset();
    CHECK_EQ_INT(ui_tk_rgb565((ui_token_t)UI_TK_COUNT), ui_tk_rgb565(UI_TK_TEXT));
    CHECK_EQ_INT(ui_tk_rgb565((ui_token_t)-1), ui_tk_rgb565(UI_TK_TEXT));
    CHECK_EQ_INT(ui_switch((ui_switch_t)UI_SWITCH_COUNT), 0);
    CHECK_EQ_INT(ui_radius((ui_radius_t)UI_RADIUS_COUNT), 0);
    CHECK_EQ_INT(ui_tk_rgb565(UI_TK_HUE_NEUTRAL_FILL), ui_tk_rgb565(UI_TK_RAISE)); /* hue 0 aliases */
}

static void test_builtin_lookup(void)
{
    static const char *ids[UI_BUILTIN_THEME_COUNT] = {"graphite", "slate", "midnight", "ember", "paper"};
    for (int i = 0; i < UI_BUILTIN_THEME_COUNT; i++) {
        const ui_builtin_theme_t *b = ui_theme_builtin(ids[i]);
        /* (UI_BUILTIN_THEMES is a static in a header: every file has its own copy, so compare contents) */
        CHECK(b != NULL);
        CHECK_STR(b->id, UI_BUILTIN_THEMES[i].id);
        CHECK_MEM(b->rgb565, sizeof b->rgb565, UI_BUILTIN_THEMES[i].rgb565, sizeof b->rgb565);
        CHECK_MEM(b->switches, sizeof b->switches, UI_BUILTIN_THEMES[i].switches, sizeof b->switches);
    }
    CHECK(ui_theme_builtin(NULL) == NULL);
    CHECK(ui_theme_builtin("") == NULL);
    CHECK(ui_theme_builtin("Graphite") == NULL);
    CHECK(ui_theme_builtin("graph") == NULL);
    CHECK(ui_theme_builtin("graphite ") == NULL);
    CHECK(ui_theme_builtin("papers") == NULL);
    ui_theme_t t = builtin("paper");
    CHECK_STR(t.id, "paper");
    CHECK_EQ_INT(t.scheme, UI_SCHEME_LIGHT);
    CHECK_MEM(t.rgb565, sizeof t.rgb565, UI_BUILTIN_THEMES[4].rgb565, sizeof UI_BUILTIN_THEMES[4].rgb565);
    CHECK_MEM(t.sw, sizeof t.sw, UI_BUILTIN_THEMES[4].switches, sizeof UI_BUILTIN_THEMES[4].switches);
}

/* the generated RGB888 values are exactly the seam's expansion of the RGB565 words (contract resolution step 5) */
static void test_rgb565_expansion_matches_generated(void)
{
    for (int i = 0; i < UI_BUILTIN_THEME_COUNT; i++)
        for (int k = 0; k < UI_TK_COUNT; k++)
            CHECK_EQ_INT(ui_rgb565_to_rgb888(UI_BUILTIN_THEMES[i].rgb565[k]), UI_BUILTIN_THEMES[i].rgb888[k]);
    CHECK_EQ_INT(ui_rgb565_to_rgb888(0x0000), 0x000000);
    CHECK_EQ_INT(ui_rgb565_to_rgb888(0xFFFF), 0xFFFFFF);
    CHECK_EQ_INT(ui_rgb565_to_rgb888(UI_FIXED_AMBIENT_CLOCK_RGB565), UI_FIXED_AMBIENT_CLOCK_RGB888);
    CHECK_EQ_INT(ui_rgb565_to_rgb888(UI_FIXED_MUTED_RGB565), UI_FIXED_MUTED_RGB888);
}

static void test_apply_restyles_once_then_noop(void)
{
    reset();
    ui_theme_t paper = builtin("paper");
    CHECK(ui_theme_core_apply(&paper, &OPS));
    CHECK_EQ_INT(s_restyles, 1);
    CHECK_EQ_INT(s_repaints, 1);
    CHECK_STR(ui_theme_current()->id, "paper");
    for (int k = 0; k < UI_TK_COUNT; k++) CHECK_EQ_INT(ui_tk_rgb565((ui_token_t)k), UI_BUILTIN_THEMES[4].rgb565[k]);
    CHECK_EQ_INT(ui_tk_rgb888(UI_TK_BG), 0xefefef);
    /* the same theme again: nothing */
    CHECK(!ui_theme_core_apply(&paper, &OPS));
    CHECK_EQ_INT(s_restyles, 1);
    CHECK_EQ_INT(s_repaints, 1);
    /* back to graphite: once more */
    ui_theme_t g = builtin("graphite");
    CHECK(ui_theme_core_apply(&g, &OPS));
    CHECK_EQ_INT(s_repaints, 2);
    CHECK_EQ_INT(ui_tk_rgb888(UI_TK_BG), 0x080808);
    /* no ops at all (before the UI exists): the table still changes */
    CHECK(ui_theme_core_apply(&paper, NULL));
    CHECK_EQ_INT(ui_tk_rgb888(UI_TK_BG), 0xefefef);
    CHECK_EQ_INT(s_repaints, 2);
}

static void test_one_token_or_switch_is_a_change(void)
{
    reset();
    ui_theme_t t = *ui_theme_current();
    t.rgb565[UI_TK_HUE_PINK_ON] ^= 1;                    /* the last token */
    CHECK(ui_theme_core_apply(&t, &OPS));
    CHECK_EQ_INT(s_repaints, 1);
    t = builtin("graphite");
    t.sw[UI_SWITCH_BAR_STYLE] = UI_BAR_STYLE_SOLID;
    CHECK(ui_theme_core_apply(&t, &OPS));                /* (from the modified table: a change anyway) */
    CHECK(!ui_theme_core_apply(&t, &OPS));
    t.sw[UI_SWITCH_BAR_STYLE] = UI_BAR_STYLE_SEGMENTED;
    CHECK(ui_theme_core_apply(&t, &OPS));
    CHECK_EQ_INT(s_repaints, 3);
}

static void test_id_and_scheme_alone_are_not_a_change(void)
{
    reset();
    ui_theme_t t = builtin("graphite");
    snprintf(t.id, sizeof t.id, "my-graphite");
    t.scheme = UI_SCHEME_LIGHT;
    CHECK(!ui_theme_core_apply(&t, &OPS));               /* identical colours and switches: no repaint ... */
    CHECK_EQ_INT(s_restyles + s_repaints, 0);
    CHECK_STR(ui_theme_current()->id, "my-graphite");    /* ... but the id and scheme are taken over */
    CHECK_EQ_INT(ui_theme_current()->scheme, UI_SCHEME_LIGHT);
}

static void test_sanitising(void)
{
    reset();
    /* slate asks for alexandria, which this firmware renders (its fonts are compiled in): every switch as given */
    ui_theme_t slate = builtin("slate");
    CHECK_EQ_INT(slate.sw[UI_SWITCH_TYPEFACE], UI_TYPEFACE_ALEXANDRIA);
    CHECK(ui_theme_core_apply(&slate, &OPS));
    CHECK_EQ_INT(ui_switch(UI_SWITCH_TILE_STYLE), UI_TILE_STYLE_GLYPH);
    CHECK_EQ_INT(ui_switch(UI_SWITCH_RADIUS), UI_RADIUS_SET_ROUND);
    CHECK_EQ_INT(ui_switch(UI_SWITCH_BAR_STYLE), UI_BAR_STYLE_SOLID);
    CHECK_EQ_INT(ui_switch(UI_SWITCH_TYPEFACE), UI_TYPEFACE_ALEXANDRIA);
    CHECK_EQ_INT(ui_radius(UI_RADIUS_CARD), UI_RADIUS_ROUND_CARD);
    CHECK_EQ_INT(ui_radius(UI_RADIUS_CONTROL), UI_RADIUS_ROUND_CONTROL);
    CHECK(!ui_theme_core_apply(&slate, &OPS));           /* idempotent after sanitising, too */
    CHECK_EQ_INT(ui_theme_switch_in_effect(UI_SWITCH_TYPEFACE, UI_TYPEFACE_ALEXANDRIA), UI_TYPEFACE_ALEXANDRIA);
    CHECK_EQ_INT(ui_theme_switch_in_effect(UI_SWITCH_RADIUS, UI_RADIUS_SET_SHARP), UI_RADIUS_SET_SHARP);
    CHECK_EQ_INT(ui_theme_switch_in_effect((ui_switch_t)UI_SWITCH_COUNT, 1), 0);
    /* a typeface value this firmware does not know: geist; a change of the typeface alone is a change (a repaint) */
    ui_theme_t g = builtin("graphite");
    g.sw[UI_SWITCH_TYPEFACE] = UI_TYPEFACE_COUNT;
    CHECK(ui_theme_core_apply(&g, &OPS));
    CHECK_EQ_INT(ui_switch(UI_SWITCH_TYPEFACE), UI_TYPEFACE_GEIST);
    int repaints = s_repaints;
    g.sw[UI_SWITCH_TYPEFACE] = UI_TYPEFACE_ALEXANDRIA;
    CHECK(ui_theme_core_apply(&g, &OPS));
    CHECK_EQ_INT(s_repaints, repaints + 1);
    CHECK_EQ_INT(ui_switch(UI_SWITCH_TYPEFACE), UI_TYPEFACE_ALEXANDRIA);

    /* unknown switch values -> that switch's default, others kept; unknown scheme -> dark */
    ui_theme_t t = builtin("paper");
    t.sw[UI_SWITCH_TILE_STYLE] = 7;
    t.sw[UI_SWITCH_RADIUS] = UI_RADIUS_SET_COUNT;
    t.sw[UI_SWITCH_BAR_STYLE] = 255;
    t.scheme = 5;
    ui_theme_core_apply(&t, &OPS);
    CHECK_EQ_INT(ui_switch(UI_SWITCH_TILE_STYLE), UI_THEME_DEFAULT_TILE_STYLE);
    CHECK_EQ_INT(ui_switch(UI_SWITCH_RADIUS), UI_THEME_DEFAULT_RADIUS);
    CHECK_EQ_INT(ui_switch(UI_SWITCH_BAR_STYLE), UI_THEME_DEFAULT_BAR_STYLE);
    CHECK_EQ_INT(ui_switch(UI_SWITCH_TYPEFACE), UI_TYPEFACE_GEIST);
    CHECK_EQ_INT(ui_theme_current()->scheme, UI_SCHEME_DARK);
    CHECK_EQ_INT(ui_radius(UI_RADIUS_TILE), UI_RADIUS_SOFT_TILE);

    /* an id with no terminator in the buffer did not fit: "" */
    memset(t.id, 'x', sizeof t.id);
    ui_theme_core_apply(&t, &OPS);
    CHECK_STR(ui_theme_current()->id, "");
    /* exactly 32 bytes fits */
    memset(t.id, 'y', UI_THEME_ID_MAX);
    t.id[UI_THEME_ID_MAX] = '\0';
    ui_theme_core_apply(&t, &OPS);
    CHECK_EQ_INT(strlen(ui_theme_current()->id), UI_THEME_ID_MAX);
}

static void test_listeners_order_and_no_op(void)
{
    ui_theme_listen(&L_B);
    ui_theme_listen(&L_A);
    ui_theme_listen(&L_C);
    reset();
    ui_theme_t ember = builtin("ember");
    CHECK(ui_theme_core_apply(&ember, &OPS));
    CHECK_STR(s_log, "restyle c a b repaint");           /* restyle, listeners by (order, id), then one repaint */
    CHECK(s_seen == ui_theme_current());                 /* listeners see the new table */
    CHECK_STR(s_seen_id, "ember");
    s_log[0] = 0;
    CHECK(!ui_theme_core_apply(&ember, &OPS));
    CHECK_STR(s_log, "");                                /* a no-op notifies nobody */
    ui_theme_t mid = builtin("midnight");
    CHECK(ui_theme_core_apply(&mid, NULL));              /* no ops: listeners still run */
    CHECK_STR(s_log, "c a b");
    reset(); /* (listeners stay registered; they only log) */
}

static void test_every_builtin_applies_from_every_other(void)
{
    for (int i = 0; i < UI_BUILTIN_THEME_COUNT; i++) {
        for (int j = 0; j < UI_BUILTIN_THEME_COUNT; j++) {
            reset();
            ui_theme_t a = builtin(UI_BUILTIN_THEMES[i].id), b = builtin(UI_BUILTIN_THEMES[j].id);
            ui_theme_core_apply(&a, &OPS);
            int before = s_repaints;
            bool changed = ui_theme_core_apply(&b, &OPS);
            CHECK_EQ_INT(changed, i != j);               /* the five built-ins all differ */
            CHECK_EQ_INT(s_repaints - before, i != j);
            CHECK_STR(ui_theme_current()->id, UI_BUILTIN_THEMES[j].id);
            for (int k = 0; k < UI_TK_COUNT; k++)
                CHECK_EQ_INT(ui_tk_rgb888((ui_token_t)k), UI_BUILTIN_THEMES[j].rgb888[k]);
        }
    }
    reset();
}

TT_SUITE(run_ui_theme_tests, 1000)
{
    RUN(test_default_is_graphite);
    RUN(test_out_of_range_reads);
    RUN(test_builtin_lookup);
    RUN(test_rgb565_expansion_matches_generated);
    RUN(test_apply_restyles_once_then_noop);
    RUN(test_one_token_or_switch_is_a_change);
    RUN(test_id_and_scheme_alone_are_not_a_change);
    RUN(test_sanitising);
    RUN(test_listeners_order_and_no_op);
    RUN(test_every_builtin_applies_from_every_other);
    ui_theme_core_reset();
}
