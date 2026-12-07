import { createHash } from "node:crypto";
import { existsSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";

const root = resolve(__dirname, "..");
const sha = (p: string) => createHash("sha256").update(readFileSync(p)).digest("hex");

describe("bundled fonts", () => {
  const sums = readFileSync(resolve(root, "../../design/assets/fonts/SHA256SUMS"), "utf8")
    .trim()
    .split("\n")
    .map((l) => l.split(/\s+/) as [string, string]);

  it("lists three fonts and three licences", () => {
    expect(sums).toHaveLength(6);
  });

  it.each(sums)("copy of %s matches SHA256SUMS: %s", (hash, file) => {
    const copy = resolve(root, "src/assets/fonts", file);
    expect(existsSync(copy)).toBe(true);
    expect(sha(copy)).toBe(hash);
  });

  it("fonts.css declares each family as a variable, local, block-display face", () => {
    const css = readFileSync(resolve(root, "src/styles/fonts.css"), "utf8");
    for (const f of ["Geist", "Geist Mono", "Alexandria"]) expect(css).toContain(`font-family: "${f}"`);
    expect(css.match(/font-weight: 100 900;/g)).toHaveLength(3);
    expect(css.match(/font-display: block;/g)).toHaveLength(3);
    expect(css).not.toMatch(/https?:/);
    for (const m of css.matchAll(/url\("([^"]+)"\)/g)) expect(existsSync(resolve(root, "src/styles", m[1]!))).toBe(true);
  });

  it("bundles every licence as an app resource", () => {
    const conf = JSON.parse(readFileSync(resolve(root, "src-tauri/tauri.conf.json"), "utf8"));
    const res = conf.bundle.resources as Record<string, string>;
    for (const src of Object.keys(res)) expect(existsSync(resolve(root, "src-tauri", src))).toBe(true);
    expect(Object.values(res).filter((d) => d.endsWith("OFL.txt"))).toHaveLength(3);
  });
});

function pngSize(buf: Buffer): [number, number] {
  expect(buf.subarray(0, 8).toString("hex")).toBe("89504e470d0a1a0a");
  expect(buf.subarray(12, 16).toString()).toBe("IHDR");
  return [buf.readUInt32BE(16), buf.readUInt32BE(20)];
}

describe("app icons", () => {
  const dir = resolve(root, "src-tauri/icons");
  const conf = JSON.parse(readFileSync(resolve(root, "src-tauri/tauri.conf.json"), "utf8"));
  const icons = conf.bundle.icon as string[];

  it.each(icons)("%s exists and is valid", (rel) => {
    const p = resolve(root, "src-tauri", rel);
    expect(existsSync(p)).toBe(true);
    const buf = readFileSync(p);
    const m = /(\d+)x(\d+)(@2x)?\.png$/.exec(rel);
    if (m) {
      const scale = m[3] ? 2 : 1;
      expect(pngSize(buf)).toEqual([Number(m[1]) * scale, Number(m[2]) * scale]);
    } else if (rel.endsWith(".ico")) {
      expect(buf.readUInt16LE(0)).toBe(0);
      expect(buf.readUInt16LE(2)).toBe(1);
      const n = buf.readUInt16LE(4);
      const sizes: number[] = [];
      for (let i = 0; i < n; i++) {
        const e = 6 + 16 * i;
        const w = buf[e]! || 256;
        const off = buf.readUInt32LE(e + 12);
        const len = buf.readUInt32LE(e + 8);
        expect(pngSize(buf.subarray(off, off + len))).toEqual([w, w]);
        sizes.push(w);
      }
      expect(sizes).toEqual(expect.arrayContaining([16, 32, 48, 256]));
    } else if (rel.endsWith(".icns")) {
      expect(buf.subarray(0, 4).toString()).toBe("icns");
      expect(buf.readUInt32BE(4)).toBe(buf.length);
    }
  });

  it("icon.png is 512 and the Square/Store logos match their names", () => {
    expect(pngSize(readFileSync(resolve(dir, "icon.png")))).toEqual([512, 512]);
    expect(pngSize(readFileSync(resolve(dir, "StoreLogo.png")))).toEqual([50, 50]);
    for (const s of [30, 44, 71, 89, 107, 142, 150, 284, 310])
      expect(pngSize(readFileSync(resolve(dir, `Square${s}x${s}Logo.png`)))).toEqual([s, s]);
  });
});
