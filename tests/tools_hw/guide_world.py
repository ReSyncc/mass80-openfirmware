"""A fake world for tools/hw/hw_guide.py (the guided first flash, and its --update flow): a directory of stub tools, a
fake home and an image.

Every stub logs its argv and plays back a planned response. The responses are produced by the REAL tools' code run
in this process against the existing fakes (conftest.FakeTool, test_bootlog.FakeWorld, test_preflight.Build,
hw_firstboot.main on canned m80ctl replies, hw_ports.describe, hw_catch.main on test_catch's fake world), so a
changed message in a real tool changes what the guide sees here; the keyboard's log lines are rendered from the
firmware's own formats (fw011.py, hw_fwlog: checked against the C sources). The few lines that come from shell
scripts or from m80d / m80ctl (Rust) are taken from their sources by the helpers below, which fail if the line is
gone. Nothing here opens a port or starts a real tool.
"""
import contextlib
import io
import json
import os
import re
import stat
import subprocess
import sys
import time
import types

import hw_backup
import hw_bootlog as B
import hw_firstboot as F
import hw_flash_app
import hw_guide as G
import hw_info
import hw_ports
import hw_restore_stock
from conftest import FakeTool, build_flash, build_image
from hw_esptool_wrapper import EspTool, EspToolError
from test_bootlog import CONSOLE, LINK, FakeWorld, boot_timeline
from test_firstboot import dbg, status, write_reads
import fw011 as W
from test_preflight import Build, build_elf

import hashlib

HW = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", "..", "tools", "hw"))
REPO = os.path.abspath(os.path.join(HW, "..", ".."))
GUIDE = os.path.join(HW, "hw_guide.py")
PORT = CONSOLE.path
SCALE = "0.001"
TOOLS = ["preflight.sh", "ports.sh", "info.sh", "backup.sh", "flash-app.sh", "bootlog.sh", "m80d-session.sh", "ctl.sh",
         "firstboot-check.sh", "restore-stock.sh", "catch.sh"]

STUB = r'''#!%(py)s -S
import datetime, json, os, signal, sys, time
NAME = %(name)r
D = os.environ["GUIDE_STUB_DIR"]
def log(e):
    with open(os.path.join(D, "calls.jsonl"), "a") as f:
        f.write(json.dumps(e) + "\n")
log({"tool": NAME, "argv": sys.argv[1:], "pid": os.getpid()})
plan = json.load(open(os.path.join(D, "plan.json")))
cf = os.path.join(D, "count-" + NAME)
n = int(open(cf).read()) if os.path.exists(cf) else 0
open(cf, "w").write(str(n + 1))
resp = plan.get(NAME, [])
if n >= len(resp):
    print("STUB %%s: no response planned for call %%d" %% (NAME, n + 1)); sys.stdout.flush(); sys.exit(99)
r = resp[n]
def on_int(signum, frame):
    sys.stdout.write(r.get("on_int", "")); sys.stdout.flush()
    os._exit(r.get("int_rc", 1))
signal.signal(signal.SIGINT, on_int)
def out(t):
    sys.stdout.write(t if t.endswith("\n") or not t else t + "\n"); sys.stdout.flush()
def calls():
    try:
        return [json.loads(x) for x in open(os.path.join(D, "calls.jsonl"))]
    except (OSError, ValueError):
        return []
for act in r.get("do", []):
    k = act[0]
    if k == "out":
        out(act[1])
    elif k == "sleep":
        time.sleep(act[1])
    elif k == "pidfile":
        open(os.path.join(D, act[1]), "w").write(str(os.getpid()))
    elif k == "wait_call":                 # [tool, argv prefix, n=1]: until n such calls were made
        end = time.time() + 30
        while time.time() < end and sum(c["tool"] == act[1] and c["argv"][:len(act[2])] == act[2]
                                        for c in calls()) < (act[3] if len(act) > 3 else 1):
            time.sleep(0.05)
    elif k == "image":
        open(act[1], "wb").write(open(act[2], "rb").read())
    elif k == "repeat":
        while True:
            out(act[1]); time.sleep(act[2])
    elif k == "m80d_sim":                  # [fw_ver before, after a flash, relink s, device lines]: m80d's log
        def ts():
            return datetime.datetime.now(datetime.timezone.utc).strftime("%%Y-%%m-%%dT%%H:%%M:%%S.%%fZ")
        def reboots():
            return [c for c in calls() if c["tool"] == "ctl.sh" and c["argv"][:1] == ["reboot"]]
        seen, up, back_at, gen = len(reboots()), True, None, 1
        while True:
            rb = reboots()
            for c in rb[seen:]:
                mode = c["argv"][2] if len(c["argv"]) > 2 else "normal"
                out(ts() + "  INFO device: reboot requested by host (mode %%s) lvl=2 tag=svc.control" %% mode)
                time.sleep(0.05)
                out(ts() + "  INFO m80_link::supervisor: link lost error=i/o error: Device not configured (os error 6)")
                up, back_at = False, (time.time() + act[3] if mode != "bootloader" else None)
            seen = len(rb)
            if not up and back_at is not None and time.time() >= back_at:
                up, gen = True, gen + 1
                for tag, msg in (act[4] if len(act) > 4 else []):    # the new start's forwarded log lines
                    out(ts() + "  INFO device: %%s lvl=3 tag=%%s" %% (msg, tag))
            if up:
                ver = act[2] if any(c["tool"] == "flash-app.sh" for c in calls()) else act[1]
                out(ts() + "  INFO m80_link::supervisor: linked generation=%%d fw=m80fw fw_ver=%%s "
                    "device_id=a0b1c2d4e5f6 max_frame=4096 caps=['stats'] boot_id=Some(4660)" %% (gen, ver))
            time.sleep(0.2)
sys.exit(r.get("rc", 0))
'''


def make_exe(path, text):
    with open(path, "w") as f:
        f.write(text)
    os.chmod(path, os.stat(path).st_mode | stat.S_IEXEC)
    return str(path)


def capture(fn):
    buf = io.StringIO()
    with contextlib.redirect_stdout(buf), contextlib.redirect_stderr(buf):
        rc = fn()
    return buf.getvalue(), rc


def say(text, rc=0, **kw):
    return dict(kw, do=[["out", text]], rc=rc)


# ---- lines from shell scripts and Rust sources (fail if they are gone) -----------------------------------------------

def script_echo(script, prefix, **subst):
    src = open(os.path.join(HW, script)).read()
    for m in re.finditer(r'echo "((?:[^"\\]|\\.)*)"', src):
        t = m.group(1)
        if t.startswith(prefix):
            for k, v in subst.items():
                t = t.replace("$" + k, v)
            return t
    raise AssertionError("%s no longer echoes a line starting %r" % (script, prefix))


def rust_has(rel, *needles):
    src = open(os.path.join(REPO, rel)).read()
    for n in needles:
        assert n in src, "%s no longer contains %r" % (rel, n)


VERSION = G.M80FW_VERSION                   # what the first flash writes now (firmware/CMakeLists.txt)
OLD = "0.1.0"                               # what the first flash wrote: on the keyboard before an update


def m80d_linked(ver=VERSION):
    return ('2026-11-14T10:00:00.000000Z  INFO m80_link::supervisor: linked generation=1 fw=m80fw fw_ver=%s '
            'device_id=a0b1c2d4e5f6 max_frame=4096 caps=["stats"] boot_id=Some(4660)' % ver)


M80D_LINKED = m80d_linked()
M80D_DEVICE = '2026-11-14T10:00:00.100000Z  INFO device: boot: reset poweron, record new lvl=3 tag=safemode'
_CTL_STATUS = """service   m80d 0.1.0 (pid 42, up 5 s)
ipc       /tmp/m80-first/m80d.sock
endpoint  auto (usb 303a:4001 "MASS80 Screen (m80fw)")
link      %s [generation 1]
device    m80fw %s id a0b1c2d4e5f6 caps ["stats"] max_frame 4096 boot 0x1234
          uptime 5 s, brightness 80, sd 0/0 MiB free
stats     idle every 1000 ms"""


def ctl_status(state="linked", ver=VERSION):
    return _CTL_STATUS % (state, ver)


CTL_STATUS = _CTL_STATUS % ("%s", VERSION)   # one %s left: the link state


def ctl(text, rc=0):
    head = script_echo("ctl.sh", "+ m80ctl --socket ", SOCK="/tmp/m80-first/m80d.sock")
    return say(head.replace("$*", "ARGS") + "\n" + text, rc)


# ---- the image: a preflight build whose SHA-256 prefix has letters (so a case change is a different prefix) ---------

def _seed():
    elf_sha = hashlib.sha256(build_elf(("app_main",))).digest()
    for k in range(1, 200):
        img = build_image(freq_nibble=0x0, elf_sha256=elf_sha, version=VERSION.encode(), max_rev=199, min_rev=1, seed=k)
        p = hashlib.sha256(img).hexdigest()[:8]
        if any(c in "abcdef" for c in p) and any(c in "0123456789" for c in p):
            return k
    raise AssertionError("no seed")


SEED = _seed()


class InfoTool(FakeTool):
    describe_port = EspTool.describe_port      # the real format, over a fake pyserial enumeration


@contextlib.contextmanager
def fake_pyserial():
    lp = types.ModuleType("serial.tools.list_ports")
    lp.comports = lambda: [types.SimpleNamespace(device=PORT, vid=0x303A, pid=0x1001,
                                                 description="USB JTAG/serial debug unit")]
    tools = types.ModuleType("serial.tools")
    tools.list_ports = lp
    ser = types.ModuleType("serial")
    ser.tools = tools
    saved = {k: sys.modules.get(k) for k in ("serial", "serial.tools", "serial.tools.list_ports")}
    sys.modules.update({"serial": ser, "serial.tools": tools, "serial.tools.list_ports": lp})
    try:
        yield
    finally:
        for k, v in saved.items():
            if v is None:
                sys.modules.pop(k, None)
            else:
                sys.modules[k] = v


class World:
    def __init__(self, tmp):
        self.root = tmp
        self.home = tmp / "home"
        self.tools = tmp / "tools"
        self.bin = tmp / "bin"
        self.stub = tmp / "stub"
        for d in (self.home, self.tools, self.bin, self.stub):
            d.mkdir(parents=True, exist_ok=True)
        py = sys.executable
        for t in TOOLS:
            make_exe(self.tools / t, STUB % {"py": py, "name": t})
        make_exe(self.bin / "pgrep", STUB % {"py": py, "name": "pgrep"})
        self.venv_py = make_exe(self.root / "venv-python", STUB % {"py": py, "name": "esptool"})
        self.m80d = make_exe(self.root / "m80d", "#!/bin/sh\nexit 0\n")
        self.m80ctl = make_exe(self.root / "m80ctl", "#!/bin/sh\nexit 0\n")
        self.first = self.home / "m80-first"
        self.bak = str(self.home / "m80-backup" / G.BACKUP_NAME)
        self.build = Build(tmp / "pf", image_kw={"seed": SEED}, version=VERSION)
        self.version = VERSION
        self.img = str(self.build.dir / "m80fw.bin")
        self.image_bytes = self.build.image
        self.sha = hashlib.sha256(self.image_bytes).hexdigest()
        self.sha8 = self.sha[:8]
        self.bid = self.build.elf_sha.hex()[:16]
        self.stock_flash = bytearray(build_flash())
        stock = build_image(seed=99, seg_len=5000, project=b"smartKeyboard", version=b"0.13.4")
        self.stock_flash[0x10000:0x10000 + len(stock)] = stock
        self.stock_flash = bytes(self.stock_flash)
        self.m80_flash = bytearray(self.stock_flash)
        self.m80_flash[0x10000:0x10000 + len(self.image_bytes)] = self.image_bytes
        self.m80_flash = bytes(self.m80_flash)
        # the update flow's keyboard before the write: the first flash's m80fw 0.1.0 (another build)
        old = build_image(freq_nibble=0x0, elf_sha256=bytes(range(32)), version=OLD.encode(), max_rev=199, min_rev=1,
                          seed=5)
        self.old_flash = bytearray(self.stock_flash)
        self.old_flash[0x10000:0x10000 + len(old)] = old
        self.old_flash = bytes(self.old_flash)
        self.update_dir = self.home / (G.UPDATE_DIR % VERSION)
        self.plan = {}
        self.extra_env = {}
        self.seed_extra = {}

    # -- plan ----------------------------------------------------------------------------------------------------------

    def respond(self, tool, *resps):
        self.plan.setdefault(tool, []).extend(resps)

    def write_plan(self):
        with open(self.stub / "plan.json", "w") as f:
            json.dump(self.plan, f)

    def env(self):
        e = {"PATH": str(self.bin), "HOME": str(self.home), "TMPDIR": str(self.root), "LANG": "en_US.UTF-8",
             "GUIDE_STUB_DIR": str(self.stub), "M80_GUIDE_TOOLS": str(self.tools), "M80_GUIDE_HOME": str(self.home),
             "M80_GUIDE_IMAGE": self.img, "M80_GUIDE_TIME_SCALE": SCALE, "M80_GUIDE_VENV_PY": self.venv_py,
             "M80D": self.m80d, "M80CTL": self.m80ctl}
        e.update(self.extra_env)
        return e

    def run(self, answers, args=(), timeout=120):
        self.write_plan()
        text = "".join(a + "\n" for a in answers)
        p = subprocess.run([sys.executable, GUIDE] + list(args), input=text, capture_output=True, text=True,
                           env=self.env(), timeout=timeout)
        self.last = p
        return p

    def start(self, answers, args=()):
        """The guide as a running child (for Ctrl-C tests); answers go to its stdin at once."""
        self.write_plan()
        p = subprocess.Popen([sys.executable, GUIDE] + list(args), stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                             stderr=subprocess.STDOUT, text=True, env=self.env())
        p.stdin.write("".join(a + "\n" for a in answers))
        p.stdin.flush()
        return p

    def calls(self):
        try:
            return [(c["tool"], c["argv"]) for c in map(json.loads, open(self.stub / "calls.jsonl"))]
        except OSError:
            return []

    def pids(self, tool):
        try:
            return [c["pid"] for c in map(json.loads, open(self.stub / "calls.jsonl")) if c["tool"] == tool]
        except OSError:
            return []

    def tools_called(self):
        return [t for t, _ in self.calls()]

    def state(self):
        return json.load(open(self.first / "guide-state.json"))

    def report(self):
        return open(self.first / "guide-report.txt").read()

    def seed_state(self, until, **values):
        """A state file in which every step before `until` is done (what an earlier run would have left)."""
        os.makedirs(self.first, exist_ok=True)
        done = {}
        for sid in G.MAIN_IDS:
            if sid == until:
                break
            done[sid] = {"step": sid, "result": "PASS", "values": {}, "answers": [], "runs": []}
        st = {"done": done, "values": dict(IMG=self.img, BAK=self.bak, PORT=PORT, SHA=self.sha8, SHA256=self.sha,
                                           SHORT="%s...%s" % (self.sha8, self.sha[-8:]), BUILD=self.bid + "-hw"),
              "history": []}
        st["values"].update(values)
        st.update(self.seed_extra)
        with open(self.first / "guide-state.json", "w") as f:
            json.dump(st, f)

    # -- the argv the checklist gives, per tool ------------------------------------------------------------------------

    def log(self, name):
        return str(self.first / name)

    def argv(self, key):
        return {
            "pgrep": ["-lx", "m80d"],
            "esptool": ["-m", "esptool", "version"],
            "preflight": [],
            "ports": [],
            "info": [PORT],
            "backup": [PORT, self.bak],
            "flash": [PORT, self.img, "--backup", self.bak, "--yes-flash", "--expect-sha256", self.sha8],
            "boot1": [G.PORT_GLOB, self.log("boot1.log"), "--image", self.img],
            "session": [],
            "status": ["status"],
            "firstboot": ["--replug", "--bootlog", self.log("boot1.log")],
            "boot2": [G.PORT_GLOB, self.log("boot2.log"), "--restart"],
            "reboot": ["reboot"],
            "get": ["get", "dbg.panel_sleep"],
            "power": ["power", "override", "sleep"],
            "forget": ["set", "dbg.safemode_panel", '{"forget": true}'],
            "safeA": [G.PORT_GLOB, self.log("safeA.log"), "--expect", "requested", "--max", "25"],
            "safe": ["reboot", "--mode", "safe"],
            "safeC": [G.PORT_GLOB, self.log("safeC.log"), "--expect", "finger_held", "--max", "25"],
            "bootloader": ["reboot", "--mode", "bootloader"],
            "devices": ["devices"],
            "restore": [PORT, self.bak, "--yes-flash"],
            "catch": [],
        }[key]

    # -- canned outputs of the real tools ------------------------------------------------------------------------------

    def preflight_ok(self):
        rc, out = self.build.run()
        assert rc == 0, out
        return say(out, rc)

    def preflight_no(self):
        b = Build(self.root / "pf-test", name="build-test", defaults="sdkconfig.defaults;sdkconfig.hw;sdkconfig.test")
        rc, out = b.run()
        assert rc == 2
        return say(out, rc)

    def ports(self, kind="one"):
        keyb = B.PortInfo("/dev/cu.usbmodem9999", 0x4D57, 0x0001, "keyboard")
        ps = {"one": [CONSOLE, keyb], "none": [keyb, LINK], "many": [CONSOLE, B.PortInfo("/dev/cu.usbmodem2", 0x303A,
                                                                                         0x1001, "x")]}[kind]
        return say("\n".join(hw_ports.describe(ps)))

    def info(self, flash=None, **tool_kw):
        fl = self.stock_flash if flash is None else flash
        with fake_pyserial():
            out, rc = capture(lambda: hw_common_run(hw_info, [PORT], lambda p, allowed_writes=(): InfoTool(
                p, allowed_writes, flash=fl, **tool_kw)))
        return say(out, rc)

    def backup(self, kind="written"):
        os.makedirs(os.path.dirname(self.bak), exist_ok=True)
        if kind == "written":
            target = self.bak
            if os.path.exists(self.bak):         # a second "written" reply: the same text for the same path
                target = str(self.root / ("again%d" % len(list(self.root.glob("again*")))) / G.BACKUP_NAME)
                os.makedirs(os.path.dirname(target))
            out, rc = capture(lambda: hw_common_run(hw_backup, [PORT, target], self.factory()))
            assert rc == 0, out
            out = out.replace(target, self.bak)
        elif kind == "exists":
            if not os.path.exists(self.bak):
                capture(lambda: hw_common_run(hw_backup, [PORT, self.bak], self.factory()))
            out, rc = capture(lambda: hw_common_run(hw_backup, [PORT, self.bak], self.factory()))
        elif kind == "failed":
            out, rc = capture(lambda: hw_common_run(hw_backup, [PORT, str(self.root / "elsewhere.bin")],
                                                    self.factory(cls=NoConnect)))
        else:
            out, rc = capture(lambda: hw_common_run(hw_backup, [PORT, str(self.root / "elsewhere.bin")],
                                                    self.factory(flash_size=4 << 20)))
        return say(out, rc)

    def factory(self, cls=FakeTool, **kw):
        kw.setdefault("flash", self.stock_flash)
        return lambda p, allowed_writes=(): cls(p, allowed_writes, **kw)

    def flash(self, kind="ok"):
        if not os.path.exists(self.bak):
            self.backup("written")
        args = [PORT, self.img, "--backup", self.bak, "--yes-flash", "--expect-sha256", self.sha8]
        from hw_esptool_wrapper import PortIdentity
        fac = {"ok": self.factory(), "refused": self.factory(mac="aa:bb:cc:dd:ee:ff"), "failed": self.factory(
            cls=NoConnect), "interrupted": self.factory(cls=CutWrite), "verify": self.factory(cls=BadReadBack),
            "sha": self.factory(),
            # the name is the link port's now (the chip left the downloader), or it is not listed at all
            "port": self.factory(port_ident=PortIdentity(PORT, 0x303A, 0x4001, "MASS80 Screen (m80fw)")),
            "gone": self.factory(port_ident=None)}[kind]
        if kind == "sha":
            args[-1] = "00000000" if not self.sha8.startswith("0") else "11111111"
        out, rc = capture(lambda: hw_common_run(hw_flash_app, args, fac))
        return say(out, rc)

    def restore(self, kind="ok"):
        if not os.path.exists(self.bak):
            self.backup("written")
        fac = {"ok": self.factory(flash=self.m80_flash), "refused": self.factory(mac="aa:bb:cc:dd:ee:ff"),
               "failed": self.factory(cls=NoConnect), "interrupted": self.factory(cls=CutWrite, flash=self.m80_flash)}[kind]
        out, rc = capture(lambda: hw_common_run(hw_restore_stock, [PORT, self.bak, "--yes-flash"], fac))
        return say(out, rc)

    def esptool(self, ok=True):
        return say("esptool v5.6.0\n5.6.0" if ok else "/x/python: No module named esptool", 0 if ok else 1)

    def pgrep(self, other=False):
        return say("4242 m80d", 0) if other else say("", 1)

    # bootlog: the real recorder against a fake port world, its output split where the guide must wait

    def bootlog(self, log, text, initially=False, expect=None, max_s=None, image=True, gone_after=2.8,
                link_after=3.5, wait=None, pause=0.05, no_console=False, restart=False, until_int=False):
        """bootlog.sh's output, from the real recorder (hw_bootlog.main) on a fake port world: the stub prints it up to
        'Console appeared', waits for `wait` ([tool, argv prefix, n]) if given, then prints the rest. until_int: the
        rest (the table) only when the guide stops it with Ctrl-C, as the real recorder prints its table then."""
        argv = [G.PORT_GLOB, self.log(log)] + (["--image", self.img] if image else [])
        if expect:
            argv += ["--expect", expect]
        if max_s:
            argv += ["--max", str(max_s)]
        if restart:
            argv += ["--restart"]
        tl = []
        init = []
        if initially:
            dl = B.PortInfo(CONSOLE.path, 0x303A, 0x1001, "USB JTAG/serial debug unit")
            init = [dl]
            tl.append((2.0, "gone", dl))
        if not no_console:
            tl += boot_timeline(start=5.0, text=text, gone_after=gone_after, link_after=link_after)
        os.makedirs(os.path.dirname(self.log(log)), exist_ok=True)
        out = []
        rc = B.main(argv, ports=FakeWorld(tl, initially=init), out=out.append)
        acts = []
        i = 0
        for j, ln in enumerate(out):
            if ln.startswith(G.mk("bl_gone")):
                acts += [["out", x] for x in out[i:j]] + [["sleep", pause]]
                i = j
            if ln.startswith(G.mk("bl_appeared")):
                acts += [["out", x] for x in out[i:j]]
                acts += [["wait_call"] + wait] if wait else [["sleep", pause]]
                i = j
        if until_int:
            k = next(j for j, ln in enumerate(out) if ln.startswith("== bootlog verdicts"))
            acts += [["out", x] for x in out[i:k]] + [["sleep", 60]]
            return {"do": acts, "rc": rc, "on_int": "\n".join(out[k:]) + "\n", "int_rc": rc}
        acts += [["out", x] for x in out[i:]]
        return {"do": acts, "rc": rc, "on_int": "RESULT: STOP (stub stopped with Ctrl-C)\n"}

    def boot_text(self, reset="poweron", decision="none", touch="no_finger", touch_ms=None, armed="no", seen="-",
                  build=None, extra="", usb=None, version=None):
        """A normal start's console lines in the firmware's own formats (fw011; 0.1.1 unless version says 0.1.0)."""
        version = version or self.version
        build = build or "%s-hw" % self.bid
        return W.normal_boot(reset=reset, build=build, version=version, usb=usb, seen=seen, armed=armed,
                             decision=decision, touch=touch, touch_ms=touch_ms, fw=version) + extra

    def boot1(self, **kw):
        return self.bootlog("boot1.log", self.boot_text(**kw), initially=True)

    def boot2(self, **kw):
        return self.bootlog("boot2.log", self.boot_text(reset="sw", armed="yes", seen="0xDF",
                                                        usb=W.usb_line("released", 1003), **kw), image=False,
                            wait=["ctl.sh", ["reboot"]], restart=True)

    def safeA(self, decision="requested"):
        return self.bootlog("safeA.log", W.safe_boot(decision), image=False, expect="requested",
                            max_s=25, gone_after=None, link_after=None, wait=["ctl.sh", ["reboot", "--mode", "safe"]])

    def finger_text(self):
        return W.safe_boot(decision="finger_held", reset="poweron", touch="held", ready=280, finger=280, host_ms=None)

    def safeC(self, finger=True, touch="held"):
        text = self.finger_text() if finger else \
            self.boot_text(touch=touch, touch_ms=104 if touch == "no_controller" else None)
        return self.bootlog("safeC.log", text, image=False, expect="finger_held", max_s=25,
                            gone_after=None if finger else 2.8, link_after=None if finger else 3.5)

    def firstboot(self, kind="ok"):
        n = len(list(self.root.glob("fb*")))
        d = str(self.root / ("fb%d" % n))
        v = self.version
        s1, s2 = status(5, 1, boot_id=2, generation=2, fw_ver=v), status(40, 0, boot_id=2, generation=2, fw_ver=v)
        if kind == "early":
            s1, s2 = status(1, 1, boot_id=2, generation=2, fw_ver=v), status(25, 1, boot_id=2, generation=2, fw_ver=v)
        if kind == "stop":
            s2 = status(45, 1, boot_id=2, generation=2, fw_ver=v)
        d1, d2 = dbg(touch_ms=1312), dbg(touch_ms=1312, boot_count=0, confirmed=kind != "stop")
        for x in (d1, d2):
            x["value"].update(W.dbg011())
        write_reads(d, s1, s2, d1, d2, t1=1000, t2=1035 if kind != "early" else 1024)
        logp = os.path.join(d, "log.txt")
        with open(logp, "w") as f:
            f.write(link_lines011("%s-hw" % self.bid, v))
        boot1 = self.log("boot1.log")
        if not os.path.exists(boot1):
            self.boot1()
        out = []
        rc = F.main(["--dir", d, "--socket", "/tmp/m80-first/m80d.sock", "--bootlog", boot1, "--image", self.img,
                     "--log", logp], out=out.append)
        head = [script_echo("firstboot-check.sh", "Recording the keyboard's log through m80d. Unplug", WAIT="90"),
                script_echo("firstboot-check.sh", "Unplugged."),
                script_echo("firstboot-check.sh", "Waiting for m80d to be linked", WAIT="90"),
                script_echo("firstboot-check.sh", "First read done", GAP="35")]
        if kind == "plug":
            plug = script_echo("firstboot-check.sh", "Recording the keyboard's log through m80d. Plug")
            return {"do": [["out", plug], ["sleep", 30], ["out", "\n".join(out)]], "rc": rc,
                    "on_int": "(stopped)\n", "int_rc": 130}
        return say("\n".join(head + out), rc)

    def catch(self, kind="ok"):
        """catch.sh's output, produced by the real hw_catch.main against a fake port world + fake link on a fake
        clock (test_catch's). 'ok' catches the console and prints PORT=<the guide's PORT>; 'lost' loses the race;
        'never': no console appears; 'present': a console is on the bus already; 'm80d': m80d runs."""
        import hw_catch as K
        from hw_esptool_wrapper import PortIdentity
        from test_catch import FakeLink as CatchLink, World as CatchWorld
        con = PortIdentity(PORT, 0x303A, 0x1001, "USB JTAG/serial debug unit")
        link_pi = PortIdentity(PORT, 0x303A, 0x4001, "MASS80 Screen (m80fw)")
        matrix = PortIdentity("/dev/cu.usbmodem1403", 0x4D57, 0x0080, "Mass 80")
        con2 = PortIdentity("/dev/cu.usbmodem9101", 0x303A, 0x1001, "USB JTAG/serial debug unit")
        w = CatchWorld(start_ports=[con, matrix] if kind == "present" else [con, con2, matrix] if kind == "many"
                       else [matrix])
        window = 1.1 if kind == "ok" else 0.1
        if kind == "never":
            w.at(0.15, [])                                  # unplugged, and no console comes
        else:
            w.at(0.15, [] if kind != "present" else [con, matrix]).at(0.4, [con, matrix]).switch_at(
                0.4 + window, [link_pi, matrix])
        w.download_ports = [con, matrix]
        out = []
        rc = K.main(["--timeout", "2"] if kind == "never" else [], ports=w, link=CatchLink(w),
                    pgrep=(lambda: (True, "4242 m80d")) if kind == "m80d" else (lambda: (False, "")), out=out.append)
        return say("\n".join(out), rc)

    def session(self, linked=True, ver=None):
        home = script_echo("m80d-session.sh", "+ HOME=", SESSION_DIR="/tmp/m80-first", M80D=self.m80d,
                           SOCK="/tmp/m80-first/m80d.sock")
        acts = [["pidfile", "session.pid"], ["out", home]]
        acts += [["out", M80D_DEVICE], ["repeat", m80d_linked(ver or self.version), 0.2]] if linked else \
            [["repeat", "", 0.5]]
        return {"do": acts, "rc": 0}

    def sim_session(self, before=OLD, after=None, relink=0.3, device=()):
        """m80d's log as the guide reads it, live: linked; on each `ctl.sh reboot ...` the device's 'reboot requested'
        line, 'link lost', and 'linked' again `relink` s later (not after --mode bootloader), with real UTC times;
        `device` [(tag, msg)]: the lines the new start forwards over the link once it is linked again."""
        home = script_echo("m80d-session.sh", "+ HOME=", SESSION_DIR="/tmp/m80-first", M80D=self.m80d,
                           SOCK="/tmp/m80-first/m80d.sock")
        return {"do": [["pidfile", "session.pid"], ["out", home],
                       ["m80d_sim", before, after or self.version, relink, list(device)]], "rc": 0}

    def session_refused(self):
        return say(script_echo("m80d-session.sh", "Another m80d is already running"), 2)

    # -- the happy path ------------------------------------------------------------------------------------------------

    def happy_plan(self):
        self.plan = {}
        self.respond("pgrep", self.pgrep(), self.pgrep())
        self.respond("esptool", self.esptool())
        self.respond("preflight.sh", self.preflight_ok())
        self.respond("ports.sh", self.ports(), self.ports(), self.ports(), self.ports())
        self.respond("info.sh", self.info(), self.info(self.m80_flash), self.info(self.m80_flash))
        self.respond("backup.sh", self.backup())
        self.respond("flash-app.sh", self.flash())
        self.respond("bootlog.sh", self.boot1(), self.boot2(), self.safeA(), self.safeC())
        self.respond("m80d-session.sh", self.session())
        self.respond("ctl.sh", ctl(CTL_STATUS % "linked"), ctl("device restarting (normal)"),
                     ctl('dbg.panel_sleep = {"on":false}'), ctl("ok"), ctl("device restarting (safe)"),
                     ctl("device restarting (bootloader)"))
        self.respond("firstboot-check.sh", self.firstboot())
        return self

    def happy_calls(self):
        a = self.argv
        return [("pgrep", a("pgrep")), ("esptool", a("esptool")), ("preflight.sh", a("preflight")),
                ("ports.sh", a("ports")), ("info.sh", a("info")), ("backup.sh", a("backup")),
                ("flash-app.sh", a("flash")), ("bootlog.sh", a("boot1")), ("pgrep", a("pgrep")),
                ("m80d-session.sh", a("session")), ("ctl.sh", a("status")), ("firstboot-check.sh", a("firstboot")),
                ("bootlog.sh", a("boot2")), ("ctl.sh", a("reboot")), ("ctl.sh", a("get")), ("ctl.sh", a("power")),
                ("bootlog.sh", a("safeA")), ("ctl.sh", a("safe")), ("ports.sh", a("ports")), ("ports.sh", a("ports")),
                ("info.sh", a("info")), ("bootlog.sh", a("safeC")), ("ctl.sh", a("bootloader")),
                ("ports.sh", a("ports")), ("info.sh", a("info"))]

    # -- the update flow (--update): m80fw 0.1.0 installed, the 0.1.1 image flashed and proven -------------------------

    def as_update(self):
        """From here on the logs go to the update's folder (~/m80-update-<version>)."""
        self.first = self.update_dir
        return self

    def seed_update(self, until, installed=OLD, **values):
        """An update state in which every step before `until` is done (what an earlier --update run left), with the
        first flash's backup in place."""
        self.as_update()
        os.makedirs(self.update_dir, exist_ok=True)
        if not os.path.exists(self.bak):
            self.backup("written")
        done = {}
        for sid in G.UPDATE_IDS:
            if sid == until:
                break
            done[sid] = {"step": sid, "result": "PASS", "values": {}, "answers": [], "runs": []}
        st = {"flow": "update", "done": done, "history": [], "routes": {},
              "values": dict(IMG=self.img, BAK=self.bak, PORT=PORT, SHA=self.sha8, SHA256=self.sha, VERSION=VERSION,
                             SHORT="%s...%s" % (self.sha8, self.sha[-8:]), BUILD=self.bid + "-hw"),
              "flags": {"installed fw_ver": installed, "download route": "catch"},
              "facts": {"U3.1": {"chip": "ESP32-P4 v1.3 (MAC a0:b1:c2:d4:e5:f6)", "flash": "8 MB, id 85-2017"}}}
        st["values"].update(values)
        st.update(self.seed_extra)
        with open(self.update_dir / "guide-state.json", "w") as f:
            json.dump(st, f)

    def update_argv(self, key):
        u = lambda name: str(self.update_dir / name)                      # noqa: E731
        return {
            "boot1": [G.PORT_GLOB, u("boot1.log"), "--image", self.img],
            "firstboot": ["--replug", "--bootlog", u("boot1.log")],
            "restart": [G.PORT_GLOB, u("restart.log"), "--restart"],
            "safe": [G.PORT_GLOB, u("safe.log"), "--expect", "requested", "--max", "25", "--restart"],
            "flash": [G.PORT_GLOB, u("flash.log"), "--expect", "requested", "--max", "25", "--restart"],
            "button": [G.PORT_GLOB, u("button.log"), "--expect", "requested", "--max", "120", "--restart"],
            "finger": [G.PORT_GLOB, u("finger.log"), "--expect", "finger_held", "--max", "25"],
            "power-on": [G.PORT_GLOB, u("power-on.log"), "--image", self.img],
        }[key]

    def u_restart(self):
        return self.bootlog("restart.log", self.boot_text(reset="sw", armed="yes", seen="0xDF",
                                                          usb=W.usb_line("released", 1003)), image=False,
                            wait=["ctl.sh", ["reboot"]], restart=True)

    def u_safe(self, n=1, log="safe.log", flash=False, until_int=False, max_s=25, extra=""):
        args = ["reboot", "--mode", "bootloader" if flash else "safe"]
        return self.bootlog(log, W.safe_boot(flash=flash) + extra, image=False, expect="requested", max_s=max_s,
                            gone_after=None, link_after=None, wait=["ctl.sh", args, n], restart=True,
                            until_int=until_int)

    def u_flash(self):
        return self.u_safe(log="flash.log", flash=True)

    def u_button(self):
        return self.u_safe(n=2, log="button.log", until_int=True, max_s=120, extra=W.flash_button_lines())

    def u_finger(self):
        return self.bootlog("finger.log", self.finger_text(), image=False, expect="finger_held", max_s=25,
                            gone_after=None, link_after=None)

    def u_power_on(self):
        return self.bootlog("power-on.log", self.boot_text(seen="0xDF", armed="yes"), initially=True)

    def update_plan(self):
        """The update's happy path: 0.1.0 runs (link), catch.sh, info, write, first start, link checks, U7.1-U7.7."""
        self.as_update()
        self.backup("written")                    # the first flash's backup is there
        self.plan = {}
        self.respond("pgrep", *[self.pgrep()] * 6)
        self.respond("esptool", self.esptool())
        self.respond("preflight.sh", self.preflight_ok())
        self.respond("m80d-session.sh", *[self.sim_session()] * 5)
        self.respond("ctl.sh", ctl(ctl_status("linked", OLD)), ctl(CTL_STATUS % "linked"),
                     ctl('dbg.panel_sleep = {"on":false}'), ctl("ok"), ctl("device restarting (normal)"),
                     ctl("device restarting (safe)"), ctl("device restarting (bootloader)"),
                     ctl("device restarting (safe)"), ctl("device restarting (normal)"))
        self.respond("catch.sh", self.catch("ok"))
        self.respond("info.sh", self.info(self.old_flash), *[self.info(self.m80_flash)] * 3)
        self.respond("flash-app.sh", self.flash())
        self.respond("bootlog.sh", self.boot1(), self.u_restart(), self.u_safe(), self.u_flash(), self.u_button(),
                     self.u_finger(), self.u_power_on())
        self.respond("ports.sh", *[self.ports()] * 4)
        self.respond("firstboot-check.sh", self.firstboot())
        return self

    def update_calls(self):
        a, u = self.argv, self.update_argv
        start = [("pgrep", a("pgrep")), ("m80d-session.sh", [])]
        return ([("pgrep", a("pgrep")), ("esptool", a("esptool")), ("preflight.sh", [])] + start +
                [("ctl.sh", a("status")), ("catch.sh", []), ("info.sh", a("info")), ("flash-app.sh", a("flash")),
                 ("bootlog.sh", u("boot1"))] + start +
                [("ctl.sh", a("status")), ("firstboot-check.sh", u("firstboot")), ("ctl.sh", a("get")),
                 ("ctl.sh", a("power")),
                 ("bootlog.sh", u("restart")), ("ctl.sh", a("reboot")),
                 ("bootlog.sh", u("safe")), ("ctl.sh", a("safe")), ("ports.sh", []),
                 ("bootlog.sh", u("flash")), ("ctl.sh", a("bootloader")), ("ports.sh", []), ("info.sh", a("info"))]
                + start +
                [("bootlog.sh", u("button")), ("ctl.sh", a("safe")), ("ports.sh", []), ("info.sh", a("info"))]
                + start +
                [("bootlog.sh", u("finger")), ("ports.sh", []), ("info.sh", a("info"))] + start +
                [("bootlog.sh", u("power-on")), ("ctl.sh", a("reboot"))])


def link_lines011(build, version=VERSION):
    """What `m80ctl watch --log` prints for a 0.1.1 first start (fw011.link_msgs)."""
    return "\n".join("device.log %s" % json.dumps({"lvl": 3, "tag": t, "msg": m}, separators=(",", ":"))
                     for t, m in W.link_msgs(build, version)) + "\n"


# The answers of the happy path, per step (Enter = "").
HAPPY = [
    ("1.1", [""]), ("1.2", [""]), ("1.3", [""]), ("1.6", [""]),
    ("2.1", ["", "y"]), ("2.2", [""]), ("2.3", [""]), ("2.4", [""]), ("2.5", ["y"]),
    ("3.1", ["n"]), ("3.2", ["SHA"]), ("3.3", [""]),
    ("4.1", [""]), ("4.3", ["1"]), ("4.5", ["y"]),
    ("5.1", [""]), ("5.2", [""]), ("5.3", [""]), ("5.4", ["", "1"]), ("5.5", ["", "", "y", "1"]),
    ("6A", ["", "1", "1", "1.0"]), ("6B.B1", [""]), ("6B.B2", ["", "1"]), ("6B.B3", [""]), ("6B.B4", ["", "", "y"]),
    ("6C", ["", "", "1", "y"]), ("6D", ["y", "", "1", "1", "", "", "y"]),
]
# ... and of the update flow (--update), with m80fw 0.1.0 installed (U2.2: catch.sh)
UPDATE_HAPPY = [
    ("U1.1", [""]), ("U1.2", [""]), ("U1.3", [""]), ("U1.6", [""]),
    ("U2.1", [""]), ("U2.2", [""]), ("U3.1", [""]), ("U5.1", ["n"]), ("U5.2", ["SHA"]), ("U5.3", [""]),
    ("U6.1", [""]), ("U6.3", ["1"]), ("U6.5", ["y"]), ("U6.6", [""]), ("U6.7", [""]), ("U6.8", [""]),
    ("U6.9", ["", "", "y", "1"]),
    ("U7.1", ["", "1"]), ("U7.2", ["", "1", "1", "1.0", "y"]), ("U7.3", ["", "1", "1", "", "", "y"]),
    ("U7.4", ["", "1", "", "1", "1", "", "", "y"]), ("U7.5", ["", "", "1", "5", "1"]), ("U7.6", ["", "1"]),
    ("U7.7", ["", "1", "1", "1.0", "y"]),
]


def answers(w, until=None, start=None, override=None, steps=None):
    """Happy-path answers from step `start` up to (not including) `until`; override = {step: [answers]}."""
    out, on = [], start is None
    for sid, ans in (steps or HAPPY):
        if sid == start:
            on = True
        if sid == until:
            break
        if on:
            ans = (override or {}).get(sid, ans)
            out += [w.sha8 if a == "SHA" else a for a in ans]
    return out


def update_answers(w, until=None, start=None, override=None):
    return answers(w, until, start, override, UPDATE_HAPPY)


# ---- fakes for the esptool scripts' failure cases -----------------------------------------------------------------

class NoConnect(FakeTool):
    def identify(self):
        raise EspToolError("esptool exited with status 2")


class CutWrite(FakeTool):
    def __init__(self, *a, **k):
        super().__init__(*a, **k)
        self.fail_write_after = 500


class BadReadBack(FakeTool):
    def _write_flash(self, addr, data):
        super()._write_flash(addr, data)
        self.flash[addr + 3] ^= 1


def hw_common_run(mod, argv, factory):
    import hw_common
    return hw_common.run_cli(lambda a: mod.main(a, tool_factory=factory), argv)


def wait_for(cond, timeout=30):
    end = time.time() + timeout
    while time.time() < end:
        if cond():
            return True
        time.sleep(0.05)
    return False


def alive(pid):
    try:
        os.kill(pid, 0)
    except OSError:
        return False
    try:                                     # a zombie of a reaped child does not count
        out = subprocess.run(["/bin/ps", "-o", "stat=", "-p", str(pid)], capture_output=True, text=True).stdout
        return bool(out.strip()) and not out.strip().startswith("Z")
    except OSError:
        return True
