/*
 * The Quick Actions grid (docs/contracts/deck/README.md "Grid geometry", design/components/keyboard/tile.md "Grid";
 * worked cases: docs/contracts/deck/fixtures/grid.json). Portable C (host-tested: test_host/test_deck_geom.c).
 */
#include "deck_internal.h"

void deck_axis(int n, deck_axis_t *out)
{
    if (n < 1) n = 1;
    if (n > 6) n = 6;
    int gap = n <= 4 ? UI_SIZE_TILE_GAP : UI_SPACE_2; /* 12, then 8 for 5 or 6 cells */
    int cell = (DECK_GRID_W - (n - 1) * gap) / n;
    int spare = DECK_GRID_W - (n * cell + (n - 1) * gap);
    out->gap = (int16_t)gap;
    out->cell = (int16_t)cell;
    out->offset = (int16_t)(DECK_GRID_X + (spare + 1) / 2); /* an odd spare pixel goes to the top-left */
}

int deck_glyph_side(int side) { return 2 * ((17 * side + 50) / 100); }

void deck_tile_box(int cols, int rows, int x, int y, int w, int h, deck_box_t *out)
{
    deck_axis_t ax, ay;
    deck_axis(cols, &ax);
    deck_axis(rows, &ay);
    if (w < 1) w = 1;
    if (h < 1) h = 1;
    out->body.x = (int16_t)(ax.offset + x * (ax.cell + ax.gap));
    out->body.y = (int16_t)(ay.offset + y * (ay.cell + ay.gap));
    out->body.w = (int16_t)(w * ax.cell + (w - 1) * ax.gap);
    out->body.h = (int16_t)(h * ay.cell + (h - 1) * ay.gap);
    int g = deck_glyph_side(ax.cell < ay.cell ? ax.cell : ay.cell); /* the shorter cell side decides */
    out->label = ax.cell >= 80 && ay.cell >= 80;
    int block = g + (out->label ? UI_SPACE_2 + UI_TYPE_LINE_MONO_S : 0); /* glyph, 8 px, the 20 px label */
    out->g = (int16_t)g;
    out->gx = (int16_t)(out->body.x + (out->body.w - g + 1) / 2);         /* odd spare pixel left */
    out->gy = (int16_t)(out->body.y + (out->body.h - block + 1) / 2);     /* ... and above */
    out->ly = out->label ? (int16_t)(out->gy + g + UI_SPACE_2) : 0;
    out->lh = out->label ? UI_TYPE_LINE_MONO_S : 0;
    out->lmax = out->label ? (int16_t)(ax.cell - 16) : 0;
}
