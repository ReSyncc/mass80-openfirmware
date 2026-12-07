import { describe, expect, it } from "vitest";
import { axis, cellRect, glyphSize, PREVIEW_SCALE, scaleRect, tileGeometry } from "./geometry";
import { fixture } from "./testing";

interface GridFixture {
  axes: Record<string, { gap: number; cell: number; offset: number; starts: number[] }>;
  glyph_by_cell: Record<string, number>;
  cases: {
    cols: number; rows: number; x: number; y: number; w: number; h: number;
    body: { x: number; y: number; w: number; h: number };
    glyph: { x: number; y: number; size: number };
    label: { y: number; h: number; max_w: number } | null;
  }[];
}
const grid = fixture<GridFixture>("grid");

describe("grid geometry (fixtures/grid.json)", () => {
  it("computes every axis", () => {
    for (const [n, want] of Object.entries(grid.axes)) expect(axis(Number(n))).toEqual(want);
  });

  it("derives the glyph size from the shorter cell side", () => {
    for (const [cell, g] of Object.entries(grid.glyph_by_cell)) expect(glyphSize(Number(cell))).toBe(g);
  });

  it("matches every worked case: body, glyph box, label line", () => {
    expect(grid.cases.length).toBeGreaterThan(10);
    for (const c of grid.cases) {
      const g = tileGeometry(c.cols, c.rows, c.x, c.y, c.w, c.h);
      expect(g.body, JSON.stringify(c)).toEqual(c.body);
      expect(g.glyph, JSON.stringify(c)).toEqual(c.glyph);
      expect(g.label, JSON.stringify(c)).toEqual(c.label);
    }
  });

  it("scales rectangles by 408 / 480 = 0.85, to 0.01 px", () => {
    expect(PREVIEW_SCALE).toBe(0.85);
    // 4 x 4: a cell is 87.55 px and cells start every 97.75 px from 13.6 (tile-grid-editor.md)
    expect(scaleRect(cellRect(4, 4, 0, 0))).toEqual({ x: 13.6, y: 13.6, w: 87.55, h: 87.55 });
    expect(scaleRect(cellRect(4, 4, 1, 0)).x).toBe(111.35);
  });
});
