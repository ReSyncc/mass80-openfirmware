"""The build id and the link log in the first-flash tools: the build id read from an image (hw_espimage), printed by
preflight / flash-app / info, recognised in a start-up log (bootlog) and compared with the running keyboard's by
firstboot-check, whose --replug mode also records and judges the keyboard's log as m80d receives it over the link
(docs/protocol/chan-255-log.md, chan-0-control.md "build")."""
import json
import os
import subprocess

import pytest

import hw_bootlog as B
import hw_common as C
import hw_espimage as espimage
import hw_firstboot as F
import hw_flash_app as FA
import hw_info as I
from conftest import build_flash, build_image
from test_firstboot import HW, dbg, find, make_exe, names, script_env, status, write_reads
from test_hw_tools import flash_args, run
from test_preflight import Build

SHA = bytes(range(0xA0, 0xC0))                     # an ELF SHA-256 as esptool writes it into the descriptor
BID = SHA.hex()[:16]                               # 'a0a1a2a3a4a5a6a7'


def image_desc(sha=SHA):
    return espimage.parse_app_image(build_image(elf_sha256=sha, version=b"0.1.0")).desc


def link_lines(build="%s-hw" % BID, start=True, confirm=True, extra=()):
    """What `m80ctl watch --log` prints for a first start (the emulator's lines, tests/test_m80fw_diag.py)."""
    msgs = []
    if start:
        msgs += [("safemode", "boot: reset poweron, record new, failed starts 0 -> none (M-Panel 0xDF, 46 ms; touch "
                              "no_finger, 20 ms)"),
                 ("safemode", "M-Panel at start-up: early 0xDF, late - (not sampled), seen -, armed no"),
                 ("m80fw", "version 0.1.0, build %s" % build),
                 ("m80fw", "pogo contacts: 0xDF (M-Panel present)"),
                 ("board.usb", "USB_OTG11 -> FSLS PHY 0 (GPIO24/25), USB-Serial-JTAG pads off"),
                 ("svc.control", "HELLO from m80d 0.1.0 (proto 1, max_frame 4096, name studio)")]
    if confirm:
        msgs += [("safemode", "boot confirmed (30 s healthy: UI and link tasks alive)"),
                 ("safemode", "M-Panel trigger armed: panel_seen 0xDF (was -)"),
                 ("safemode", "M-Panel at confirmation: early 0xDF, late 0xDF, seen 0xDF, armed yes")]
    out = ["device.log %s" % json.dumps({"lvl": 3, "tag": t, "msg": m}, separators=(",", ":")) for t, m in msgs]
    return "\n".join(out + list(extra)) + "\n"


def judge(tmp_path, s1=None, s2=None, log=None, desc=None, d1=None):
    d = write_reads(str(tmp_path / "reads"), s1 or status(6, 1), s2 or status(41, 0), d1 or dbg(),
                    dbg(boot_count=0, confirmed=True))
    link = None
    if log is not None:
        p = tmp_path / "log.txt"
        p.write_text(log)
        link = F.load_link_log(str(p))
    return F.verdicts(F.load_read(d, 1), F.load_read(d, 2), 35, "0.1.0", None, "", desc, link)


# ---- the image ------------------------------------------------------------------------------------------------------

def test_build_id_from_an_image():
    assert espimage.build_id(image_desc()) == BID
    assert espimage.build_id(image_desc(bytes(32))) is None             # esptool never filled it in
    assert espimage.build_id(espimage.parse_app_image(build_image(desc=False)).desc) is None
    assert espimage.build_id(None) is None
    assert espimage.split_build("%s-hw" % BID) == (BID, "hw")
    for bad in ("%s" % BID, "%s-" % BID, "xyz-hw", BID.upper() + "-hw", None, 5, BID[:15] + "-hw"):
        assert espimage.split_build(bad) is None, bad


def test_preflight_prints_the_build_id(tmp_path):
    b = Build(tmp_path)
    rc, out = b.run()
    assert rc == 0, out
    bid = b.elf_sha.hex()[:16]
    assert "OK    build id: %s-hw" % bid in out
    tail = out.splitlines()
    assert tail[tail.index("image SHA-256: %s" % C.sha256(b.image)) + 2] == "build id:      %s-hw" % bid


def test_preflight_build_id_of_a_test_build_is_a_stop(tmp_path):
    b = Build(tmp_path, name="build-test", defaults="sdkconfig.defaults;sdkconfig.hw;sdkconfig.test")
    rc, out = b.run()
    assert rc == C.EXIT_REFUSED
    assert "STOP  build id: %s-test" % b.elf_sha.hex()[:16] in out


def test_flash_app_and_info_print_the_build_id(env, backup, capsys):
    img = env.path("m80fw.bin")
    open(img, "wb").write(build_image(elf_sha256=SHA, version=b"0.1.0"))
    assert run(FA, flash_args(env, backup, img), env) == 0
    out = capsys.readouterr().out
    line = next(ln for ln in out.splitlines() if ln.startswith("image: "))
    assert line.startswith("image: m80fw 0.1.0 ")
    assert line.endswith(", build id %s" % BID)
    # info reads the installed app's descriptor: the image just written
    flash = bytearray(build_flash())
    flash[0x10000:0x10000 + len(open(img, "rb").read())] = open(img, "rb").read()
    assert run(I, ["fake"], env, flash=bytes(flash)) == 0
    out = capsys.readouterr().out
    line = next(ln for ln in out.splitlines() if ln.startswith("installed app:"))
    assert "m80fw 0.1.0" in line and line.endswith(", build id %s" % BID)
    assert run(I, ["fake"], env) == 0                                  # the stock app: no ELF hash, no build id
    assert "build id" not in capsys.readouterr().out


# ---- bootlog: the first m80fw line -----------------------------------------------------------------------------------

def boot_facts(text):
    return B.parse_lines([(0.01 * i, ln) for i, ln in enumerate(text.splitlines())])


@pytest.mark.parametrize("build,desc,level", [
    ("%s-hw" % BID, image_desc(), "OK"),
    ("%s-hw" % ("0" * 16), image_desc(), "STOP"),                    # another build
    ("%s-test" % BID, image_desc(), "STOP"),                         # the crash-injection build
    ("%s-hw" % BID, None, "NOTE"),                                   # nothing to compare with
])
def test_bootlog_judges_the_build_line(build, desc, level):
    f = boot_facts("I (495) safemode: boot: reset poweron, record new, failed starts 0 -> none (M-Panel 0xDF, 46 ms; "
                   "touch no_finger, 20 ms)\nI (495) m80fw: version 0.1.0, build %s\n" % build)
    assert f.build == build and f.fw_version == "0.1.0"
    v = find(B.verdicts(f, None, desc), "build id")
    assert v.level == level and build in v.value


def test_bootlog_reads_the_confirmation_and_drop_lines():
    f = boot_facts("I (30001) safemode: boot confirmed (30 s healthy: UI and link tasks alive)\n"
                   "I (30060) safemode: M-Panel trigger armed: panel_seen 0xDF (was -)\n"
                   "I (30061) safemode: M-Panel at confirmation: early 0xDF, late 0xDE, seen 0xDF, armed yes\n"
                   "W (0) logfwd: 3 log lines dropped here\nW (0) logfwd: 1 log line dropped here\n")
    assert f.confirmed.startswith("boot confirmed (30 s")
    assert f.armed_now == 0xDF and f.dropped == 4
    assert f.sm_panel_late == dict(early_state="stable", early=0xDF, raws=[], late_state="stable", late=0xDE,
                                   seen=0xDF, armed=True, t=pytest.approx(0.02))
    assert f.sm_panel is None                                        # only the start-up line sets it


# ---- firstboot: the link log and the build id ------------------------------------------------------------------------

def test_link_log_reader(tmp_path):
    p = tmp_path / "log.txt"
    p.write_text('device.log {"lvl":2,"tag":"t","msg":"m"}\nnoise\n{"lvl":1,"tag":"","msg":"bare"}\n'
                 'device.log {"broken\ndevice.log {"tag":"x"}\n')
    assert F.load_link_log(str(p)) == [(2, "t", "m"), (1, "", "bare")]
    assert F.load_link_log(str(tmp_path / "missing")) is None


def test_first_boot_judged_from_the_link_log(tmp_path):
    vs = judge(tmp_path, log=link_lines(), desc=image_desc())
    lv = names(vs)
    assert "STOP" not in lv.values() and "WARN" not in lv.values(), [(v.level, v.name, v.value) for v in vs]
    assert lv["build id"] == "OK" and "link log" in find(vs, "build id").value
    assert lv["device log over the link"] == "OK"
    assert lv["confirmation line"] == "OK"
    # the M-Panel facts the console never shows on the hardware: the 30 s sample and the arming
    c = find(vs, "M-Panel contacts")
    assert c.level == "OK" and "early 0xDF, later 0xDF [sampled at 30 s]" in c.value
    a = find(vs, "M-Panel trigger armed")
    assert a.level == "OK" and "yes, stored id 0xDF" in a.value
    assert "INFO panel field" not in lv


def test_link_log_with_another_build_is_a_stop(tmp_path):
    vs = judge(tmp_path, log=link_lines(build="%s-hw" % ("1" * 16)), desc=image_desc())
    assert find(vs, "build id").level == "STOP"


def test_link_log_that_started_late(tmp_path):
    vs = judge(tmp_path, log=link_lines(start=False), desc=image_desc())
    v = find(vs, "device log over the link")
    assert v.level == "NOTE" and "--replug" in v.action
    assert find(vs, "build id").level == "??"                        # neither INFO nor a log line had it
    assert find(vs, "M-Panel trigger armed").level == "OK"           # the confirmation line still came


def test_empty_link_log_and_losses(tmp_path):
    assert find(judge(tmp_path, log=""), "device log over the link").level == "??"
    vs = judge(tmp_path, log=link_lines(extra=['device.log {"lvl":2,"tag":"logfwd","msg":"7 log lines dropped here",'
                                               '"dropped":7}']), desc=image_desc())
    assert find(vs, "log lines lost on the keyboard").value == "7"


def test_build_from_info_when_m80ctl_passes_it_through(tmp_path):
    s1, s2 = status(6, 1), status(41, 0)
    for s in (s1, s2):
        s["link"]["device"]["status"]["build"] = "%s-hw" % BID
    v = find(judge(tmp_path, s1, s2, desc=image_desc()), "build id")
    assert v.level == "OK" and "(INFO)" in v.value
    s2["link"]["device"]["status"]["build"] = "%s-hw" % ("2" * 16)
    assert find(judge(tmp_path, s1, s2, desc=image_desc()), "build id").level == "STOP"
    # HELLO's copy (link.device.build) when INFO has none
    s3 = status(41, 0)
    s3["link"]["device"]["build"] = "%s-hw" % BID
    v = find(judge(tmp_path, status(6, 1), s3, desc=image_desc()), "build id")
    assert v.level == "OK" and "(HELLO)" in v.value


def test_without_any_source_the_build_id_is_unknown(tmp_path):
    v = find(judge(tmp_path, desc=image_desc()), "build id")
    assert v.level == "??" and "--replug" in v.action


def test_main_with_a_link_log(tmp_path):
    d = write_reads(str(tmp_path / "r"), status(6, 1), status(41, 0), dbg(), dbg(boot_count=0, confirmed=True))
    img = tmp_path / "m80fw.bin"
    img.write_bytes(build_image(version=b"0.1.0", elf_sha256=SHA))
    log = tmp_path / "log.txt"
    log.write_text(link_lines())
    out = []
    assert F.main(["--dir", d, "--image", str(img), "--log", str(log)], out=out.append) == 0
    text = "\n".join(out)
    assert "RESULT: SAFE TO CONTINUE." in text and "OK    build id: %s-hw (link log)" % BID in text
    out = []
    assert F.main(["--dir", d, "--image", str(img), "--log", str(tmp_path / "nope")], out=out.append) == 0
    assert "cannot read --log" in "\n".join(out)


# ---- firstboot-check.sh --replug, against a fake m80ctl ---------------------------------------------------------------

FAKE_CTL_REPLUG = """#!/bin/sh
echo "$@" >> "$FAKE_DIR/argv"
case "$*" in
  *"watch --log"*)
    echo $$ > "$FAKE_DIR/watch.pid"
    while [ ! -f "$FAKE_DIR/replugged" ]; do sleep 0.2; done
    cat "$FAKE_DIR/log.txt"
    while :; do sleep 0.2; done ;;
  *"--json status"*)
    n=$(cat "$FAKE_DIR/n" 2>/dev/null || echo 0); n=$((n + 1)); echo $n > "$FAKE_DIR/n"
    if [ "$n" -le 1 ]; then cat "$FAKE_DIR/old.json"                       # linked to the running start
    elif [ "$n" -le 3 ]; then cat "$FAKE_DIR/down.json"; touch "$FAKE_DIR/replugged"   # unplugged
    elif [ "$n" -le 5 ]; then cat "$FAKE_DIR/new.json"                   # the new start: wait loop + read 1
    else cat "$FAKE_DIR/later.json"; fi ;;
  *"get dbg.safemode"*) cat "$FAKE_DIR/dbg.json" ;;
  *) echo "fake m80ctl: $*" ;;
esac
"""


def test_firstboot_replug_records_the_link_log(tmp_path):
    (tmp_path / "old.json").write_text(json.dumps(status(300, 0, boot_id=1)))
    (tmp_path / "down.json").write_text(json.dumps(status(state="waiting", last_error="port gone")))
    (tmp_path / "new.json").write_text(json.dumps(status(5, 1, boot_id=2, generation=2)))
    (tmp_path / "later.json").write_text(json.dumps(status(40, 0, boot_id=2, generation=2)))
    (tmp_path / "dbg.json").write_text(json.dumps(dbg(boot_count=0, confirmed=True)))
    (tmp_path / "log.txt").write_text(link_lines())
    img = tmp_path / "m80fw.bin"
    img.write_bytes(build_image(version=b"0.1.0", elf_sha256=SHA))
    env = script_env(tmp_path, M80CTL=make_exe(tmp_path / "m80ctl-replug", FAKE_CTL_REPLUG))
    p = subprocess.run([os.path.join(HW, "firstboot-check.sh"), "--replug", "--image", str(img)], capture_output=True,
                       text=True, timeout=120, env=env)
    out = p.stdout + p.stderr
    assert p.returncode == 0, out
    assert out.index("Unplug the keyboard now") < out.index("plug it in again") < out.index("First read done")
    assert "OK    device log over the link: 9 line(s)" in out
    assert "OK    build id: %s-hw (link log)" % BID in out
    assert "boot count: 1 at 5 s -> 0 at 40 s" in out
    argv = (tmp_path / "argv").read_text().splitlines()
    sock = str(tmp_path / "session" / "m80d.sock")
    assert all(a.startswith("--socket %s " % sock) for a in argv), argv
    assert {a.split(sock + " ", 1)[1] for a in argv} == {"--json status", "--json get dbg.safemode", "watch --log"}
    pid = int((tmp_path / "watch.pid").read_text())
    with pytest.raises(OSError):                                      # the recorder was stopped, not left running
        for _ in range(50):
            os.kill(pid, 0)
            subprocess.run(["sleep", "0.1"])
