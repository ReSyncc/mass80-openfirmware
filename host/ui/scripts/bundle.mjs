#!/usr/bin/env node
// Builds the release app bundle with the service it carries (docs/contracts/lifecycle/README.md "Packaging"):
//
//   node scripts/bundle.mjs [--target <triple> | --target universal-apple-darwin] [--firmware <release dir | image>]
//                           [--dry-run] [-- <tauri build args>]
//
// 1. `cargo build --release -p m80d -p m80ctl` in host/ (for the target triple; for universal-apple-darwin both
//    macOS architectures, joined with `lipo`), so the app's m80d is built from the same tree as the app;
// 2. copies them to src-tauri/binaries/<name>-<triple>[.exe] (git-ignored), the names Tauri's `externalBin` wants;
// 3. with --firmware (docs/contracts/fw-update/README.md "Where images come from", option (a)): copies the keyboard
//    firmware the app carries, `m80fw.bin` and its manifest `m80fw.bin.json`, to src-tauri/firmware/ (git-ignored).
//    The argument is a release folder of the firmware store (`releases/firmware/<version>/`, releases/README.md),
//    which holds both, or an image with `<image>.json` beside it (`tools/hw/preflight.sh --manifest`). The two must
//    agree (the manifest's `sha256` and `size` are the image's, `project` m80fw, an `hw` build), or nothing runs; the
//    service checks the rest whenever it uses the image;
// 4. runs `tauri build --config src-tauri/tauri.bundle.conf.json` (the release-only config that names the sidecars and
//    the NSIS hook), with --firmware also `--config src-tauri/tauri.firmware.conf.json` (the two resources, which the
//    bundle puts in Contents/Resources/firmware/ on macOS and <install dir>\firmware\ on Windows: where the service
//    looks, `FwEnv::real()`), so `tauri dev` and `cargo test` in src-tauri need no staged binaries or firmware.
//    Without --firmware the app carries no firmware ("This copy of the app carries no firmware.").
//
// --dry-run prints the steps and runs nothing but `rustc -vV` (to learn the host triple); with --firmware it also reads
// the image and its manifest to check them. Signing and notarisation are not decided (lifecycle open point 6): this
// script neither signs nor notarises anything. Node built-ins only.

import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { copyFileSync, existsSync, mkdirSync, readFileSync, statSync } from "node:fs";
import { dirname, isAbsolute, join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const UI = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const HOST = resolve(UI, "..");
const BINARIES = join(UI, "src-tauri", "binaries");
const BUNDLE_CONFIG = "src-tauri/tauri.bundle.conf.json";
const FIRMWARE = join(UI, "src-tauri", "firmware");
const FIRMWARE_CONFIG = "src-tauri/tauri.firmware.conf.json";
/** The bundled image's name, as the service looks for it (`m80d` `features/fw`, `BUNDLED_NAME`); its manifest is
 * `<name>.json`. */
const IMAGE = "m80fw.bin";
const SIDECARS = ["m80d", "m80ctl"];
const UNIVERSAL = "universal-apple-darwin";
const MAC_ARCHES = ["aarch64-apple-darwin", "x86_64-apple-darwin"];

function usage(msg) {
  if (msg) console.error(`bundle.mjs: ${msg}`);
  console.error(
    "usage: node scripts/bundle.mjs [--target <triple>] [--firmware <release dir | image>] [--dry-run] [-- <tauri build args>]",
  );
  process.exit(2);
}

function parseArgs(argv) {
  const opts = { target: null, firmware: null, dryRun: false, extra: [] };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === "--dry-run") opts.dryRun = true;
    else if (a === "--target") {
      opts.target = argv[++i];
      if (!opts.target) usage("--target needs a triple");
    } else if (a.startsWith("--target=")) opts.target = a.slice("--target=".length);
    else if (a === "--firmware") {
      opts.firmware = argv[++i];
      if (!opts.firmware) usage("--firmware needs a release folder or an image");
    } else if (a.startsWith("--firmware=")) opts.firmware = a.slice("--firmware=".length);
    else if (a === "--") {
      opts.extra = argv.slice(i + 1);
      break;
    } else if (a === "-h" || a === "--help") usage();
    else usage(`unknown option ${a}`);
  }
  return opts;
}

function hostTriple() {
  const r = spawnSync("rustc", ["-vV"], { encoding: "utf8" });
  if (r.status !== 0) {
    console.error("bundle.mjs: rustc -vV failed; is Rust installed?");
    process.exit(1);
  }
  const line = r.stdout.split("\n").find((l) => l.startsWith("host: "));
  if (!line) {
    console.error("bundle.mjs: rustc -vV printed no host triple");
    process.exit(1);
  }
  return line.slice("host: ".length).trim();
}

const exeSuffix = (triple) => (triple.includes("windows") ? ".exe" : "");

const sha256 = (bytes) => createHash("sha256").update(bytes).digest("hex");

/**
 * The firmware `--firmware` names: a release folder holding `m80fw.bin` and `m80fw.bin.json`, or an image with
 * `<image>.json` beside it. Throws unless the manifest describes the image: a JSON object with `v` 1, `project`
 * "m80fw", a `version`, an `hw` build (`<16 hex>-hw`), and the image's own `sha256` and `size`.
 * Returns {image, manifest, version, build, sha256, size}.
 */
export function firmwareFrom(arg) {
  const p = resolve(arg);
  const image = existsSync(p) && statSync(p).isDirectory() ? join(p, IMAGE) : p;
  const manifest = `${image}.json`;
  if (!existsSync(image) || !statSync(image).isFile()) throw new Error(`no firmware image at ${image}`);
  if (!existsSync(manifest)) {
    throw new Error(
      `no manifest beside the image (${manifest}): take a release folder (releases/firmware/<version>/) or make it with tools/hw/preflight.sh --manifest`,
    );
  }
  let m;
  try {
    m = JSON.parse(readFileSync(manifest, "utf8"));
  } catch (e) {
    throw new Error(`the manifest ${manifest} is not JSON: ${e.message}`, { cause: e });
  }
  if (typeof m !== "object" || m === null || Array.isArray(m)) throw new Error(`the manifest ${manifest} is not a JSON object`);
  const bytes = readFileSync(image);
  const digest = sha256(bytes);
  const wrong = [];
  if (m.v !== 1) wrong.push(`v ${JSON.stringify(m.v)}, not 1`);
  if (m.project !== "m80fw") wrong.push(`project ${JSON.stringify(m.project)}, not "m80fw"`);
  if (typeof m.version !== "string" || m.version === "") wrong.push("no version");
  if (typeof m.build !== "string" || !/^[0-9a-f]{16}-hw$/.test(m.build)) wrong.push(`build ${JSON.stringify(m.build)}, not an hw build`);
  if (m.sha256 !== digest) wrong.push(`sha256 ${JSON.stringify(m.sha256)}, the image's is ${digest}`);
  if (m.size !== bytes.length) wrong.push(`size ${JSON.stringify(m.size)}, the image's is ${bytes.length}`);
  if (wrong.length) throw new Error(`the manifest ${manifest} does not describe the image ${image}: ${wrong.join("; ")}`);
  return { image, manifest, version: m.version, build: m.build, sha256: digest, size: bytes.length };
}

/** The steps, in order: {kind: "run", cmd, args, cwd}, {kind: "copy", from, to, sha256?} or {kind: "mkdir", dir}.
 * `firmware`: what {@link firmwareFrom} returned, or null for an app that carries none. */
export function plan(target, host, extra = [], firmware = null) {
  const steps = [];
  const cargo = (triple) => ({
    kind: "run",
    cmd: "cargo",
    args: ["build", "--release", "-p", "m80d", "-p", "m80ctl", ...(triple === host ? [] : ["--target", triple])],
    cwd: HOST,
  });
  const built = (triple, name) =>
    join(HOST, "target", ...(triple === host ? [] : [triple]), "release", name + exeSuffix(triple));
  const staged = (name) => join(BINARIES, `${name}-${target}${exeSuffix(target)}`);
  steps.push({ kind: "mkdir", dir: BINARIES });
  if (target === UNIVERSAL) {
    for (const t of MAC_ARCHES) steps.push(cargo(t));
    for (const name of SIDECARS) {
      steps.push({
        kind: "run",
        cmd: "lipo",
        args: ["-create", "-output", staged(name), ...MAC_ARCHES.map((t) => built(t, name))],
        cwd: UI,
      });
    }
  } else {
    steps.push(cargo(target));
    for (const name of SIDECARS) steps.push({ kind: "copy", from: built(target, name), to: staged(name) });
  }
  if (firmware) {
    steps.push({ kind: "mkdir", dir: FIRMWARE });
    steps.push({ kind: "copy", from: firmware.image, to: join(FIRMWARE, IMAGE), sha256: firmware.sha256 });
    steps.push({ kind: "copy", from: firmware.manifest, to: join(FIRMWARE, `${IMAGE}.json`) });
  }
  const configs = ["--config", BUNDLE_CONFIG, ...(firmware ? ["--config", FIRMWARE_CONFIG] : [])];
  steps.push({
    kind: "run",
    cmd: "npm",
    args: ["run", "tauri", "--", "build", ...configs, ...(target === host ? [] : ["--target", target]), ...extra],
    cwd: UI,
  });
  return steps;
}

function show(step) {
  const rel = (p) => relative(process.cwd(), p) || ".";
  const arg = (a) => (isAbsolute(a) ? rel(a) : a);
  switch (step.kind) {
    case "run":
      return `+ (cd ${rel(step.cwd)}) ${step.cmd} ${step.args.map(arg).join(" ")}`;
    case "copy":
      return `+ copy ${rel(step.from)} -> ${rel(step.to)}`;
    case "mkdir":
      return `+ mkdir -p ${rel(step.dir)}`;
    default:
      throw new Error(`unknown step ${step.kind}`);
  }
}

function main() {
  const opts = parseArgs(process.argv.slice(2));
  const host = hostTriple();
  const target = opts.target ?? host;
  console.log(`bundle.mjs: host ${host}, target ${target}${opts.dryRun ? " (dry run)" : ""}`);
  let firmware = null;
  if (opts.firmware) {
    try {
      firmware = firmwareFrom(opts.firmware);
    } catch (e) {
      console.error(`bundle.mjs: --firmware: ${e.message}`);
      process.exit(1);
    }
    console.log(`bundle.mjs: firmware m80fw ${firmware.version} (${firmware.build}), ${firmware.size} bytes, sha256 ${firmware.sha256}`);
  } else {
    console.log("bundle.mjs: no --firmware: this app carries no keyboard firmware");
  }
  for (const step of plan(target, host, opts.extra, firmware)) {
    console.log(show(step));
    if (opts.dryRun) continue;
    if (step.kind === "mkdir") mkdirSync(step.dir, { recursive: true });
    else if (step.kind === "copy") {
      copyFileSync(step.from, step.to);
      // The staged image must be the checked one, byte for byte.
      if (step.sha256 && sha256(readFileSync(step.to)) !== step.sha256) {
        console.error(`bundle.mjs: the copy ${step.to} is not the checked image`);
        process.exit(1);
      }
    } else {
      const r = spawnSync(step.cmd, step.args, { cwd: step.cwd, stdio: "inherit", shell: process.platform === "win32" });
      if (r.status !== 0) {
        console.error(`bundle.mjs: ${step.cmd} failed (${r.status ?? r.signal})`);
        process.exit(1);
      }
    }
  }
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) main();
