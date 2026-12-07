/* The type roles' portable half (ui_type_core.c): the role table against the generated type scale (ui_tokens.h,
 * from design/tokens/core.json), and the role -> font asset mapping of the typeface switch -- mono and numeral roles
 * are never substituted, fixed surfaces always get Geist. The LVGL half (role fonts, styles, the swap inside the
 * theme's repaint) is covered by the emulator (tests/test_m80fw_type.py). */
#include "tiny_test.h"
#include "ui_theme.h"
#include "ui_type.h"

static void test_role_table_is_the_type_scale(void)
{
    static const struct { ui_type_t role; const char *name; int size, line, tracking; bool words; } WANT[] = {
        {UI_TYPE_TEXT_S, "text-s", UI_TYPE_SIZE_TEXT_S, UI_TYPE_LINE_TEXT_S, UI_TYPE_TRACKING_TEXT_S, true},
        {UI_TYPE_TEXT_M, "text-m", UI_TYPE_SIZE_TEXT_M, UI_TYPE_LINE_TEXT_M, UI_TYPE_TRACKING_TEXT_M, true},
        {UI_TYPE_MONO_S, "mono-s", UI_TYPE_SIZE_MONO_S, UI_TYPE_LINE_MONO_S, UI_TYPE_TRACKING_MONO_S, false},
        {UI_TYPE_MONO_M, "mono-m", UI_TYPE_SIZE_MONO_M, UI_TYPE_LINE_MONO_M, UI_TYPE_TRACKING_MONO_M, false},
        {UI_TYPE_NUM_M, "num-m", UI_TYPE_SIZE_NUM_M, UI_TYPE_LINE_NUM_M, UI_TYPE_TRACKING_NUM_M, false},
        {UI_TYPE_NUM_L, "num-l", UI_TYPE_SIZE_NUM_L, UI_TYPE_LINE_NUM_L, UI_TYPE_TRACKING_NUM_L, false},
        {UI_TYPE_CLOCK_L, "clock-l", UI_TYPE_SIZE_CLOCK_L, UI_TYPE_LINE_CLOCK_L, UI_TYPE_TRACKING_CLOCK_L, true},
        {UI_TYPE_CLOCK_S, "clock-s", UI_TYPE_SIZE_CLOCK_S, UI_TYPE_LINE_CLOCK_S, UI_TYPE_TRACKING_CLOCK_S, true},
    };
    CHECK_EQ_INT(sizeof WANT / sizeof WANT[0], UI_TYPE_COUNT);
    for (size_t i = 0; i < UI_TYPE_COUNT; i++) {
        const ui_type_info_t *t = ui_type_info(WANT[i].role);
        CHECK_STR(t->name, WANT[i].name);
        CHECK_EQ_INT(t->size, WANT[i].size);
        CHECK_EQ_INT(t->line, WANT[i].line);
        CHECK_EQ_INT(t->tracking, WANT[i].tracking);
        CHECK_EQ_INT(t->words, WANT[i].words);
        CHECK(t->size >= UI_SIZE_TEXT_MIN);                      /* 14 px is the floor */
        CHECK(t->line >= t->size);
    }
    /* the values themselves (type.md), so a regenerated ui_tokens.h that changes the scale is noticed here */
    CHECK_EQ_INT(ui_type_info(UI_TYPE_MONO_S)->tracking, 1);
    CHECK_EQ_INT(ui_type_info(UI_TYPE_CLOCK_L)->tracking, -6);
    CHECK_EQ_INT(ui_type_info(UI_TYPE_CLOCK_S)->line, 78);
    /* out of range: text-m */
    CHECK(ui_type_info((ui_type_t)UI_TYPE_COUNT) == ui_type_info(UI_TYPE_TEXT_M));
    CHECK(ui_type_info((ui_type_t)-1) == ui_type_info(UI_TYPE_TEXT_M));
}

static void test_typeface_substitutes_word_roles_only(void)
{
    for (int r = 0; r < UI_TYPE_COUNT; r++) {
        ui_font_asset_t g = ui_type_asset((ui_type_t)r, UI_TYPEFACE_GEIST);
        ui_font_asset_t a = ui_type_asset((ui_type_t)r, UI_TYPEFACE_ALEXANDRIA);
        const char *gn = ui_font_asset_name(g), *an = ui_font_asset_name(a);
        if (ui_type_info((ui_type_t)r)->words) {
            CHECK(g != a);
            CHECK(strncmp(gn, "geist ", 6) == 0);
            CHECK(strncmp(an, "alexandria ", 11) == 0);
        } else {
            CHECK_EQ_INT(g, a);                                  /* Geist Mono in every theme */
            CHECK(strncmp(gn, "geistmono ", 10) == 0);
        }
        /* the asset is the role's own: "<face> <role>" */
        CHECK_STR(strchr(gn, ' ') + 1, ui_type_info((ui_type_t)r)->name);
        CHECK_STR(strchr(an, ' ') + 1, ui_type_info((ui_type_t)r)->name);
        /* fixed surfaces: geist, whatever the typeface */
        CHECK_EQ_INT(ui_type_fixed_asset((ui_type_t)r), g);
        /* an unknown typeface reads as geist */
        CHECK_EQ_INT(ui_type_asset((ui_type_t)r, UI_TYPEFACE_COUNT), g);
        CHECK_EQ_INT(ui_type_asset((ui_type_t)r, 255), g);
    }
    CHECK_EQ_INT(ui_type_asset(UI_TYPE_CLOCK_L, UI_TYPEFACE_ALEXANDRIA), UI_FONT_ALEXANDRIA_CLOCK_L);
    CHECK_EQ_INT(ui_type_asset(UI_TYPE_NUM_L, UI_TYPEFACE_ALEXANDRIA), UI_FONT_GEISTMONO_NUM_L);
    CHECK_EQ_INT(ui_type_asset((ui_type_t)UI_TYPE_COUNT, UI_TYPEFACE_GEIST), UI_FONT_GEIST_TEXT_M);
}

static void test_every_asset_is_used_once(void)
{
    int uses[UI_FONT_COUNT] = {0};
    for (int tf = 0; tf < UI_TYPEFACE_COUNT; tf++)
        for (int r = 0; r < UI_TYPE_COUNT; r++) uses[ui_type_asset((ui_type_t)r, (uint8_t)tf)]++;
    for (int a = 0; a < UI_FONT_COUNT; a++) {
        CHECK(uses[a] >= 1);                                     /* nothing compiled in for nothing */
        CHECK(ui_font_asset_name((ui_font_asset_t)a)[0] != '\0');
        for (int b = 0; b < a; b++)                              /* names are unique */
            CHECK(strcmp(ui_font_asset_name((ui_font_asset_t)a), ui_font_asset_name((ui_font_asset_t)b)) != 0);
    }
    CHECK_EQ_INT(UI_FONT_COUNT, 12);                             /* 8 + 4 (design/foundations/type.md) */
    CHECK_STR(ui_font_asset_name((ui_font_asset_t)UI_FONT_COUNT), "");
}

static void test_alexandria_is_renderable(void)
{
    /* request 9 done: a theme asking for alexandria gets it (and an unknown typeface value gets geist) */
    CHECK_EQ_INT(UI_THEME_HAVE_ALEXANDRIA, 1);
    CHECK_EQ_INT(ui_theme_switch_in_effect(UI_SWITCH_TYPEFACE, UI_TYPEFACE_ALEXANDRIA), UI_TYPEFACE_ALEXANDRIA);
    CHECK_EQ_INT(ui_theme_switch_in_effect(UI_SWITCH_TYPEFACE, UI_TYPEFACE_COUNT), UI_TYPEFACE_GEIST);
}

TT_SUITE(run_ui_type_tests, 1000)
{
    RUN(test_role_table_is_the_type_scale);
    RUN(test_typeface_substitutes_word_roles_only);
    RUN(test_every_asset_is_used_once);
    RUN(test_alexandria_is_renderable);
}
