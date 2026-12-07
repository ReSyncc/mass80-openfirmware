#!/usr/bin/env python3
"""hw_update.py (tools/hw/update.sh [IMAGE|BUILD_DIR]): flash a newer m80fw over an installed m80fw, asking the owner
only what a person must do. No proofs, no diagnostics: for anything unexpected it STOPs with one next step, usually the
full guided flow (tools/hw/first-flash.sh --update).

  1. Checks, silent unless one fails: the image (preflight.sh), the stock backup (present, matching its .json), the
     tools (m80d, m80ctl, esptool), exactly one keyboard (one USB console at most, no stock firmware's port), no other
     m80d running.
  2. What is installed: the session m80d (m80d-session.sh, its own folder /tmp/m80-update) and `ctl.sh --json status`.
  3. One question: Flash? [y/N] (the writer still insists on the image's full SHA-256, --expect-sha256).
  4. Into download mode with the fewest hands: m80fw 0.1.1 or later that answers on the link -> `ctl.sh reboot --mode
     bootloader` and wait for the one USB console (no human step); otherwise, or if no console comes, the catch at
     power-on (hw_catch: unplug, plug in; retryable).
  5. The existing safety path, as it is: info (a stock app is refused), flash-app (identity against the backup, the
     app slot only, read-back verify), a reset, the link again, version and build id equal to the image's. After the
     reset it watches the USB bus (enumeration only): a keyboard still in flash mode (one USB console, no m80fw port)
     is told so at once, the owner replugs it, and the run waits for that (REPLUG_WAIT_S) instead of a fixed timer.

Everything shown and every tool's output go to ~/m80-updates/<time>/ (update.log, m80d-session.log), made at run time.
It reuses the tools' own code: preflight.sh and ctl.sh as child processes, hw_info / hw_flash_app / hw_catch in this
process (hw_common.run_cli: the same guards and exit codes), the guide's readers of their output (hw_guide.MARKERS).
Written and tested against fakes first; its path has run on one keyboard only, the owner's (through scripts/update.sh, m80fw 0.2.0 to 0.4.0).

Exit codes: 0 updated, 1 STOP (also NOT CONFIRMED YET: written and verified, the link not back within the replug
wait), 2 refused before anything (stock firmware, no backup, another m80d, two consoles), 4 not flashed (the owner
said no). Test hooks: M80_UPDATE_HOME (instead of ~), M80_SESSION_DIR.

scripts/update.sh (hw_store_update.py) runs this same Updater with an image from the release store, accepted by its
manifest instead of by preflight; it changes only the image's source, the order of the checks, the question and the
words (Updater.checks / agree / W), never the path from download mode on.
"""
import argparse
import contextlib
import datetime
import importlib.util
import io
import json
import os
import re
import signal
import subprocess
import sys
import threading
import time

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.normpath(os.path.join(HERE, "..", ".."))
sys.path.insert(0, HERE)
import hw_common as C  # noqa: E402
import hw_firstboot  # noqa: E402
import hw_flash_app  # noqa: E402
import hw_fwlog as FW  # noqa: E402
import hw_info  # noqa: E402
from hw_esptool_wrapper import CONSOLE_VID_PID, LINK_VID_PID  # noqa: E402
from hw_guide import LINKED_RE, M80D_TIME_RE, Table, file_sha256, mk  # noqa: E402

EXIT_UPDATED, EXIT_STOP, EXIT_REFUSED, EXIT_NOT_FLASHED = 0, 1, 2, 4
GUIDED = "tools/hw/first-flash.sh --update"
FIRST = "tools/hw/first-flash.sh --from-start"
DEFAULT_TARGET = "firmware/build-hw/m80fw.bin"
BACKUP = "~/m80-backup/stock-0.13.4.bin"
M80FW_PRODUCT = "MASS80 Screen (m80fw)"
SESSION_DIR = "/tmp/m80-update"          # update.sh's own m80d session folder (short: the socket path limit)
LAUNCH_AGENT = "~/Library/LaunchAgents/dev.m80.m80d.plist"   # m80d install (host/crates/m80d/src/install/launchd.rs)
FLASH_MODE_FROM = (0, 1, 1)              # the first m80fw whose flash mode is meant to work (docs/contracts/safemode)
LINK_WAIT_S, CONSOLE_WAIT_S, BUILD_WAIT_S = 30, 30, 20
# A console counts once it has stayed on the bus this long: m80fw's full-reset fallback (USB layer b) takes it off the
# bus and back about 3-5 s after an attach no host reset (seen on the unit after the Flash mode button, 2026-11-14);
# the console after such a start is just as usable.
CONSOLE_SETTLE_S = 6
# After the write, the reset, and the link (restart). Seen on the unit: two writes verified by read-back (2026-11-16,
# 2026-11-19) and no link until the keyboard was replugged; the next runs found the new build running. In both, the
# session m80d opened no port within the old 30 s + 60 s. Its reconnect wait doubles from 0.25 s to 30 s
# (host/crates/m80-link LinkConfig: tries at about 0, 0.25, 0.75, 1.75, 3.75, 7.75, 15.75, 31.75, 61.75, 91.75 s), so
# a keyboard that comes back late waits for m80d's next try: on 2026-11-18 it opened m80fw's port 15.8 s after it
# started, about 6 s after the keyboard was up, and the old wait's last try came at about 62 s, 32 s after the replug
# request. So the restart watches the bus itself (enumeration only, no port is opened):
#   * one USB console staying CONSOLE_SETTLE_S without m80fw's port: still in flash mode (the ROM downloader, or m80fw's
#     safe mode / flash-mode screen: both show only the console). Said at once, with the replug it needs.
#   * m80fw's port on the bus LINK_GRACE_S without a link: the session m80d is started again (a new one tries at once),
#     once per arrival of the port. On the unit m80d linked within 5 ms of opening the port (2026-11-18).
#   * after the replug request: up to REPLUG_WAIT_S for the owner's unplug / plug-in and the link (a person may need a
#     while to notice it); then NOT CONFIRMED YET (exit 1): the image is written and verified, a re-run confirms it.
REPLUG_WAIT_S, LINK_GRACE_S = 300, 3
# catch.sh's lines the owner acts on (hw_catch.py; the rest goes to the log only)
MAX_CATCH_TRIES = 10                     # the catch at power-on, retried on the owner's word at most this often
# info.sh's "installed app:" when the slot holds no app at all (hw_info.py): blank, or a write that did not finish
NO_APP = ("no app descriptor at 0x10000", "unreadable (")
CATCH_SHOWN = ("Unplug the keyboard now", "Gone.", "Plug it in now", "Caught it", "The console appeared but",
               "The console (303a:1001) never appeared", "It is still on the bus", "The reset was sent")


class Stop(Exception):
    def __init__(self, what, step, code=EXIT_STOP, head="STOP"):
        super().__init__(what)
        self.what, self.step, self.code, self.head = what, step, code, head


class Host:
    """The real side effects: child processes, the USB enumeration, esptool, the console catch, the clock, the
    terminal. Tests pass a fake."""

    def __init__(self, repo=REPO, tools_dir=HERE):
        self.repo, self.tools_dir = repo, tools_dir
        self.session = None
        self.env = dict(os.environ, M80_SESSION_DIR=os.environ.get("M80_SESSION_DIR") or SESSION_DIR,
                        PYTHONUNBUFFERED="1")

    def pgrep_m80d(self):
        try:
            p = subprocess.run(["pgrep", "-lx", "m80d"], capture_output=True, text=True)
        except OSError as e:
            return False, "pgrep failed (%s)" % e
        return p.returncode == 0 and bool(p.stdout.strip()), p.stdout.strip()

    def tool(self, name, args, timeout=300):
        p = subprocess.run([os.path.join(self.tools_dir, name)] + list(args), cwd=self.repo, env=self.env,
                           stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=timeout)
        return p.returncode, (p.stdout or "") + (p.stderr or "")

    def start_session(self, log_path):
        f = open(log_path, "ab")
        self.session = subprocess.Popen([os.path.join(self.tools_dir, "m80d-session.sh")], cwd=self.repo,
                                        env=self.env, stdin=subprocess.DEVNULL, stdout=f, stderr=subprocess.STDOUT,
                                        start_new_session=True)
        f.close()

    def session_alive(self):
        return self.session is not None and self.session.poll() is None

    def stop_session(self):
        if self.session is not None and self.session.poll() is None:
            try:
                os.killpg(self.session.pid, signal.SIGTERM)
                self.session.wait(10)
            except (OSError, subprocess.TimeoutExpired):
                os.killpg(self.session.pid, signal.SIGKILL)
        self.session = None

    def ports(self):
        from hw_esptool_wrapper import list_port_identities
        return list_port_identities()

    def esptool(self, port, allowed_writes=()):
        from hw_esptool_wrapper import EspTool
        return EspTool(port, allowed_writes)

    def catcher(self, out):
        import hw_catch
        return hw_catch.Catcher(out=out)

    def launch_agent(self):
        return os.path.exists(os.path.expanduser(LAUNCH_AGENT))

    def bins_missing(self):
        out = []
        for name, var in (("m80d", "M80D"), ("m80ctl", "M80CTL")):
            cands = [self.env[var]] if self.env.get(var) else [
                os.path.join(self.repo, "host", "target", d, name) for d in ("release", "debug")]
            if not any(os.path.isfile(c) and os.access(c, os.X_OK) for c in cands):
                out.append(name)
        for mod in ("esptool", "serial"):
            if importlib.util.find_spec(mod) is None:
                out.append("python module %s (the repo's .venv)" % mod)
        return out

    def now(self):
        return time.monotonic()

    def sleep(self, s):
        time.sleep(s)

    eof = False                          # stdin is closed: a retry question must take that as "no"

    def ask(self, prompt):
        sys.stdout.write(prompt)
        sys.stdout.flush()
        line = sys.stdin.readline()
        if line == "":
            self.eof = True
        if not sys.stdin.isatty():
            sys.stdout.write(line if line.endswith("\n") else line + "\n")
        return line.strip()

    def tty(self):
        return sys.stdout.isatty()


def captured(fn):
    """Run a tool's main in this process with its output captured: (rc, text)."""
    buf = io.StringIO()
    with contextlib.redirect_stdout(buf), contextlib.redirect_stderr(buf):
        rc = fn()
    return rc, buf.getvalue()


class Updater:
    """The update, step by step. scripts/update.sh (hw_store_update.StoreUpdater) runs this same code with an image
    from the release store: it overrides where the image comes from (check_image), the order of the checks (checks),
    the question (agree) and, through these class attributes, only the words."""
    CMD = "tools/hw/update.sh"           # the command a STOP says to run again
    GUIDED = GUIDED                      # where a STOP sends anything unexpected
    FIRST = FIRST                        # where a STOP sends a keyboard with the stock firmware
    CTRL_C = None                        # None: Ctrl-C propagates (update.sh as it was); else the STOP's next step
    W = {                                # every progress line, by key (str.format fields)
        "title": "m80fw update (tools/hw/update.sh). Run on one keyboard only.",
        "checks_ok": "Checks: image (preflight), backup, tools, one keyboard: ok.",
        "connecting": "",
        "dl_present": "Download mode: a USB console is on the bus already ({port}).",
        "dl_command": "Into download mode: m80fw {ver}'s flash mode, by command (no hands needed)...",
        "dl_port": "Download mode: {port}.",
        "dl_no_console": "Flash mode gave no USB console within {s} s: the catch at power-on instead.",
        "dl_cmd_failed": "The reboot command failed: the catch at power-on instead.",
        "dl_catch": "Into download mode: {why}, so the catch at power-on.",
        "catch_try": "Unplug the keyboard when it says so, then plug it in again (try {n}).",
        "catch_again": "No catch this time: {what}. Try again? [Y/n] ",
        "writing": "Writing the app slot (0x10000 only). Do not unplug the keyboard...",
        "written": "  written and verified by read-back ({s} s).",
        "restarting": "Restarting the keyboard...",
        "still_flash": "Still in flash mode after the reset (only the USB console {port}, no m80fw port). "
                       "m80fw {ver} is written and verified by read-back. Unplug the keyboard, wait 5 seconds, plug it "
                       "in.",
        "replug": "No link yet. m80fw {ver} is written and verified by read-back. Unplug the keyboard, wait 5 seconds, "
                  "plug it in.",
        "replug_wait": "Waiting for the replug and the link (up to {min} min)...",
        "back": "  m80fw's port is on the bus ({port}); linking...",
        "console_stays": "  Only the USB console is on the bus again (flash mode or safe mode): look at the screen, "
                         "then unplug the keyboard once more, wait 5 seconds, plug it in.",
        "not_back_head": "NOT CONFIRMED YET",
        "not_back": "m80fw {ver} is written and verified by read-back, but it did not link within {min} min of the "
                    "replug request",
        "no_link_step": "unplug the keyboard, wait 5 seconds, plug it in; then look at the screen and run %s (it "
                        "checks the first start, U6)" % GUIDED,
        "no_app": "No app in the slot at 0x10000 ({app}): most likely an earlier write that did not finish. "
                  "Writing it again (identity and boot region are still checked against the backup).",
    }

    def w(self, key, **kw):
        return self.W[key].format(**kw)

    def __init__(self, host, target=None, home=None, out=print):
        self.host = host
        self.target = target
        self.home = os.path.abspath(os.path.expanduser(home or os.environ.get("M80_UPDATE_HOME") or "~"))
        self.bak = BACKUP.replace("~", self.home, 1)
        self.out = out
        self.dir = os.path.join(self.home, "m80-updates", datetime.datetime.now().strftime("%Y%m%d-%H%M%S"))
        self.logf = None
        self.session_log = os.path.join(self.dir, "m80d-session.log")
        self.mark = 0
        self.last_console = None                 # the USB console wait_back saw last (its path)

    # -- output and the log --------------------------------------------------------------------------------------------

    def log(self, text):
        if self.logf:
            self.logf.write(text.rstrip("\n") + "\n")
            self.logf.flush()

    def say(self, text):
        self.out(text)
        self.log(text)

    def tool(self, name, args, timeout=300):
        self.log("+ tools/hw/%s %s" % (name, " ".join(args)))
        rc, text = self.host.tool(name, args, timeout)
        self.log(text)
        self.log("(exit %s)" % rc)
        return rc, text

    def in_process(self, label, fn):
        self.log("+ %s" % label)
        rc, text = captured(fn)
        self.log(text)
        self.log("(exit %s)" % rc)
        return rc, text

    # -- the run -------------------------------------------------------------------------------------------------------

    def run(self):
        os.makedirs(self.dir, exist_ok=True)
        self.logf = open(os.path.join(self.dir, "update.log"), "a", encoding="utf-8")
        try:
            return self._run()
        except Stop as e:
            self.say("%s: %s" % (e.head, e.what))
            self.say("  Next: %s" % e.step)
            return e.code
        except KeyboardInterrupt:
            if self.CTRL_C is None:
                raise
            self.say("STOP: stopped with Ctrl-C.")
            self.say("  Next: %s" % self.CTRL_C.format(cmd=self.CMD))
            return EXIT_STOP
        finally:
            self.host.stop_session()
            self.say("Log: %s" % self.dir)
            self.logf.close()

    def _run(self):
        self.say(self.w("title"))
        img = self.checks()
        if self.W["connecting"]:
            self.say(self.w("connecting"))
        inst = self.installed()
        rc = self.agree(inst, img)
        if rc is not None:
            return rc
        port = self.into_download_mode(inst)
        self.check_installed_app(port)
        self.write(port, img)
        self.restart(port, img)
        ver, build = self.confirm(img)
        self.say("UPDATED: m80fw %s (build %s)" % (ver, build))
        return EXIT_UPDATED

    def checks(self):
        """Everything before the keyboard is asked anything; silent unless one fails. Returns the image record."""
        img = self.check_image()
        self.check_backup()
        self.check_tools()
        self.check_keyboard()
        self.check_service()
        self.say(self.w("checks_ok"))
        return img

    def agree(self, inst, img):
        """What is installed and what will be written, and the one question. None = go on; else the exit code."""
        self.say("Installed: %s" % (("m80fw %s (build %s)" % (inst["ver"], inst["build"] or "not reported"))
                                    if inst["linked"] else "not known (no link: m80fw is not answering)"))
        self.say("New:       m80fw %s (build %s, sha256 %s)" % (img["version"], img["build"], img["short"]))
        if self.host.ask("Flash? [y/N] ").lower() not in ("y", "yes"):
            self.say("Not flashed. Nothing was changed.")
            return EXIT_NOT_FLASHED
        return None

    # -- 1. checks ---------------------------------------------------------------------------------------------------

    def check_image(self):
        args = [self.target] if self.target else []
        rc, text = self.tool("preflight.sh", args)
        lines = text.splitlines()
        sha = next((ln[len(mk("sha_line")):].strip() for ln in lines if ln.startswith(mk("sha_line"))), None)
        short = next((ln[len(mk("short_line")):].strip() for ln in lines if ln.startswith(mk("short_line"))), None)
        build = next((ln[len(mk("build_line")):].strip() for ln in lines if ln.startswith(mk("build_line"))), None)
        version = next((r[2].split()[-1] for r in Table(lines).rows if r[1] == mk("pf_version")), None)
        if rc != 0 or not any(ln.startswith(mk("preflight_ok")) for ln in lines):
            for ln in lines:
                if ln.startswith("STOP"):
                    self.say("  " + ln)
            raise Stop("the image did not pass preflight", "tools/hw/preflight.sh %s shows why; rebuild with "
                       "firmware/build.sh hw" % (self.target or ""), EXIT_REFUSED)
        t = self.target or DEFAULT_TARGET
        path = os.path.normpath(os.path.join(self.host.repo, os.path.expanduser(t)))
        if os.path.isdir(path):
            path = os.path.join(path, "m80fw.bin")
        if not (sha and short and build and version) or file_sha256(path) != sha:
            raise Stop("preflight's output is not the image's (%s)" % path, GUIDED, EXIT_REFUSED)
        return {"path": path, "sha": sha, "short": short, "build": build, "version": version}

    def check_backup(self):
        try:
            C.load_backup(self.bak)
        except C.Refused as e:
            raise Stop("no usable stock backup: %s" % e, "this script never takes one; the first flash's step 2.4 "
                       "does (%s), which needs the stock firmware running. Keep the log folder." % self.FIRST, EXIT_REFUSED)

    def check_tools(self):
        missing = self.host.bins_missing()
        if missing:
            raise Stop("not found: %s" % ", ".join(missing), "(cd host && cargo build --release -p m80d -p m80ctl); "
                       "the esptool modules come with the repo's .venv", EXIT_REFUSED)

    def consoles(self):
        return [p for p in self.host.ports() if p.vid_pid() == CONSOLE_VID_PID]

    def check_keyboard(self):
        ports = self.host.ports()
        cons = [p for p in ports if p.vid_pid() == CONSOLE_VID_PID]
        links = [p for p in ports if p.vid_pid() == LINK_VID_PID]
        ours = [p for p in links if "m80fw" in (p.product or "")]
        known = [p for p in links if (p.product or "").strip()]       # a port that names itself, and not as m80fw
        if len(cons) > 1:
            raise Stop("more than one USB console (303a:1001) is connected (%s)" % ", ".join(p.path for p in cons),
                       "unplug the other Espressif device, then run %s again" % self.CMD, EXIT_REFUSED)
        if known and not ours:
            raise Stop("the keyboard's USB port is not m80fw's (%s %r): the stock firmware runs" % (
                known[0].path, known[0].product), "this is a first flash: %s" % self.FIRST, EXIT_REFUSED)
        if len(ours) > 1:
            raise Stop("two m80fw keyboards are connected", "unplug one, then run %s again" % self.CMD,
                       EXIT_REFUSED)

    def check_service(self):
        running, text = self.host.pgrep_m80d()
        if not running:
            return
        pid = (text.split() or ["?"])[0]
        how = ("it is the login agent dev.m80.m80d (%s): `kill %s` stops it cleanly and it is not restarted until the "
               "next login" % (LAUNCH_AGENT, pid)) if self.host.launch_agent() else (
            "quit the app that started it, or `kill %s`" % pid)
        raise Stop("an m80d is already running (%s): it would hold the keyboard's link, and the catch at power-on "
                   "refuses to run beside it" % text, "%s; then run %s again" % (how, self.CMD), EXIT_REFUSED)

    # -- 2. what is installed ----------------------------------------------------------------------------------------

    def session_text(self):
        try:
            with open(self.session_log, "rb") as f:
                f.seek(self.mark)
                return f.read().decode("utf-8", "replace")
        except OSError:
            return ""

    def start_session(self):
        self.host.stop_session()
        try:
            self.mark = os.path.getsize(self.session_log)
        except OSError:
            self.mark = 0
        self.log("+ tools/hw/m80d-session.sh  (its output: %s)" % self.session_log)
        self.host.start_session(self.session_log)

    def wait_linked(self, seconds):
        end = self.host.now() + seconds
        while True:
            if any(LINKED_RE.search(ln) for ln in self.session_text().splitlines()):
                return True
            if self.host.now() >= end or not self.host.session_alive():
                return False
            self.host.sleep(0.5)

    def device_build(self, seconds):
        """'version X, build B' as the keyboard forwarded it over the link (m80d's log, target device)."""
        end = self.host.now() + seconds
        while True:
            for ln in self.session_text().splitlines():
                m = M80D_TIME_RE.match(ln)
                if m and m.group(2) == "device":
                    mv = FW.F("version").match(re.sub(r" lvl=\d+ tag=\S+$", "", m.group(3)))
                    if mv:
                        return mv.group(1), mv.group(2)
            if self.host.now() >= end:
                return None, None
            self.host.sleep(0.5)

    def status(self):
        rc, text = self.tool("ctl.sh", ["--json", "status"])
        try:
            # ctl.sh echoes its command on stderr, which lands after the JSON: take the first JSON value only.
            st = json.JSONDecoder().raw_decode(text, text.index("{"))[0] if "{" in text else None
        except ValueError:
            st = None
        dev = (hw_firstboot.link_of(st).get("device") or {}) if hw_firstboot.is_linked(st) else {}
        return dev.get("fw"), dev.get("fw_ver")

    def installed(self):
        self.start_session()
        if not self.wait_linked(LINK_WAIT_S):
            return {"linked": False, "fw": None, "ver": None, "build": None}
        fw, ver = self.status()
        if fw is not None and fw != "m80fw":
            raise Stop("the keyboard runs %s, not m80fw" % fw, "this is a first flash: %s" % self.FIRST, EXIT_REFUSED)
        _v, build = self.device_build(5)
        return {"linked": fw == "m80fw", "fw": fw, "ver": ver, "build": build}

    # -- 3. into download mode ---------------------------------------------------------------------------------------

    def one_console(self):
        cons = self.consoles()
        if len(cons) > 1:
            raise Stop("more than one USB console (303a:1001) is connected", "unplug the other Espressif device, "
                       "then run %s again (the keyboard is unchanged; a replug starts it again)" % self.CMD)
        return cons[0].path if cons else None

    def settled_console(self, seconds):
        """The one USB console once it has stayed on the bus CONSOLE_SETTLE_S; it may leave and come back meanwhile
        (a layer-b full reset), which restarts the settle time. None if none settled within `seconds`."""
        end = self.host.now() + seconds
        since = None
        while self.host.now() < end:
            port = self.one_console()
            if port and since is None:
                since = self.host.now()
            elif not port and since is not None:
                self.log("the console left the bus (a full reset?); waiting for it again")
                since = None
            if port and self.host.now() - since >= CONSOLE_SETTLE_S:
                return port
            self.host.sleep(0.5)
        return None

    def into_download_mode(self, inst):
        port = self.one_console()
        if port:
            self.host.stop_session()
            self.say(self.w("dl_present", port=port))
            return port
        vt = FW.version_tuple(inst["ver"])
        if inst["linked"] and vt is not None and vt >= FLASH_MODE_FROM:
            self.say(self.w("dl_command", ver=inst["ver"]))
            rc, _ = self.tool("ctl.sh", ["reboot", "--mode", "bootloader"])
            self.host.stop_session()             # nothing to link to now, and no m80d beside the flashing tool
            if rc == 0:
                port = self.settled_console(CONSOLE_WAIT_S)
                if port:
                    self.say(self.w("dl_port", port=port))
                    return port
                self.say(self.w("dl_no_console", s=CONSOLE_WAIT_S))
            else:
                self.say(self.w("dl_cmd_failed"))
        else:
            self.host.stop_session()             # the catch refuses to run beside any m80d
            self.say(self.w("dl_catch", why=(
                "m80fw %s has no working flash mode" % inst["ver"] if inst["linked"] else "m80fw is not answering")))
        return self.catch()

    def catch(self):
        tries = 0
        while True:
            tries += 1
            self.say(self.w("catch_try", n=tries))
            seen = []

            def out(text):
                seen.append(text)
                self.log("| " + text)
                if text.startswith(CATCH_SHOWN):
                    self.out("  " + text)
            rc = self.host.catcher(out).run()
            text = "\n".join(seen)
            last = next((ln for ln in reversed(seen) if ln.strip()), "")
            m = re.fullmatch(r"PORT=(/dev/\S+)", last.strip())
            if mk("catch_many") in text:
                raise Stop("more than one USB console (303a:1001) is connected", "unplug the other Espressif device, "
                           "then run %s again" % self.CMD, EXIT_REFUSED)
            if m and (rc == 0 or mk("catch_present") in text):
                self.say(self.w("dl_port", port=m.group(1)))
                return m.group(1)
            if mk("catch_m80d") in text:
                raise Stop("an m80d is running", "quit it, then run %s again" % self.CMD, EXIT_REFUSED)
            what = ("m80fw won the race (normal: nothing changed)" if mk("catch_lost") in text else
                    "the console never appeared" if mk("catch_never") in text else
                    "the chip did not answer" if mk("catch_sync") in text else "catch.sh exit %s" % rc)
            if tries >= MAX_CATCH_TRIES:
                raise Stop("not flashed: no download mode after %d tries (last: %s)" % (tries, what),
                           "unplug and plug in: the keyboard starts as before. Then %s" % self.GUIDED, EXIT_NOT_FLASHED)
            try:
                ans = self.host.ask(self.w("catch_again", what=what))
            except KeyboardInterrupt:
                self.out("")
                ans = "n"
            if getattr(self.host, "eof", False) or ans.lower() in ("n", "no"):
                raise Stop("not flashed: no download mode (%s)" % what, "unplug and plug in: the keyboard starts as "
                           "before. Run %s again, or %s" % (self.CMD, self.GUIDED), EXIT_NOT_FLASHED)

    # -- 4. the existing safety path --------------------------------------------------------------------------------

    def factory(self):
        return lambda p, allowed_writes=(): self.host.esptool(p, allowed_writes)

    def check_installed_app(self, port):
        rc, text = self.in_process("info.sh %s" % port, lambda: C.run_cli(
            lambda a: hw_info.main(a, tool_factory=self.factory()), [port]))
        app = next((ln.split(":", 1)[1].strip() for ln in text.splitlines() if ln.startswith(mk("installed_app"))), "")
        if rc != 0 or not app:
            reason = next((ln.strip() for ln in text.splitlines() if ln.startswith((mk("refused"), mk("failed")))), "")
            raise Stop("could not read the keyboard on %s%s" % (port, ": " + reason if reason else ""),
                       "unplug and plug in (the installed m80fw starts again; nothing was written), then run "
                       "%s again or %s" % (self.CMD, self.GUIDED))
        if app.startswith("smartKeyboard"):
            raise Stop("the stock firmware is installed (%s)" % app, "nothing was written; a replug starts it again. "
                       "This is a first flash: %s" % self.FIRST, EXIT_REFUSED)
        if app.startswith(NO_APP):
            self.say(self.w("no_app", app=app))
            return
        if not app.startswith("m80fw "):
            raise Stop("the installed app is not m80fw (%s)" % app, "nothing was written; %s" % self.GUIDED)

    def write(self, port, img):
        args = [port, img["path"], "--backup", self.bak, "--yes-flash", "--expect-sha256", img["sha"]]
        self.say(self.w("writing", ver=img["version"]))
        done = threading.Event()
        t0 = self.host.now()
        if self.host.tty():
            def ticker():
                while not done.wait(1.0):
                    sys.stdout.write("\r  writing ... %d s " % (self.host.now() - t0))
                    sys.stdout.flush()
            threading.Thread(target=ticker, daemon=True).start()
        try:
            rc, text = self.in_process("flash-app.sh %s" % " ".join(args), lambda: C.run_cli(
                lambda a: hw_flash_app.main(a, tool_factory=self.factory()), args))
        finally:
            done.set()
            if self.host.tty():
                sys.stdout.write("\r" + " " * 40 + "\r")
        lines = text.splitlines()
        if rc == 0 and any(ln.startswith(mk("flash_ok")) for ln in lines):
            self.say(self.w("written", s="%d" % (self.host.now() - t0)))
            return
        wrote = any(ln.startswith(mk("writing")) for ln in lines)
        reason = next((ln.strip() for ln in lines if ln.startswith((mk("refused"), mk("failed"), mk("write_interrupted"),
                                                                     mk("verify_failed")))), "exit %s" % rc)
        if wrote:
            raise Stop("the write started and did not verify (%s)" % reason,
                       "do not unplug: run %s again now. If the keyboard was unplugged, the same "
                       "command still works: an app write never touches the bootloader, so the catch at power-up "
                       "still gets in. Fails twice: %s" % (self.CMD, self.GUIDED))
        raise Stop("nothing was written (%s)" % reason, "unplug and plug in: the installed m80fw starts again. Then "
                   "%s for the reason" % self.GUIDED)

    def restart(self, port, img):
        """The reset, then the link: by itself within LINK_WAIT_S; a keyboard still in flash mode is told so as soon as
        that is plain (CONSOLE_SETTLE_S), anything else after LINK_WAIT_S; then the replug and the link, up to
        REPLUG_WAIT_S. The image is written and verified by now: the ending says so either way."""
        self.say(self.w("restarting"))
        rc, _text = self.in_process("esptool hard reset on %s" % port, lambda: C.run_cli(
            lambda a: self.host.esptool(port).hard_reset(), []))
        t0 = self.host.now()
        self.start_session()
        got = self.wait_back(LINK_WAIT_S, t0, until_console=True)
        if got == "linked":
            return
        mins = REPLUG_WAIT_S // 60
        if got == "console":
            self.log("after the reset one USB console (303a:1001) stayed %d s and m80fw's port (303a:4001) did not "
                     "come: the chip is still in the ROM downloader, or m80fw started in safe mode or its flash-mode "
                     "screen (both show only the console)%s" % (CONSOLE_SETTLE_S,
                                                                "" if rc == 0 else "; the reset had failed"))
            self.say(self.w("still_flash", ver=img["version"], port=self.last_console or port))
        else:
            self.say(self.w("replug", ver=img["version"]))
        self.say(self.w("replug_wait", min=mins))
        if self.wait_back(REPLUG_WAIT_S, t0, replug=True) == "linked":
            return
        raise Stop(self.w("not_back", ver=img["version"], min=mins), self.w("no_link_step", cmd=self.CMD),
                   head=self.w("not_back_head"))

    def wait_back(self, seconds, t0, until_console=False, replug=False):
        """After the reset: up to `seconds` for the link, watching the USB bus (enumeration only: no port is opened).
        m80fw's port on the bus LINK_GRACE_S without a link: the session m80d is started again, once per arrival of the
        port (its own reconnect wait grows to 30 s). until_console: "console" as soon as one USB console has stayed
        CONSOLE_SETTLE_S without m80fw's port (still in flash mode). replug (the owner was asked to replug): one line
        when m80fw's port arrives, and one each time the console comes back after leaving and stays. Every change on
        the bus goes to the log with the time since the reset (t0). Returns "linked", "console" or "timeout"."""
        end = self.host.now() + seconds
        con_since = port_since = bus = None
        restarted = said_back = said_console = False
        left = None                              # the console left the bus during this wait (None: not looked yet)
        while True:
            if any(LINKED_RE.search(ln) for ln in self.session_text().splitlines()):
                return "linked"
            now = self.host.now()
            if now >= end:
                return "timeout"
            ports = self.host.ports()
            line = ", ".join("%04x:%04x %s %r" % (p.vid or 0, p.pid or 0, p.path, p.product or "") for p in ports
                             if p.vid_pid() in (CONSOLE_VID_PID, LINK_VID_PID)) or "no console, no link port"
            if line != bus:
                self.log("USB %.1f s after the reset: %s" % (now - t0, line))
                bus = line
            link = next((p for p in ports if p.vid_pid() == LINK_VID_PID and "m80fw" in (p.product or "")), None)
            cons = [p for p in ports if p.vid_pid() == CONSOLE_VID_PID]
            if left is None:
                left = not cons
            if link is None:
                port_since, restarted = None, False
            elif port_since is None:
                port_since = now
                if replug and not said_back:
                    self.say(self.w("back", port=link.path))
                    said_back = True
            elif not restarted and now - port_since >= LINK_GRACE_S:
                self.log("m80fw's port has been on the bus %.1f s without a link: starting the m80d session again (a "
                         "new one tries at once)" % (now - port_since))
                self.start_session()
                restarted = True
                continue
            if cons and link is None:
                con_since = now if con_since is None else con_since
                self.last_console = cons[0].path
                if now - con_since >= CONSOLE_SETTLE_S:
                    if until_console:
                        return "console"
                    if replug and left and not said_console:
                        self.say(self.w("console_stays"))
                        said_console = True
            else:
                con_since = None
                if not cons:
                    left, said_console = True, False
            self.host.sleep(0.5)

    def confirm(self, img):
        fw, ver = self.status()
        dver, build = self.device_build(BUILD_WAIT_S)
        want = img["build"]
        if fw != "m80fw" or ver != img["version"] or (dver and dver != img["version"]):
            raise Stop("the keyboard reports %s %s, not m80fw %s" % (fw, ver, img["version"]), self.GUIDED)
        if build != want:
            raise Stop("the running build is %s, not the image's %s" % (build or "not reported", want), self.GUIDED)
        return ver, build


def main(argv=None, host=None, out=print):
    ap = argparse.ArgumentParser(prog="update.sh", description="Flash a newer m80fw over the installed m80fw.")
    ap.add_argument("target", nargs="?", help="the image or its build directory (default %s)" % DEFAULT_TARGET)
    a = ap.parse_args(argv)
    return Updater(host or Host(), a.target, out=out).run()


if __name__ == "__main__":
    sys.exit(main())
