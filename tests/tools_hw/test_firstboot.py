"""firstboot-check: verdicts from two INFO / dbg.safemode reads through m80ctl (tools/hw/hw_firstboot.py), plus the
session scripts (firstboot-check.sh, m80d-session.sh, ctl.sh) run against fake m80ctl / m80d executables."""
import json
import os
import stat
import subprocess
import time

import pytest

import hw_bootlog
import hw_firstboot as F
from conftest import build_image
from test_bootlog import FIRST_BOOT

HW = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", "..", "tools", "hw"))


def status(uptime_s=6, boot_count=1, reset="poweron", boot_id=0x1234, generation=1, state="linked", fw="m80fw",
           fw_ver="0.1.0", panel=None, last_error=None):
    """The shape of `m80ctl --json status` (m80-ipc api::Status)."""
    link = {"state": state, "endpoint": "auto (usb 303a:4001 \"MASS80 Screen (m80fw)\")", "generation": generation}
    if last_error:
        link["last_error"] = last_error
    if state == "linked":
        st = {"uptime_ms": int(uptime_s * 1000), "heap_free": 200000, "psram_free": 30000000, "sd_total": 0,
              "sd_free": 0, "brightness": 80, "boot_count": boot_count, "reset_reason": reset}
        if panel is not None:
            st["panel"] = panel
        link["device"] = {"fw": fw, "fw_ver": fw_ver, "device_id": "a0b1c2d4e5f6", "proto": 1, "max_frame": 4096,
                          "caps": ["stats"], "linked_at_ms": 1763000000000, "boot_id": boot_id, "status": st}
    return {"service": {"version": "0.1.0", "pid": 42, "uptime_ms": 1000, "ipc_path": "/tmp/m80-first/m80d.sock",
                        "config_path": "/tmp/m80-first/config.toml"},
            "link": link, "stats_stream": {"active": False, "interval_ms": 1000}, "last_stats": None}


def dbg(reason="none", failed=0, boot_count=1, confirmed=False, touch="no_finger", touch_ms=21, pogo=0xDF,
        bypassed=False, reset="poweron"):
    return {"key": "dbg.safemode", "value": {
        "reason": reason, "failed_starts": failed, "boot_count": boot_count, "confirmed": confirmed,
        "record_valid": False, "bypassed": bypassed, "reset_reason": reset, "pogo": pogo, "touch": touch,
        "panel_ms": 41, "touch_ms": touch_ms, "safe_entries": 0}}


def write_reads(d, s1, s2, d1=None, d2=None, t1=1000, t2=1035, rc1=0, rc2=0, err=""):
    os.makedirs(d, exist_ok=True)
    for n, s, db, t, rc in ((1, s1, d1, t1, rc1), (2, s2, d2, t2, rc2)):
        open(os.path.join(d, "t%d" % n), "w").write("%d\n" % t)
        open(os.path.join(d, "status%d.json" % n), "w").write(json.dumps(s, indent=2) if s is not None else "")
        open(os.path.join(d, "status%d.rc" % n), "w").write("%d\n" % rc)
        open(os.path.join(d, "status%d.err" % n), "w").write(err if rc else "")
        open(os.path.join(d, "dbg%d.json" % n), "w").write(json.dumps(db) if db is not None else "")
        open(os.path.join(d, "dbg%d.rc" % n), "w").write("0\n" if db is not None else "1\n")
        open(os.path.join(d, "dbg%d.err" % n), "w").write("" if db is not None else "m80ctl: unknown key\n")
    return d


def judge(tmp_path, s1, s2, d1=None, d2=None, boot_text=None, image_version=None, **kw):
    d = write_reads(str(tmp_path / "reads"), s1, s2, d1 if d1 is not None else dbg(),
                    d2 if d2 is not None else dbg(boot_count=0, confirmed=True), **kw)
    boot = hw_bootlog.parse_lines([(0.1 * i, ln) for i, ln in enumerate(boot_text.splitlines())]) \
        if boot_text else None
    return F.verdicts(F.load_read(d, 1), F.load_read(d, 2), 35, image_version, boot, "/tmp/m80-first/m80d.sock")


def find(vs, name):
    return next(v for v in vs if v.name == name)


def names(vs):
    return {v.name: v.level for v in vs}


# ---- the normal first boot --------------------------------------------------------------------------------------

def test_clean_first_boot_with_bootlog(tmp_path):
    vs = judge(tmp_path, status(6, 1), status(41, 0), boot_text=FIRST_BOOT, image_version="0.1.0")
    lv = names(vs)
    assert lv["link"] == "OK" and lv["firmware"] == "OK" and lv["no restart between reads"] == "OK"
    assert lv["reset reason"] == "OK" and lv["boot count"] == "OK"
    assert "1 to 0" in find(vs, "boot count").meaning
    assert lv["safe-mode decision"] == "OK" and lv["touch at start-up"] == "OK"
    assert lv["INFO panel field"] == "NOTE" and lv["M-Panel contacts"] == "OK"
    assert "STOP" not in lv.values() and "WARN" not in lv.values()


def test_already_confirmed_at_first_read(tmp_path):
    vs = judge(tmp_path, status(50, 0), status(85, 0), d1=dbg(boot_count=0, confirmed=True))
    assert find(vs, "boot count").level == "OK" and "Already confirmed" in find(vs, "boot count").meaning


def test_too_early_is_unknown(tmp_path):
    vs = judge(tmp_path, status(1, 1), status(25, 1), t2=1024)
    assert find(vs, "boot count").level == "??"


def test_not_confirmed_is_stop(tmp_path):
    vs = judge(tmp_path, status(10, 1), status(45, 1), d2=dbg(boot_count=1))
    assert find(vs, "boot count").level == "STOP"


def test_earlier_failed_starts(tmp_path):
    vs = judge(tmp_path, status(6, 2, reset="panic"), status(41, 0, reset="panic"), d1=dbg(failed=1),
               d2=dbg(failed=1, boot_count=0, confirmed=True))
    assert find(vs, "boot count").level == "WARN" and find(vs, "reset reason").level == "STOP"
    vs = judge(tmp_path, status(6, 2, reset="usb"), status(41, 0, reset="usb"), d1=dbg(failed=1),
               d2=dbg(failed=1, boot_count=0, confirmed=True))
    assert find(vs, "boot count").level == "NOTE" and find(vs, "earlier failed starts").level == "NOTE"


def test_restart_between_reads_is_stop_with_watchdog_hint(tmp_path):
    vs = judge(tmp_path, status(8, 1, boot_id=1), status(4, 1, boot_id=2, generation=2, reset="wdt"))
    v = find(vs, "no restart between reads")
    assert v.level == "STOP" and "RTC watchdog" in v.meaning
    assert any(x.name == "reset reason" and x.level == "STOP" for x in vs)
    assert find(vs, "boot count").level == "??"


def test_stale_info_is_a_note_not_a_restart(tmp_path):
    vs = judge(tmp_path, status(6, 1), status(20, 1), t2=1035)        # INFO refreshed late, same boot
    assert find(vs, "no restart between reads").level == "NOTE"


def test_second_read_lost_link(tmp_path):
    vs = judge(tmp_path, status(6, 1), status(state="waiting", last_error="transport closed"))
    assert find(vs, "second read").level == "STOP"


# ---- link / firmware problems ----------------------------------------------------------------------------------

def test_m80d_not_running(tmp_path):
    vs = judge(tmp_path, None, None, rc1=1, rc2=1,
               err="m80ctl: cannot connect to m80d at /tmp/m80-first/m80d.sock: No such file (is the service "
                   "running?)\n")
    assert [v.name for v in vs] == ["m80d"] and vs[0].level == "STOP" and "m80d-session.sh" in vs[0].action


def test_not_linked(tmp_path):
    vs = judge(tmp_path, status(state="waiting", last_error="no matching USB port"), status(state="waiting"))
    assert vs[0].name == "link" and vs[0].level == "STOP" and "no matching USB port" in vs[0].value


def test_wrong_firmware_or_version(tmp_path):
    assert find(judge(tmp_path, status(fw="smartKeyboard"), status(41, 0, fw="smartKeyboard")),
                "firmware").level == "STOP"
    assert find(judge(tmp_path, status(fw_ver="0.2.0"), status(41, 0, fw_ver="0.2.0"), image_version="0.1.0"),
                "firmware").level == "STOP"


def test_touch_no_controller(tmp_path):
    vs = judge(tmp_path, status(), status(41, 0), d1=dbg(touch="no_controller", touch_ms=104),
               d2=dbg(touch="no_controller", touch_ms=104, boot_count=0, confirmed=True))
    assert find(vs, "touch at start-up").level == "WARN"


def test_dbg_unavailable_still_judges(tmp_path):
    d = write_reads(str(tmp_path / "r"), status(), status(41, 0), None, None)
    vs = F.verdicts(F.load_read(d, 1), F.load_read(d, 2), 35)
    assert find(vs, "dbg.safemode").level == "??" and find(vs, "boot count").level == "OK"


def test_without_panel_or_bootlog_is_unknown(tmp_path):
    vs = judge(tmp_path, status(), status(41, 0))
    v = find(vs, "M-Panel contacts")
    assert v.level == "??" and "0xDF" in v.value and "--bootlog" in v.action


# ---- INFO's panel field, if m80ctl ever shows it ----------------------------------------------------------------

@pytest.mark.parametrize("panel,contacts,armed", [
    ({"early": 0xDF, "late": 0xDF, "seen": 0xDF, "armed": True}, "OK", "OK"),
    ({"early": None, "late": 0xDF, "seen": None, "armed": False}, "WARN", "NOTE"),
    ({"early": 0xDF, "late": 0xFF, "seen": 0xDF, "armed": True}, "WARN", "OK"),
    ({"early": 0xFF, "late": 0xFF, "seen": None, "armed": False}, "NOTE", "NOTE"),
    ({"early": 0xDF, "late": 0xDF, "seen": None, "armed": False}, "OK", "WARN"),
])
def test_info_panel_rules(tmp_path, panel, contacts, armed):
    vs = judge(tmp_path, status(6, 1, panel=dict(panel, late=None, armed=False, seen=None)),
               status(41, 0, panel=panel))
    assert find(vs, "M-Panel contacts").level == contacts
    assert find(vs, "M-Panel trigger armed").level == armed
    assert "INFO panel field" not in names(vs)
    if contacts == "WARN":
        assert "dbg.safemode_panel" in find(vs, "M-Panel contacts").action


# ---- command line ----------------------------------------------------------------------------------------------

def test_is_linked(tmp_path):
    p = tmp_path / "s.json"
    p.write_text(json.dumps(status()))
    assert F.main(["--is-linked", str(p)]) == 0
    p.write_text(json.dumps(status(state="connecting")))
    assert F.main(["--is-linked", str(p)]) == 1
    p.write_text("")
    assert F.main(["--is-linked", str(p)]) == 1


def test_main_with_image_and_bootlog(tmp_path):
    d = write_reads(str(tmp_path / "r"), status(6, 1), status(41, 0), dbg(), dbg(boot_count=0, confirmed=True))
    img = tmp_path / "m80fw.bin"
    img.write_bytes(build_image(version=b"0.1.0"))
    log = tmp_path / "boot1.log"
    log.write_text("=== bootlog session x: console c ===\n" + "".join(
        "[%8.3f] %s\n" % (0.1 * i, ln) for i, ln in enumerate(FIRST_BOOT.splitlines())))
    out = []
    assert F.main(["--dir", d, "--image", str(img), "--bootlog", str(log)], out=out.append) == 0
    text = "\n".join(out)
    assert "RESULT: SAFE TO CONTINUE." in text and "M-Panel contacts: early 0xDF" in text
    d2 = write_reads(str(tmp_path / "r2"), status(6, 1), status(45, 1), dbg(), dbg())
    assert F.main(["--dir", d2, "--image", str(img)], out=[].append) == F.EXIT_STOP


# ---- the shell scripts, against fakes ---------------------------------------------------------------------------

FAKE_CTL = """#!/bin/sh
echo "$@" >> "$FAKE_DIR/argv"
case "$*" in
  *"--json status"*)
    n=$(cat "$FAKE_DIR/n" 2>/dev/null || echo 0); n=$((n + 1)); echo $n > "$FAKE_DIR/n"
    if [ -f "$FAKE_DIR/down" ]; then echo "m80ctl: cannot connect to m80d at x (is the service running?)" >&2; exit 1; fi
    if [ -f "$FAKE_DIR/status$n.json" ]; then cat "$FAKE_DIR/status$n.json"; else cat "$FAKE_DIR/status.json"; fi ;;
  *"get dbg.safemode"*) cat "$FAKE_DIR/dbg.json" ;;
  *) echo "fake m80ctl: $*" ;;
esac
"""


def make_exe(path, text):
    path.write_text(text)
    path.chmod(path.stat().st_mode | stat.S_IEXEC)
    return str(path)


def script_env(tmp_path, **extra):
    env = dict(os.environ, FAKE_DIR=str(tmp_path), M80_SESSION_DIR=str(tmp_path / "session"),
               M80CTL=make_exe(tmp_path / "m80ctl", FAKE_CTL), M80_FIRSTBOOT_GAP="0", M80_FIRSTBOOT_WAIT="4",
               TMPDIR=str(tmp_path))
    env.update(extra)
    return env


def test_firstboot_script_end_to_end(tmp_path):
    (tmp_path / "status1.json").write_text(json.dumps(status(state="connecting")))   # the wait loop polls once more
    (tmp_path / "status2.json").write_text(json.dumps(status(5, 1)))
    (tmp_path / "status3.json").write_text(json.dumps(status(5, 1)))                  # read 1
    (tmp_path / "status.json").write_text(json.dumps(status(40, 0)))                  # read 2
    (tmp_path / "dbg.json").write_text(json.dumps(dbg(boot_count=0, confirmed=True)))
    p = subprocess.run([os.path.join(HW, "firstboot-check.sh")], capture_output=True, text=True, timeout=120,
                       env=script_env(tmp_path))
    out = p.stdout + p.stderr
    assert "== first-boot check" in out, out
    argv = (tmp_path / "argv").read_text().splitlines()
    sock = str(tmp_path / "session" / "m80d.sock")
    assert all(a.startswith("--socket %s --json " % sock) for a in argv), argv
    assert {a.split(" --json ", 1)[1] for a in argv} == {"status", "get dbg.safemode"}   # read-only requests only
    assert "boot count: 1 at 5 s -> 0 at 40 s" in out


def test_firstboot_script_without_m80d_returns_quickly(tmp_path):
    (tmp_path / "down").write_text("")
    t0 = time.time()
    p = subprocess.run([os.path.join(HW, "firstboot-check.sh")], capture_output=True, text=True, timeout=120,
                       env=script_env(tmp_path, M80_FIRSTBOOT_WAIT="90"))
    assert time.time() - t0 < 30
    assert p.returncode == F.EXIT_STOP and "m80d-session.sh" in p.stdout


def test_ctl_script_passes_the_session_socket(tmp_path):
    p = subprocess.run([os.path.join(HW, "ctl.sh"), "reboot", "--mode", "safe"], capture_output=True, text=True,
                       timeout=60, env=script_env(tmp_path))
    assert p.returncode == 0
    assert (tmp_path / "argv").read_text().strip() == "--socket %s reboot --mode safe" % (
        tmp_path / "session" / "m80d.sock")


FAKE_M80D = """#!/bin/sh
echo "HOME=$HOME" > "$FAKE_DIR/m80d.argv"
echo "$@" >> "$FAKE_DIR/m80d.argv"
"""


def session_env(tmp_path, other_m80d_running):
    """A fake pgrep first on PATH: whether 'another m80d' runs is the test's choice, not this machine's."""
    bindir = tmp_path / "bin"
    bindir.mkdir(exist_ok=True)
    make_exe(bindir / "pgrep", "#!/bin/sh\necho \"$@\" >> \"%s/pgrep.argv\"\nexit %d\n" % (
        tmp_path, 0 if other_m80d_running else 1))
    return script_env(tmp_path, M80D=make_exe(tmp_path / "m80d", FAKE_M80D),
                      PATH="%s:%s" % (bindir, os.environ.get("PATH", "")))


def test_m80d_session_refuses_when_another_m80d_runs(tmp_path):
    p = subprocess.run([os.path.join(HW, "m80d-session.sh")], capture_output=True, text=True, timeout=60,
                       env=session_env(tmp_path, True))
    assert p.returncode == 2 and "Another m80d" in p.stderr
    assert not (tmp_path / "m80d.argv").exists() and not (tmp_path / "session").exists()
    assert (tmp_path / "pgrep.argv").read_text().split() == ["-x", "m80d"]


def test_m80d_session_uses_only_the_session_dir(tmp_path):
    p = subprocess.run([os.path.join(HW, "m80d-session.sh")], capture_output=True, text=True, timeout=60,
                       env=session_env(tmp_path, False))
    assert p.returncode == 0, p.stderr
    s = tmp_path / "session"
    home, args = (tmp_path / "m80d.argv").read_text().splitlines()
    assert home == "HOME=%s" % (s / "home")
    assert args == "--config %s run --socket %s --lock-file %s" % (s / "config.toml", s / "m80d.sock",
                                                                    s / "m80d.lock")
    cfg = (s / "config.toml").read_text()
    assert 'endpoint = "auto"' in cfg and 'idle_source = "none"' in cfg and str(s / "plugins") in cfg
    assert "+ HOME=" in p.stdout
