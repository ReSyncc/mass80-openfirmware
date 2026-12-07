"""The guide (tools/hw/hw_guide.py) cannot drift from docs/FIRST-FLASH.md or from the tools it reads: every numbered
step of the checklist has a step in the guide and the reverse, the section 8 table is the one the report fills in, and
every marker the guide looks for is still printed by the tool it names."""
import os
import re

import hw_guide as G
from guide_world import M80D_LINKED, REPO, rust_has

HW = os.path.join(REPO, "tools", "hw")
DOC = os.path.join(REPO, "docs", "FIRST-FLASH.md")


def doc_steps():
    """Numbered steps of FIRST-FLASH.md: '**1.1 ...', '### 6A. ...' and, under a heading with them, '**B1 Do'."""
    steps, heading, subs = [], None, {}
    for line in open(DOC, encoding="utf-8"):
        m = re.match(r"^\*\*(\d\.\d)\b", line)
        if m:
            steps.append(m.group(1))
        m = re.match(r"^### (6[A-Z])\.", line)
        if m:
            heading = m.group(1)
            steps.append(heading)
        m = re.match(r"^\*\*(B\d) Do", line)
        if m and heading:
            subs.setdefault(heading, []).append("%s.%s" % (heading, m.group(1)))
    out = []
    for s in steps:
        out.extend(subs.get(s, [s]))
    return out


def test_every_checklist_step_has_a_guide_step_and_the_reverse():
    doc = doc_steps()
    guide = G.MAIN_IDS + G.RESTORE_IDS
    assert len(doc) == len(set(doc)), doc
    assert doc == guide, "docs/FIRST-FLASH.md steps %s vs guide steps %s" % (doc, guide)
    for sid in guide:
        assert hasattr(G.Guide, "s_" + sid.replace(".", "_")), sid


def test_the_unknowns_table_is_the_checklists():
    text = open(DOC, encoding="utf-8").read()
    sec = text.split("## 8. What this session finds out", 1)[1].split("\n## ", 1)[0]
    rows = [ln for ln in sec.splitlines() if ln.startswith("| ") and not ln.startswith(("| Unknown", "|---"))]
    doc = [tuple(c.strip() for c in r.strip("|").split("|")) for r in rows]
    assert [(q, by) for q, by, _ in G.UNKNOWNS] == doc
    steps = set(G.MAIN_IDS)
    for _q, _by, sources in G.UNKNOWNS:
        assert sources and all(sid in steps for sid, _ in sources)


def test_every_marker_is_printed_by_its_tool():
    for key, (text, src) in G.MARKERS.items():
        body = open(os.path.join(HW, src), encoding="utf-8").read()
        assert text.strip() in body, "%s: %r is not in tools/hw/%s any more" % (key, text, src)


def test_m80d_and_m80ctl_lines_the_guide_reads():
    rust_has("host/crates/m80-link/src/supervisor.rs", '"linked"', "fw = %li.device.fw")
    assert G.LINKED_RE.search(M80D_LINKED)
    assert not G.LINKED_RE.search("INFO m80_link::supervisor: unlinked fw=m80fw")
    rust_has("host/crates/m80ctl/src/cmd/status.rs", 'print!("link      {}", l.state)', '"device    {} {} id {}')
    rust_has("host/crates/m80ctl/src/cmd/settings.rs", 'println!("{} = {}", v.key, v.value)', 'println!("ok")')
    rust_has("host/crates/m80ctl/src/cmd/power.rs", 'println!("ok")')


def test_the_checklist_commands_are_the_guides():
    """The argv the guide builds are the commands written in the checklist."""
    text = open(DOC, encoding="utf-8").read()
    for cmd in ("pgrep -lx m80d", ".venv/bin/python -m esptool version", "tools/hw/preflight.sh`",
                "tools/hw/ports.sh`", "tools/hw/info.sh $PORT", "tools/hw/backup.sh $PORT $BAK",
                "tools/hw/flash-app.sh $PORT $IMG --backup $BAK --yes-flash --expect-sha256 $SHA",
                "tools/hw/bootlog.sh '/dev/cu.usbmodem*' ~/m80-first/boot1.log --image firmware/build-hw/m80fw.bin",
                "tools/hw/m80d-session.sh", "tools/hw/ctl.sh status", "tools/hw/ctl.sh devices",
                "tools/hw/firstboot-check.sh --replug --bootlog ~/m80-first/boot1.log",
                "tools/hw/bootlog.sh '/dev/cu.usbmodem*' ~/m80-first/boot2.log --restart\n", "tools/hw/ctl.sh reboot`",
                "tools/hw/ctl.sh get dbg.panel_sleep", "tools/hw/ctl.sh power override sleep",
                "tools/hw/ctl.sh set dbg.safemode_panel '{\"forget\": true}'",
                "tools/hw/bootlog.sh '/dev/cu.usbmodem*' ~/m80-first/safeA.log --expect requested --max 25",
                "tools/hw/ctl.sh reboot --mode safe",
                "tools/hw/bootlog.sh '/dev/cu.usbmodem*' ~/m80-first/safeC.log --expect finger_held --max 25",
                "tools/hw/ctl.sh reboot --mode bootloader", "tools/hw/restore-stock.sh $PORT $BAK --yes-flash",
                "tools/hw/catch.sh", "BAK=~/m80-backup/stock-0.13.4.bin", "IMG=firmware/build-hw/m80fw.bin",
                G.BUILD_HINT_HOST,
                G.BUILD_HINT_FW):
        assert cmd in text, cmd
    assert G.PORT_GLOB == "/dev/cu.usbmodem*" and G.DEFAULT_IMAGE == "firmware/build-hw/m80fw.bin"
    assert "BAK=~/m80-backup/%s" % G.BACKUP_NAME in text
    assert "installed app: %s" % G.STOCK_APP in text and "installed app: %s" % G.M80FW_APP in text


def test_the_guide_has_no_write_path_of_its_own():
    src = open(os.path.join(HW, "hw_guide.py"), encoding="utf-8").read()
    for bad in ("esptool.py", "write-flash", "write_flash", "erase", "espefuse", "import serial", "termios",
                "os.open(", "/dev/cu", "cargo build", "docker", "idf.py"):
        hits = [ln for ln in src.splitlines() if bad in ln and "BUILD_HINT" not in ln and "PORT_GLOB" not in ln
                and "Never run that" not in ln and "never" not in ln.lower()]
        assert not hits, (bad, hits)
    assert src.count("subprocess.Popen(") == 2               # both in Proc: every child goes through one place
    assert "subprocess.run(" not in src and "os.system" not in src and "shell=True" not in src
    assert "import esptool" not in src and "from esptool" not in src
    # esptool is reached only through the venv python of step 1.3, with exactly the checklist's arguments
    assert re.findall(r'self\.run\("esptool", (\[[^\]]*\])', src) == ['["-m", "esptool", "version"]']
    tools = set(re.findall(r'self\.(?:run|start_bg)\("([\w.-]+)"', src)) | {"m80d-session.sh"}
    assert tools <= {"pgrep", "esptool", "preflight.sh", "ports.sh", "info.sh", "backup.sh", "flash-app.sh",
                     "bootlog.sh", "m80d-session.sh", "ctl.sh", "firstboot-check.sh", "restore-stock.sh",
                     "catch.sh"}, tools


def test_wrapper_and_docs():
    sh = open(os.path.join(HW, "first-flash.sh")).read()
    assert 'exec "$PY" "$here/hw_guide.py" "$@"' in sh and os.access(os.path.join(HW, "first-flash.sh"), os.X_OK)
    readme = open(os.path.join(HW, "README.md")).read()
    assert "first-flash.sh" in readme and "not confirmed on hardware" in readme and "run on one keyboard only" in readme
    doc = open(DOC, encoding="utf-8").read()
    assert "tools/hw/first-flash.sh" in doc.split("## 0.", 1)[0]
    assert "tools/hw/first-flash.sh --update" in doc.split("## 0.", 1)[0] and "--update" in sh
