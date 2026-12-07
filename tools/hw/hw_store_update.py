#!/usr/bin/env python3
"""hw_store_update.py (scripts/update.sh [VERSION] [--list]): install a released m80fw from the repository's release
store (releases/firmware/<version>/) on the keyboard. The one command the owner runs; no build folder, no
preparation.

  1. Which version: no argument -> the store's list, newest first (semantic order); Enter takes the newest, or type
     another from the list. VERSION -> that one. --list -> print the list and exit.
  2. The image is accepted by its manifest (hw_store.accept: SHA-256 and size, the app descriptor against the
     manifest, hw profile and not the test build, and every preflight check that needs no build directory). Anything
     wrong: refused before anything else, the keyboard untouched.
  3. The checks of tools/hw/update.sh (backup, one keyboard, no stock firmware, no other m80d), then the service tools:
     if m80d / m80ctl release binaries are missing or older than the host sources, `cargo build --release -p m80d -p
     m80ctl` in host/ (first time: a few minutes).
  4. What is installed (over the link), what will be installed; an older version needs one extra "y" (settings may
     return to their defaults); then one confirmation.
  5. From there exactly tools/hw/update.sh's path (hw_update.Updater, this class's parent): flash mode or the catch,
     info, flash-app.sh's guards (identity against the backup, app slot only, the full SHA-256, read-back), restart,
     version and build checked over the link.

Exit codes as update.sh: 0 updated (or already installed), 1 STOP (or NOT CONFIRMED YET: written and checked, the
keyboard not back within the replug wait), 2 refused before anything changed, 4 not flashed.
Test hooks: M80_UPDATE_HOME, M80_SESSION_DIR (as update.sh). Written and tested against fakes first; run on one keyboard only, the owner's (m80fw 0.2.0 to 0.4.0).
"""
import argparse
import os
import shutil
import subprocess
import sys
import threading
import time

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.normpath(os.path.join(HERE, "..", ".."))
sys.path.insert(0, HERE)
import hw_fwlog as FW  # noqa: E402
import hw_store as S  # noqa: E402
import hw_update as UP  # noqa: E402
from hw_report import render  # noqa: E402
from hw_update import EXIT_NOT_FLASHED, EXIT_REFUSED, EXIT_STOP, EXIT_UPDATED, Stop  # noqa: E402

CMD = "scripts/update.sh"
SEND_LOG = "keep the log folder (the Log: line below)"
BUILD_CMD = ["build", "--release", "-p", "m80d", "-p", "m80ctl"]     # cargo, in host/ (plus --target-dir host/target)
# never let the environment move the output away from host/target/release, where the session looks for it
CARGO_ENV_DROP = ("CARGO_TARGET_DIR", "CARGO_BUILD_TARGET", "CARGO_BUILD_TARGET_DIR")
TOOLS = ("m80d", "m80ctl")
STAMP = ".m80-update-built"           # in host/target/release: when scripts/update.sh last built the tools
# What m80d / m80ctl are built from (newer than the binaries -> rebuild): the workspace files, every crate, and the
# design tokens m80d includes (host/crates/m80d/src/features/theme).
TOOL_SOURCES = (("host", "Cargo.toml"), ("host", "Cargo.lock"), ("host", "crates"), ("design", "tokens"))
SKIP_DIRS = ("target", "tests", "benches", "examples", "node_modules")


def newest_source(repo):
    """(mtime, path) of the newest file m80d / m80ctl are built from; (0, None) if there is none."""
    best = (0.0, None)
    for parts in TOOL_SOURCES:
        top = os.path.join(repo, *parts)
        if os.path.isfile(top):
            best = max(best, (os.path.getmtime(top), top))
            continue
        for d, dirs, files in os.walk(top):
            dirs[:] = [x for x in dirs if x not in SKIP_DIRS and not x.startswith(".")]
            for f in files:
                p = os.path.join(d, f)
                try:
                    best = max(best, (os.path.getmtime(p), p))
                except OSError:
                    pass
    return best


def tools_state(repo):
    """("ok" | "missing" | "stale", detail) for host/target/release/m80d and m80ctl."""
    rel = os.path.join(repo, "host", "target", "release")
    bins = [os.path.join(rel, n) for n in TOOLS]
    missing = [os.path.basename(b) for b in bins if not (os.path.isfile(b) and os.access(b, os.X_OK))]
    if missing:
        return "missing", "not built: %s" % ", ".join(missing)
    built = min(os.path.getmtime(b) for b in bins)
    try:
        built = max(built, os.path.getmtime(os.path.join(rel, STAMP)))
    except OSError:
        pass
    t, path = newest_source(repo)
    if t > built + 1:
        return "stale", "%s is newer than the binaries" % os.path.relpath(path, repo)
    return "ok", ""


class StoreHost(UP.Host):
    """update.sh's Host, plus the store and the service tools' build."""

    def store(self):
        return os.path.join(self.repo, S.STORE)

    def host_proto(self):
        return S.host_proto(self.repo)

    def release_bins(self):
        return [os.path.join(self.repo, "host", "target", "release", n) for n in TOOLS]

    def service_tools(self):
        if self.env.get("M80D") and self.env.get("M80CTL"):
            return "ok", "M80D / M80CTL given"
        state, why = tools_state(self.repo)
        if state == "ok":
            self.env["M80D"], self.env["M80CTL"] = self.release_bins()     # exactly these, never a debug build
        return state, why

    def cargo(self):
        found = shutil.which("cargo", path=self.env.get("PATH"))
        home = os.path.expanduser("~/.cargo/bin/cargo")
        return found or (home if os.path.isfile(home) and os.access(home, os.X_OK) else None)

    def build_service_tools(self, cargo, log_path):
        """`cargo build --release -p m80d -p m80ctl --target-dir host/target` in host/, without the environment's
        CARGO_TARGET_DIR / CARGO_BUILD_TARGET(_DIR), its output to log_path. Returns the exit code."""
        target = os.path.join(self.repo, "host", "target")
        cmd = [cargo] + BUILD_CMD + ["--target-dir", target]
        env = {k: v for k, v in self.env.items() if k not in CARGO_ENV_DROP}
        with open(log_path, "ab") as f:
            f.write(("+ (cd host && %s)\n" % " ".join(cmd)).encode())
            f.flush()
            p = subprocess.run(cmd, cwd=os.path.join(self.repo, "host"), env=env,
                               stdin=subprocess.DEVNULL, stdout=f, stderr=subprocess.STDOUT)
            if p.returncode == 0:
                try:
                    with open(os.path.join(target, "release", STAMP), "w") as s:
                        s.write("%s\n" % time.strftime("%Y-%m-%d %H:%M:%S"))
                except OSError as e:          # only means the next run may build once more
                    f.write(("(could not write the stamp %s: %s)\n" % (STAMP, e)).encode())
        return p.returncode


def show_store(rels, out, store_label=S.STORE):
    if not rels:
        out("No firmware in %s." % store_label)
        return
    out("Firmware you can install (%s):" % store_label)
    newest = proposed(rels)
    for r in rels:
        if r.problem:
            out("  %-8s cannot be installed: %s" % (r.version, r.problem))
        else:
            out("  %-8s build %s%s" % (r.version, r.build, "   (newest)" if r is newest else ""))


def proposed(rels):
    """The newest release that can be read; the newest at all if none can."""
    return next((r for r in rels if not r.problem), rels[0] if rels else None)


class StoreUpdater(UP.Updater):
    CMD = CMD
    GUIDED = SEND_LOG
    FIRST = "docs/FIRST-FLASH.md (the first flash)"
    W = dict(UP.Updater.W, **{
        "title": "m80fw update (scripts/update.sh; run on one keyboard only)",
        "checks_ok": "Checked: the firmware file, your backup, the service tools.",
        "connecting": "Looking for the keyboard (up to 30 s)...",
        "dl_present": "The keyboard is already waiting to be written.",
        "dl_command": "Putting the keyboard into flash mode. Nothing to do: keep it plugged in...",
        "dl_port": "The keyboard is ready to be written.",
        "dl_no_console": "Flash mode did not come within {s} s. Doing it by hand instead:",
        "dl_cmd_failed": "The keyboard did not take the command. Doing it by hand instead:",
        "dl_catch": "The keyboard cannot go into flash mode by itself ({why}). Doing it by hand:",
        "catch_try": "Unplug the keyboard when it says so, then plug it back in (try {n}).",
        "catch_again": "That did not work this time ({what}). Try again? [Y/n] ",
        "writing": "Checking the keyboard, then writing m80fw {ver}. Do not unplug the keyboard...",
        "no_app": "The keyboard has no working firmware (most likely an earlier write did not finish). "
                  "Writing it again.",
        "written": "  Written and checked ({s} s).",
        "restarting": "Restarting the keyboard...",
        "still_flash": "m80fw {ver} is written and checked, but the keyboard stayed in flash mode and cannot leave it "
                       "by itself. Unplug it, wait 5 seconds, plug it back in.",
        "replug": "The keyboard did not come back by itself. m80fw {ver} is written and checked. Unplug it, wait 5 "
                  "seconds, plug it back in.",
        "replug_wait": "Waiting for it to come back (up to {min} minutes)...",
        "back": "  The keyboard is back. Connecting...",
        "console_stays": "  It came back in flash mode or safe mode (look at its screen). Unplug it once more, wait 5 "
                         "seconds, plug it back in.",
        "not_back_head": "NOT CONFIRMED YET",
        "not_back": "m80fw {ver} is written and checked, but the keyboard did not come back within {min} minutes",
        "no_link_step": "unplug the keyboard, wait 5 seconds, plug it back in, then run {cmd} again to confirm it: it "
                        "should say UP TO DATE (press Enter when it asks whether to write it again). If the screen "
                        "stays dark, " + SEND_LOG,
    })

    CTRL_C = ("if it said writing, run {cmd} again now (the keyboard can always be written again); otherwise "
              "nothing was changed.")

    def __init__(self, host, version=None, home=None, out=print):
        super().__init__(host, None, home, out)
        self.version_arg = version
        self.rels = []

    # -- 1-2. which version, and its image accepted by its manifest --------------------------------------------------

    def choose(self):
        rels = self.rels = S.list_store(self.host.store())
        here = ", ".join(r.version for r in rels)
        if not rels:
            raise Stop("there is no firmware in %s" % S.STORE, "update the repository (git pull), then run %s again"
                       % CMD, EXIT_REFUSED)
        if self.version_arg:
            rel = S.find(rels, self.version_arg)
            if rel is None:
                raise Stop("m80fw %s is not in %s (there: %s)" % (S.normalize(self.version_arg), S.STORE, here),
                           "run %s again with one of those, or with no version to choose from the list" % CMD,
                           EXIT_REFUSED)
            return rel
        show_store(rels, self.say)
        newest = proposed(rels)
        for _ in range(3):
            ans = self.host.ask("Version to install (press Enter for %s): " % newest.version)
            if not ans:
                return newest
            rel = S.find(rels, ans)
            if rel is not None:
                return rel
            self.say("  %s is not in the list (%s)." % (ans, here))
        raise Stop("no version from the list was chosen", "run %s again and pick one from the list" % CMD,
                   EXIT_REFUSED)

    def check_image(self):
        rel = self.choose()
        self.CMD = "%s %s" % (CMD, rel.version)       # a re-run must install the same version, not the newest
        self.log("chosen: %s (%s)" % (rel.version, rel.dir))
        try:
            img = S.accept_release(rel, self.host.host_proto())
        except S.Refused as e:
            render("the image of m80fw %s (%s)" % (rel.version, rel.dir), e.verdicts, self.log)
            raise Stop("m80fw %s cannot be installed: %s" % (rel.version, e.what),
                       "nothing was touched. Choose another version, or %s" % SEND_LOG, EXIT_REFUSED)
        self.log("accepted by its manifest: %s sha256 %s build %s" % (img["path"], img["sha"], img["build"]))
        return img

    # -- 3. the checks, the quick refusals first, then the service tools (which may take minutes) ----------------------

    def checks(self):
        img = self.check_image()
        self.check_backup()
        self.check_modules()
        self.check_keyboard()
        self.check_service()
        if self.check_tools():               # a build took minutes: what it checked before may have changed
            self.check_keyboard()
            self.check_service()
        self.say(self.w("checks_ok"))
        return img

    def check_modules(self):
        """esptool and pyserial, before anything enumerates USB (which needs pyserial) and before a long build."""
        mods = [m for m in self.host.bins_missing() if m.startswith("python module")]
        if mods:
            raise Stop("not found: %s" % ", ".join(mods), "put them into the repository's .venv (uv pip install "
                       "--python .venv/bin/python esptool pyserial), then run %s again" % self.CMD, EXIT_REFUSED)

    def check_tools(self):
        """m80d / m80ctl, built first when missing or old. True when a build ran."""
        built = False
        state, why = self.host.service_tools()
        if state != "ok":
            self.log("service tools: %s (%s)" % (state, why))
            cargo = self.host.cargo()
            if not cargo:
                raise Stop("the service tools (m80d, m80ctl) are %s, and Rust's cargo is not installed to build them"
                           % ("not built" if state == "missing" else "out of date"),
                           "install Rust (https://rustup.rs), then run %s again" % self.CMD, EXIT_REFUSED)
            self.say("Building the service tools (first time: a few minutes)...")
            log_path = os.path.join(self.dir, "cargo-build.log")
            t0 = time.monotonic()
            done = threading.Event()
            if self.host.tty():
                def ticker():
                    while not done.wait(5.0):
                        sys.stdout.write("\r  building ... %d s " % (time.monotonic() - t0))
                        sys.stdout.flush()
                threading.Thread(target=ticker, daemon=True).start()
            try:
                rc = self.host.build_service_tools(cargo, log_path)
            finally:
                done.set()
                if self.host.tty():
                    sys.stdout.write("\r" + " " * 40 + "\r")
            self.log("+ (cd host && cargo %s --target-dir host/target) -> exit %s, output in %s" % (
                " ".join(BUILD_CMD), rc, log_path))
            if rc != 0:
                try:
                    tail = open(log_path, encoding="utf-8", errors="replace").read().splitlines()[-12:]
                except OSError:
                    tail = []
                for ln in tail:
                    self.say("  | " + ln)
                raise Stop("the service tools did not build (cargo exit %s)" % rc,
                           "%s; cargo-build.log in it has the whole output" % SEND_LOG, EXIT_REFUSED)
            state, why = self.host.service_tools()
            if state != "ok":
                raise Stop("the service tools are still not usable after the build (%s)" % why, SEND_LOG,
                           EXIT_REFUSED)
            self.say("  Built (%d s)." % (time.monotonic() - t0))
            built = True
        super().check_tools()
        return built

    # -- 4. what is on the keyboard, what will be, and the question(s) -------------------------------------------------

    def route_words(self, inst):
        """What will happen, in the order it happens (the same choice into_download_mode makes)."""
        if self.consoles():
            return ["The keyboard is already in flash mode: it gets the new firmware right away, then restarts.",
                    "About a minute. Keep it plugged in."]
        vt = FW.version_tuple(inst["ver"])
        if inst["linked"] and vt is not None and vt >= UP.FLASH_MODE_FROM:
            return ["What happens: the keyboard goes into flash mode by itself, gets the new firmware, and restarts.",
                    "About a minute. Keep it plugged in."]
        return ["What happens: you will be asked to unplug the keyboard and plug it back in.",
                "Then it gets the new firmware and restarts. Keep it plugged in after that."]

    def say_route(self, inst):
        for ln in self.route_words(inst):
            self.say(ln)

    def agree(self, inst, img):
        if inst["linked"]:
            self.say("On the keyboard now: m80fw %s (build %s)" % (inst["ver"], inst["build"] or "not reported"))
        else:
            self.say("On the keyboard now: not known (m80fw is not answering over USB)")
        self.say("To install:          m80fw %s (build %s, sha256 %s)" % (img["version"], img["build"], img["short"]))
        back_rel = S.find(self.rels, inst["ver"]) if inst["linked"] and inst["ver"] else None
        if back_rel is not None and back_rel.version == inst["ver"] != img["version"] and not back_rel.problem:
            back = "; to go back, run %s %s" % (CMD, inst["ver"])   # only another version the store can install
            self.W = dict(self.W, no_link_step=self.W["no_link_step"] + back)
        iv, nv = S.version_key(inst["ver"]) if inst["linked"] else None, S.version_key(img["version"])
        if inst["linked"] and inst["build"] and inst["build"] == img["build"]:
            self.say("This exact build is already on the keyboard.")
            if not self.yes("Write it again anyway?"):
                self.say("UP TO DATE: m80fw %s (build %s). Nothing was changed." % (img["version"], img["build"]))
                return EXIT_UPDATED
            self.say_route(inst)
            return None
        if iv and nv < iv:
            self.say("m80fw %s is OLDER than the one on the keyboard (%s). Going back is allowed," % (
                img["version"], inst["ver"]))
            self.say("but the keyboard's settings may return to their defaults.")
            if not self.yes("Go back to the older m80fw %s?" % img["version"]):
                self.say("Not installed. Nothing was changed.")
                return EXIT_NOT_FLASHED
        elif iv and nv == iv:
            self.say("Same version, another build: it replaces the one on the keyboard.")
        elif inst["linked"] and iv is None:
            self.say("The version on the keyboard (%s) is not a plain release number, so it cannot tell whether "
                     "m80fw %s is older." % (inst["ver"] or "not reported", img["version"]))
            self.say("If it is older, the keyboard's settings may return to their defaults.")
            if not self.yes("Install m80fw %s even if it is older?" % img["version"]):
                self.say("Not installed. Nothing was changed.")
                return EXIT_NOT_FLASHED
        elif not inst["linked"]:
            self.say("(The version on the keyboard is not known, so it cannot say whether this one is older.)")
        self.say_route(inst)
        if not self.yes("Install m80fw %s now?" % img["version"]):
            self.say("Not installed. Nothing was changed.")
            return EXIT_NOT_FLASHED
        return None

    def yes(self, question):
        return self.host.ask(question + " [y/N] ").strip().lower() in ("y", "yes")


def main(argv=None, host=None, out=print):
    ap = argparse.ArgumentParser(prog="update.sh", description="Install a released m80fw (releases/firmware/) on the "
                                 "keyboard. Without VERSION: choose from the list (Enter = the newest).")
    ap.add_argument("version", nargs="?", help="the version to install, e.g. 0.2.0 (default: ask, newest proposed)")
    ap.add_argument("--list", action="store_true", help="list the firmware in releases/firmware and exit")
    a = ap.parse_args(argv)
    host = host or StoreHost()
    if a.list:
        show_store(S.list_store(host.store()), out)
        return 0
    return StoreUpdater(host, a.version, out=out).run()


if __name__ == "__main__":
    sys.exit(main())
