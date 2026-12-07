/*
 * The grid geometry (docs/contracts/deck/README.md "Grid geometry"): every axis, glyph size and worked case of
 * fixtures/grid.json (body, glyph box and size, label line and width).
 */
#include "deck_fixtures.h"
#include "deck_internal.h"
#include "tiny_test.h"

static void test_axes(void)
{
    for (size_t i = 0; i < sizeof DECK_FIX_AXES / sizeof DECK_FIX_AXES[0]; i++) {
        const deck_fix_axis_t *e = &DECK_FIX_AXES[i];
        deck_axis_t a;
        deck_axis(e->n, &a);
        CHECK_EQ_INT(a.gap, e->gap);
        CHECK_EQ_INT(a.cell, e->cell);
        CHECK_EQ_INT(a.offset, e->offset);
    }
    static const int *const STARTS[] = {DECK_FIX_STARTS_1, DECK_FIX_STARTS_2, DECK_FIX_STARTS_3,
                                        DECK_FIX_STARTS_4, DECK_FIX_STARTS_5, DECK_FIX_STARTS_6};
    for (int n = 1; n <= 6; n++)
        for (int c = 0; c < n; c++) {
            deck_box_t b;
            deck_tile_box(n, n, c, c, 1, 1, &b);
            CHECK_EQ_INT(b.body.x, STARTS[n - 1][c]);
            CHECK_EQ_INT(b.body.y, STARTS[n - 1][c]);
        }
}

static void test_glyph_by_cell(void)
{
    for (int i = 0; i < DECK_FIX_N_GLYPH; i++) CHECK_EQ_INT(deck_glyph_side(DECK_FIX_GLYPH_BY_CELL[i][0]),
                                                            DECK_FIX_GLYPH_BY_CELL[i][1]);
}

static void test_worked_cases(void)
{
    for (int i = 0; i < DECK_FIX_N_GRID; i++) {
        const deck_fix_grid_t *e = &DECK_FIX_GRID[i];
        deck_box_t b;
        deck_tile_box(e->cols, e->rows, e->x, e->y, e->w, e->h, &b);
        CHECK_EQ_INT(b.body.x, e->bx);
        CHECK_EQ_INT(b.body.y, e->by);
        CHECK_EQ_INT(b.body.w, e->bw);
        CHECK_EQ_INT(b.body.h, e->bh);
        CHECK_EQ_INT(b.gx, e->gx);
        CHECK_EQ_INT(b.gy, e->gy);
        CHECK_EQ_INT(b.g, e->g);
        CHECK_EQ_INT(b.label, e->label);
        if (e->label) {
            CHECK_EQ_INT(b.ly, e->ly);
            CHECK_EQ_INT(b.lh, e->lh);
            CHECK_EQ_INT(b.lmax, e->lmax);
        }
    }
}

/* the design's tables (tile.md "Grid", quick-actions.md "Layout"): everything inside the 448 x 448 area */
static void test_inside_the_area(void)
{
    for (int c = 1; c <= 6; c++)
        for (int r = 1; r <= 6; r++) {
            deck_box_t b;
            deck_tile_box(c, r, c - 1, r - 1, 1, 1, &b);
            CHECK(b.body.x + b.body.w <= 464 && b.body.y + b.body.h <= 464);
            CHECK(b.body.w >= 68 && b.body.h >= 68);
            deck_tile_box(c, r, 0, 0, c, r, &b); /* a span over the whole page */
            CHECK(b.body.x >= 16 && b.body.x + b.body.w <= 464 && b.body.w >= 447);
        }
}

TT_SUITE(run_deck_geom_tests, 1000)
{
    RUN(test_axes);
    RUN(test_glyph_by_cell);
    RUN(test_worked_cases);
    RUN(test_inside_the_area);
}
