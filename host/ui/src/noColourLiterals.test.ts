import { readdirSync, readFileSync } from "node:fs";
import { join, relative } from "node:path";
import { describe, expect, it } from "vitest";

// One palette: "No colour literal in src/** outside tokens.css". Every colour in the app is a `var(--m80-*)`
// reference (the generated tokens.css defines the built-in default; the runtime theme applier replaces the
// variables). This is the app-wide form of the theme feature's own check (docs/contracts/theme/README.md).
const SRC = join(process.cwd(), "src");
const ROOT = process.cwd();

function walk(dir: string): string[] {
  return readdirSync(dir, { withFileTypes: true }).flatMap((e) => {
    const p = join(dir, e.name);
    return e.isDirectory() ? walk(p) : [p];
  });
}

/** Source of the app: CSS, module CSS, TS and TSX; not tests, not the generated tokens.css. */
const files = [...walk(SRC), join(ROOT, "index.html")]
  .filter((p) => /\.(css|ts|tsx|html)$/.test(p))
  .filter((p) => !/\.test\.tsx?$/.test(p) && !p.endsWith(join("styles", "tokens.css")))
  .map((p) => [relative(ROOT, p), readFileSync(p, "utf8")] as const);

const NAMED = [
  "aliceblue", "antiquewhite", "aqua", "aquamarine", "azure", "beige", "bisque", "black", "blanchedalmond", "blue",
  "blueviolet", "brown", "burlywood", "cadetblue", "chartreuse", "chocolate", "coral", "cornflowerblue", "cornsilk",
  "crimson", "cyan", "darkblue", "darkcyan", "darkgoldenrod", "darkgray", "darkgreen", "darkgrey", "darkkhaki",
  "darkmagenta", "darkolivegreen", "darkorange", "darkorchid", "darkred", "darksalmon", "darkseagreen", "darkslateblue",
  "darkslategray", "darkslategrey", "darkturquoise", "darkviolet", "deeppink", "deepskyblue", "dimgray", "dimgrey",
  "dodgerblue", "firebrick", "floralwhite", "forestgreen", "fuchsia", "gainsboro", "ghostwhite", "gold", "goldenrod",
  "gray", "green", "greenyellow", "grey", "honeydew", "hotpink", "indianred", "indigo", "ivory", "khaki", "lavender",
  "lavenderblush", "lawngreen", "lemonchiffon", "lightblue", "lightcoral", "lightcyan", "lightgoldenrodyellow",
  "lightgray", "lightgreen", "lightgrey", "lightpink", "lightsalmon", "lightseagreen", "lightskyblue", "lightslategray",
  "lightslategrey", "lightsteelblue", "lightyellow", "lime", "limegreen", "linen", "magenta", "maroon",
  "mediumaquamarine", "mediumblue", "mediumorchid", "mediumpurple", "mediumseagreen", "mediumslateblue",
  "mediumspringgreen", "mediumturquoise", "mediumvioletred", "midnightblue", "mintcream", "mistyrose", "moccasin",
  "navajowhite", "navy", "oldlace", "olive", "olivedrab", "orange", "orangered", "orchid", "palegoldenrod", "palegreen",
  "paleturquoise", "palevioletred", "papayawhip", "peachpuff", "peru", "pink", "plum", "powderblue", "purple",
  "rebeccapurple", "red", "rosybrown", "royalblue", "saddlebrown", "salmon", "sandybrown", "seagreen", "seashell",
  "sienna", "silver", "skyblue", "slateblue", "slategray", "slategrey", "snow", "springgreen", "steelblue", "tan",
  "teal", "thistle", "tomato", "turquoise", "violet", "wheat", "white", "whitesmoke", "yellow", "yellowgreen",
  "canvas", "canvastext", "buttonface", "buttontext", "field", "fieldtext", "highlight", "linktext", "graytext",
];
const NAME = NAMED.join("|");
const COLOUR_PROPS = "(?:[a-z-]*color|background|border(?:-[a-z]+)*|outline|fill|stroke|box-shadow|text-shadow|caret-color|accent-color)";

const LITERALS: [string, RegExp][] = [
  ["hex colour", /#[0-9a-fA-F]{3,8}\b/],
  ["rgb()/rgba()", /\brgba?\s*\(/],
  ["hsl()/hsla()", /\bhsla?\s*\(/],
  ["oklch()/oklab()/lab()/lch()/hwb()", /\b(?:oklch|oklab|lab|lch|hwb)\s*\(/],
  ["light-dark()", /\blight-dark\s*\(/],
  ["device-independent colour()", /(?<![-\w])color\(\s*(?:srgb|display-p3|xyz|rec2020)/],
  // a named colour as (part of) a CSS declaration value
  ["named colour in CSS", new RegExp(`(?:^|[;{\\s])${COLOUR_PROPS}\\s*:[^;{}]*?(?<![-\\w])(?:${NAME})(?![-\\w(])[^;{}]*[;}]`, "im")],
  // a named colour as a string in a style object or a presentation attribute
  ["named colour in TSX", new RegExp(`\\b${COLOUR_PROPS.replace(/\[a-z-\]\*color/, "[a-zA-Z]*[cC]olor")}\\s*[:=]\\s*\\{?\\s*["'](?:${NAME})["']`)],
];

/** Strip comments, so prose such as "the colour red" in a comment is not read as a value. */
const code = (text: string) => text.replace(/\/\*[\s\S]*?\*\//g, "").replace(/^\s*\/\/.*$/gm, "").replace(/<!--[\s\S]*?-->/g, "");

describe("no colour literal in the app", () => {
  it("scans the app's source, CSS and index.html", () => {
    const names = files.map(([n]) => n);
    expect(names.filter((n) => n.endsWith(".css")).length).toBeGreaterThanOrEqual(10);
    expect(names.filter((n) => n.endsWith(".tsx")).length).toBeGreaterThanOrEqual(20);
    expect(names).toContain("src/styles/global.css");
    expect(names).toContain("src/components/Sidebar.module.css");
    expect(names).not.toContain("src/styles/tokens.css");
  });

  it.each(files)("%s", (_name, text) => {
    for (const [what, re] of LITERALS) expect(code(text).match(re), what).toBeNull();
  });

  it("the check itself recognises literals", () => {
    const bad = [
      "a { color: #fff; }",
      "a { background: rgb(0 0 0 / .4); }",
      "a { border: 1px solid red; }",
      "a { box-shadow: 0 0 4px black; }",
      "a { color: hsl(10 20% 30%); }",
      'const s = { color: "white" };',
      '<path fill="teal" />',
    ];
    for (const text of bad) expect(LITERALS.some(([, re]) => re.test(code(text))), text).toBe(true);
    const good = [
      "a { color: var(--m80-text); border: 1px solid var(--m80-line); background: transparent; }",
      "a { font-family: var(--m80-font-mono); text-decoration: underline; }",
      "const nav = { hue: \"pink\", icon: \"home\" };",
      "a { content: \"red\"; }",
    ];
    for (const text of good) expect(LITERALS.some(([, re]) => re.test(code(text))), text).toBe(false);
  });
});
