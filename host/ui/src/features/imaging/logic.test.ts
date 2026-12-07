import { describe, expect, it } from "vitest";
import { ServiceError } from "../../service/errors";
import inspectFx from "../../../../../docs/contracts/imaging/fixtures/ipc_imaging_inspect.json";
import addFx from "../../../../../docs/contracts/imaging/fixtures/ipc_imaging_add.json";
import {
  FRAME,
  addFailure,
  clampCrop,
  editTarget,
  initialCrop,
  panCrop,
  rotateLabel,
  scopeView,
  toSourceCrop,
  zoomCrop,
} from "./logic";
import type { InspectResult } from "./types";

const info = inspectFx.result as unknown as InspectResult;
const size = { w: info.preview.w, h: info.preview.h };

describe("the crop", () => {
  it("starts as the centred square, and in source pixels it is the contract's add example", () => {
    const c = initialCrop(size);
    expect(c).toEqual({ cx: 56, cy: 0, s: 336 });
    expect(toSourceCrop(c, info)).toEqual(addFx.params.crop);
  });

  it("drags the picture under the frame and never leaves the picture", () => {
    const c0 = initialCrop(size);
    const left = panCrop(c0, 40, 0, size); // the picture moves right: the square moves left
    expect(left.cx).toBeCloseTo(56 - 40 / (FRAME / 336));
    expect(panCrop(c0, 100000, 100000, size)).toEqual({ cx: 0, cy: 0, s: 336 });
    expect(panCrop(c0, -100000, -100000, size)).toEqual({ cx: 112, cy: 0, s: 336 });
  });

  it("zooms about a point of the frame, from the whole short side down to an eighth, and not past either", () => {
    const c0 = initialCrop(size);
    const z = zoomCrop(c0, 2, 0.5, 0.5, size);
    expect(z.s).toBe(168);
    expect(z.cx + z.s / 2).toBeCloseTo(c0.cx + c0.s / 2); // the centre stays
    expect(zoomCrop(c0, 0.1, 0.5, 0.5, size)).toEqual(c0); // out past the picture: clamped to the whole short side
    expect(zoomCrop(c0, 1000, 0.5, 0.5, size).s).toBe(336 / 8);
    // the point under the pointer stays under it
    const p = zoomCrop(c0, 2, 0, 0, size);
    expect(p.cx).toBeCloseTo(c0.cx);
    expect(p.cy).toBeCloseTo(c0.cy);
  });

  it("clamps any square into the picture", () => {
    expect(clampCrop({ cx: -5, cy: 999, s: 9999 }, size)).toEqual({ cx: 0, cy: 0, s: 336 });
    const r = clampCrop({ cx: 440, cy: 330, s: 100 }, size);
    expect(r.cx + r.s).toBeLessThanOrEqual(size.w);
    expect(r.cy + r.s).toBeLessThanOrEqual(size.h);
  });

  it("scales preview coordinates by w / preview.w and keeps the square inside the source", () => {
    expect(toSourceCrop({ cx: 0, cy: 0, s: 336 }, info)).toEqual({ x: 0, y: 0, size: 3024 });
    const edge = toSourceCrop({ cx: 112, cy: 0, s: 336 }, info);
    expect(edge.x + edge.size).toBeLessThanOrEqual(info.w);
    expect(toSourceCrop({ cx: 0, cy: 0, s: 0.001 }, info).size).toBe(1);
  });
});

describe("rotation words", () => {
  it("names the four options and reads other values in their unit", () => {
    expect([0, 600, 3600, 86400].map(rotateLabel)).toEqual(["Off", "Every 10 minutes", "Every hour", "Every day"]);
    expect([60, 7200, 172800, 90].map(rotateLabel)).toEqual(["Every minute", "Every 2 hours", "Every 2 days", "Every 90 s"]);
  });
});

describe("scope view and edit target (design/patterns/scope.md)", () => {
  it("names the four rows of the table", () => {
    expect(scopeView("global", "global")).toEqual({ differs: false, sameAsShared: false, overrides: false });
    expect(scopeView("global", "this_computer").differs).toBe(true);
    expect(scopeView("this_computer", "this_computer").overrides).toBe(true);
    expect(scopeView("this_computer", "global").sameAsShared).toBe(true);
  });

  it("sends scope for the first edit in the own view, slot for the shared view of an overridden setting, else nothing", () => {
    expect(editTarget("this_computer", "global", true)).toEqual({ scope: "this_computer" });
    expect(editTarget("global", "this_computer", true)).toEqual({ slot: "global" });
    expect(editTarget("global", "this_computer", false)).toEqual({});
    expect(editTarget("global", "global", true)).toEqual({});
    expect(editTarget("this_computer", "this_computer", true)).toEqual({});
  });
});

describe("add failures", () => {
  const rpc = (code: number, reason?: string) => ServiceError.rpc(code, "m", reason ? { key: "path", reason } : undefined);
  it("words each reason as the design does", () => {
    expect(addFailure(rpc(-32602, "unsupported"), "a.tiff")).toBe("Could not add “a.tiff”: it is not a PNG or JPEG picture");
    expect(addFailure(rpc(-32602, "too_large"), "a.png")).toBe("Could not add “a.png”: it is too large");
    expect(addFailure(rpc(-32602, "corrupt"), "a.png")).toBe("Could not add “a.png”: the file is damaged");
    expect(addFailure(rpc(-32602, "full"), "a.png")).toBe("Could not add “a.png”: a wallpaper list holds at most 64 pictures");
    expect(addFailure(rpc(-32004), "a.png")).toBe("Could not read “a.png”");
    expect(addFailure(rpc(-32602, "outside"), "a.png")).toBe("Could not add “a.png”: m");
  });
});
