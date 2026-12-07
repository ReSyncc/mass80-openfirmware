// The keyboard's grid geometry (docs/contracts/deck/README.md "Grid geometry"; fixtures/grid.json) in screen
// coordinates (480 x 480), and the editor's scaled copy of it (device-preview.md: size / 480).

export const SCREEN = 480;
export const AREA = { x: 16, y: 16, w: 448, h: 448 } as const;
/** The preview is drawn at 408 px: scale 0.85. */
export const PREVIEW_SIZE = 408;
export const PREVIEW_SCALE = PREVIEW_SIZE / SCREEN;
/** A label shows when the cell is at least this many px on both axes. */
export const LABEL_MIN_CELL = 80;
const LABEL_H = 20;
const LABEL_GAP = 8;

export interface Axis {
  gap: number;
  cell: number;
  offset: number;
  starts: number[];
}

/** One axis with n cells (n 1 to 6). */
export function axis(n: number): Axis {
  const gap = n <= 4 ? 12 : 8;
  const cell = Math.floor((AREA.w - (n - 1) * gap) / n);
  const spare = AREA.w - (n * cell + (n - 1) * gap);
  const offset = AREA.x + Math.ceil(spare / 2);
  return { gap, cell, offset, starts: Array.from({ length: n }, (_, c) => offset + c * (cell + gap)) };
}

/** Glyph side: the nearest even integer to 0.34 x the shorter cell side. */
export const glyphSize = (side: number) => 2 * Math.floor((17 * side + 50) / 100);

export interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface TileGeometry {
  body: Rect;
  glyph: { x: number; y: number; size: number };
  /** Null when the cell is under 80 px on either axis. */
  label: { y: number; h: number; max_w: number } | null;
}

/** The body, glyph box and label line of a button at (x, y) spanning w x h cells on a cols x rows page. */
export function tileGeometry(cols: number, rows: number, x: number, y: number, w: number, h: number): TileGeometry {
  const ax = axis(cols);
  const ay = axis(rows);
  const body: Rect = {
    x: ax.starts[x]!,
    y: ay.starts[y]!,
    w: w * ax.cell + (w - 1) * ax.gap,
    h: h * ay.cell + (h - 1) * ay.gap,
  };
  const g = glyphSize(Math.min(ax.cell, ay.cell));
  const showLabel = ax.cell >= LABEL_MIN_CELL && ay.cell >= LABEL_MIN_CELL;
  const block = showLabel ? g + LABEL_GAP + LABEL_H : g;
  const glyphY = body.y + Math.ceil((body.h - block) / 2);
  return {
    body,
    glyph: { x: body.x + Math.ceil((body.w - g) / 2), y: glyphY, size: g },
    label: showLabel ? { y: glyphY + g + LABEL_GAP, h: LABEL_H, max_w: ax.cell - 16 } : null,
  };
}

/** Rounds to 0.01 (the editor's cell rectangles are exact to that). */
export const round2 = (n: number) => Math.round(n * 100) / 100;

export const scaleRect = (r: Rect, s = PREVIEW_SCALE): Rect => ({
  x: round2(r.x * s),
  y: round2(r.y * s),
  w: round2(r.w * s),
  h: round2(r.h * s),
});

/** The screen rectangle of one cell (c, r) of a cols x rows page. */
export function cellRect(cols: number, rows: number, c: number, r: number): Rect {
  const ax = axis(cols);
  const ay = axis(rows);
  return { x: ax.starts[c]!, y: ay.starts[r]!, w: ax.cell, h: ay.cell };
}
