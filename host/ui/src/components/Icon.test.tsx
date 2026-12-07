import { render } from "@testing-library/react";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";
import { GLYPHS } from "../assets/icons/glyphs";
import { Icon } from "./Icon";

const design = resolve(__dirname, "../../../../design/assets/icons");

describe("vendored Lucide glyphs", () => {
  it("are exactly the design's generated lucide-icons.js", () => {
    const src = readFileSync(resolve(design, "lucide-icons.js"), "utf8");
    const body = /const ICONS = \{([\s\S]*?)\n\};/.exec(src)![1]!;
    const expected = Object.fromEntries([...body.matchAll(/^\s+(\w+): '(.*)', \/\/ \S+$/gm)].map((m) => [m[1], m[2]]));
    expect(Object.keys(expected).length).toBeGreaterThan(60);
    expect(GLYPHS).toEqual(expected);
  });

  it("ship with Lucide's licence, and the app's notices list it", () => {
    const licence = readFileSync(resolve(__dirname, "../assets/icons/LICENSE"), "utf8");
    expect(licence).toBe(readFileSync(resolve(design, "lucide/LICENSE"), "utf8"));
    expect(readFileSync(resolve(__dirname, "../../THIRD-PARTY-NOTICES.md"), "utf8")).toContain("Lucide");
  });

  it("render as decorative 24 x 24 stroked currentColor svg", () => {
    const { container } = render(<Icon name="home" size={20} />);
    const svg = container.querySelector("svg")!;
    expect(svg).toHaveAttribute("viewBox", "0 0 24 24");
    expect(svg).toHaveAttribute("width", "20");
    expect(svg).toHaveAttribute("aria-hidden", "true");
    expect(svg).toHaveAttribute("stroke", "currentColor");
    expect(svg.querySelectorAll("path").length).toBeGreaterThan(0);
  });

  it("throws for an unknown name", () => {
    expect(() => render(<Icon name="nope" />)).toThrow(/nope/);
  });
});
