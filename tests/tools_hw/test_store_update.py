"""scripts/update.sh (hw_store_update.py): install a release from the store, against test_update's fake keyboard (the
real flash-app / info / port guard over conftest.FakeTool, the real catch over test_catch's world, m80d's log lines
as update.sh reads them). The service tools' build is faked; nothing opens a port or starts a real tool."""
import json
import os
import re
import subprocess
import sys

import pytest

import hw_store as S
import hw_store_update as SU
import hw_update as UP
from conftest import FakeTool
from store_world import age, elf_sha_for, image_for, manifest_of, put_release
from test_preflight import HW
from test_update import STOCKP, Keyboard, lines_after_reset

REPO = os.path.abspath(os.path.join(HW, "..", ".."))
INSTALLED_ELF = bytes(range(32))                     # test_update.Keyboard's installed app (build 0001020304050607-hw)


class StoreKeyboard(Keyboard):
    """test_update's keyboard and Mac, plus a release store, the host's protocol, and the service tools' state."""

    def __init__(self, tmp, installed="0.1.1", versions=("0.1.1", "0.2.0"), tools="ok", **kw):
        super().__init__(tmp, installed=installed, **kw)
        self.store_dir = tmp / "store"
        self.images = {}
        for v in versions:
            _d, self.images[v] = put_release(self.store_dir, v)
        self.tools = tools
        self.cargo_path = "/fake/bin/cargo"
        self.build_rc = 0
        self.port_looks = 0
        self.esptools = 0
        self.want_version = None

    # -- the StoreHost additions
    def store(self):
        return str(self.store_dir)

    def host_proto(self):
        return 1

    def service_tools(self):
        self.calls.append(("service_tools", [self.tools]))
        return self.tools, "" if self.tools == "ok" else "fake: %s" % self.tools

    def cargo(self):
        return self.cargo_path

    def build_service_tools(self, cargo, log_path):
        self.calls.append(("cargo", [cargo] + SU.BUILD_CMD))
        with open(log_path, "a") as f:
            f.write("   Compiling m80d v0.1.0\n" if self.build_rc == 0 else "error[E0599]: no method named `x`\n")
        if self.build_rc == 0:
            self.tools = "ok"
        return self.build_rc

    # -- watching for device access
    def ports(self):
        self.port_looks += 1
        return super().ports()

    def esptool(self, port, allowed_writes=()):
        self.esptools += 1
        return super().esptool(port, allowed_writes)

    def build_version(self):
        return self.want_version

    def expect(self, version, data=None):
        """The image the run will write (so the fake's hard reset starts it)."""
        self.want_version = version
        self.image = data if data is not None else self.images[version]
        self.image_bid = (elf_sha_for(version) if data is None else INSTALLED_ELF).hex()[:16]

    def run(self, answers=(), version=None, expect=None):
        if expect:
            self.expect(expect)
        self.answers = list(answers)
        out = []
        up = SU.StoreUpdater(self, version, home=str(self.home), out=self.emit(out))
        rc = up.run()
        self.out, self.dir = out, up.dir
        return rc, "\n".join(out)

    def untouched(self):
        """No device access at all: no USB enumeration, no esptool, no m80d session, no m80ctl, no catch."""
        return (self.port_looks == 0 and self.esptools == 0 and not self.did("m80d-session.sh")
                and not self.did("ctl.sh") and not self.did("catch"))


def app_written(kb):
    return bytes(kb.flash[0x10000:0x10000 + len(kb.image)]) == kb.image


def log_of(kb):
    return open(os.path.join(kb.dir, "update.log")).read()


@pytest.fixture
def kb(tmp_path):
    return StoreKeyboard(tmp_path)


# ---- (a) the normal case: Enter for the newest ------------------------------------------------------------------------

def test_enter_installs_the_newest(kb):
    rc, out = kb.run([""] + ["y"], expect="0.2.0")
    assert rc == UP.EXIT_UPDATED, out
    sha = S.accept_release(S.Release(kb.store(), "0.2.0"), 1)["sha"]
    bid = elf_sha_for("0.2.0").hex()[:16]
    assert out.splitlines()[-2] == "UPDATED: m80fw 0.2.0 (build %s-hw)" % bid
    assert kb.asked == ["Version to install (press Enter for 0.2.0): ", "Install m80fw 0.2.0 now? [y/N] "]
    assert "  0.2.0    build %s-hw   (newest)" % bid in out
    assert "On the keyboard now: m80fw 0.1.1 (build 0001020304050607-hw)" in out
    assert "To install:          m80fw 0.2.0 (build %s-hw, sha256 %s...%s)" % (bid, sha[:8], sha[-8:]) in out
    assert "What happens: the keyboard goes into flash mode by itself, gets the new firmware, and restarts." in out
    assert app_written(kb) and ("ctl.sh", ["reboot", "--mode", "bootloader"]) in kb.calls and not kb.did("catch")
    assert not kb.did("preflight.sh") and not kb.did("cargo")                  # no build folder, tools were there
    assert "--expect-sha256 %s" % sha in log_of(kb)                            # the writer's full-SHA gate
    assert kb.dir.startswith(str(kb.home / "m80-updates"))
    assert len(out.splitlines()) <= 20, out
    print(out)                                                                  # what the owner sees (pytest -s)


def test_a_version_given_on_the_command_line(kb):
    rc, out = kb.run(["y"], version="0.2.0", expect="0.2.0")
    assert rc == UP.EXIT_UPDATED, out
    assert kb.asked == ["Install m80fw 0.2.0 now? [y/N] "] and "Firmware you can install" not in out


def test_a_typed_version_from_the_list(tmp_path):
    kb = StoreKeyboard(tmp_path, installed="0.1.1", versions=("0.1.1", "0.2.0", "0.3.0"))
    rc, out = kb.run(["0.2.0", "y"], expect="0.2.0")
    assert rc == UP.EXIT_UPDATED, out
    assert "UPDATED: m80fw 0.2.0" in out and "OLDER" not in out


def test_a_typed_unknown_version_is_asked_again(kb):
    rc, out = kb.run(["0.9.9", "v0.2.0", "y"], expect="0.2.0")
    assert rc == UP.EXIT_UPDATED, out
    assert "  0.9.9 is not in the list (0.2.0, 0.1.1)." in out


def test_three_unknown_answers_refuse_before_any_device_access(kb):
    rc, out = kb.run(["1", "2", "3"])
    assert rc == UP.EXIT_REFUSED and "no version from the list was chosen" in out and kb.untouched()


def test_an_unknown_version_on_the_command_line_is_refused(kb):
    rc, out = kb.run([], version="0.3.0")
    assert rc == UP.EXIT_REFUSED, out
    assert "STOP: m80fw 0.3.0 is not in releases/firmware (there: 0.2.0, 0.1.1)" in out
    assert kb.asked == [] and kb.untouched() and not kb.did("service_tools")


def test_an_empty_store_is_refused(tmp_path):
    kb = StoreKeyboard(tmp_path, versions=())
    rc, out = kb.run()
    assert rc == UP.EXIT_REFUSED and "there is no firmware in releases/firmware" in out and "git pull" in out
    assert kb.asked == [] and kb.untouched()


def test_the_newest_by_semantic_order(tmp_path):
    kb = StoreKeyboard(tmp_path, installed="0.9.0", versions=("0.9.0", "0.10.0", "0.2.0"))
    rc, out = kb.run([""], expect="0.10.0")
    assert kb.asked[0] == "Version to install (press Enter for 0.10.0): "
    assert rc == UP.EXIT_NOT_FLASHED                                  # the install question unanswered = no


def test_list_prints_the_store_and_exits(kb, tmp_path):
    out = []
    assert SU.main(["--list"], host=kb, out=out.append) == 0
    assert out[0] == "Firmware you can install (releases/firmware):" and len(out) == 3
    assert kb.untouched() and not (kb.home / "m80-updates").exists()


# ---- (b) an older version: one extra yes --------------------------------------------------------------------------

def test_going_back_asks_once_more(tmp_path):
    kb = StoreKeyboard(tmp_path, installed="0.2.0")
    rc, out = kb.run(["0.1.1", "y", "y"], expect="0.1.1")
    assert rc == UP.EXIT_UPDATED, out
    assert "m80fw 0.1.1 is OLDER than the one on the keyboard (0.2.0). Going back is allowed," in out
    assert "but the keyboard's settings may return to their defaults." in out
    assert kb.asked[1:] == ["Go back to the older m80fw 0.1.1? [y/N] ", "Install m80fw 0.1.1 now? [y/N] "]
    assert out.splitlines()[-2] == "UPDATED: m80fw 0.1.1 (build %s-hw)" % elf_sha_for("0.1.1").hex()[:16]
    print(out)


def test_going_back_declined_changes_nothing(tmp_path):
    kb = StoreKeyboard(tmp_path, installed="0.2.0")
    rc, out = kb.run(["0.1.1", "n"], expect="0.1.1")
    assert rc == UP.EXIT_NOT_FLASHED and "Not installed. Nothing was changed." in out
    assert not app_written(kb) and ("ctl.sh", ["reboot", "--mode", "bootloader"]) not in kb.calls
    assert len(kb.asked) == 2


def test_no_to_the_install_question_changes_nothing(kb):
    rc, out = kb.run(["", "n"], expect="0.2.0")
    assert rc == UP.EXIT_NOT_FLASHED and not app_written(kb) and not kb.did("hard-reset")


def test_the_same_build_installed_is_up_to_date(tmp_path):
    kb = StoreKeyboard(tmp_path, installed="0.1.1", versions=())
    data = image_for("0.1.1", elf_sha=INSTALLED_ELF)                  # the build that runs on the fake keyboard
    put_release(kb.store_dir, "0.1.1", data=data)
    kb.expect("0.1.1", data)
    rc, out = kb.run([""])
    assert rc == UP.EXIT_UPDATED, out
    assert "This exact build is already on the keyboard." in out and kb.asked[1] == "Write it again anyway? [y/N] "
    assert "UP TO DATE: m80fw 0.1.1 (build 0001020304050607-hw). Nothing was changed." in out
    assert ("ctl.sh", ["reboot", "--mode", "bootloader"]) not in kb.calls
    kb.calls.clear()
    kb.asked.clear()
    rc, out = kb.run(["", "y"])                                        # again anyway: written, nothing else asked
    assert rc == UP.EXIT_UPDATED and "UPDATED: m80fw 0.1.1" in out and len(kb.asked) == 2, out


def test_same_version_other_build_is_noted(tmp_path):
    kb = StoreKeyboard(tmp_path, installed="0.2.0")
    rc, out = kb.run(["", "y"], expect="0.2.0")
    assert rc == UP.EXIT_UPDATED and "Same version, another build" in out and "OLDER" not in out


# ---- (c) the service tools: built when missing or old ---------------------------------------------------------------

@pytest.mark.parametrize("state", ["missing", "stale"])
def test_tools_are_built_first(tmp_path, state):
    kb = StoreKeyboard(tmp_path, tools=state)
    rc, out = kb.run(["", "y"], expect="0.2.0")
    assert rc == UP.EXIT_UPDATED, out
    assert "Building the service tools (first time: a few minutes)..." in out and "  Built (" in out
    assert kb.did("cargo") == [("cargo", ["/fake/bin/cargo", "build", "--release", "-p", "m80d", "-p", "m80ctl"])]
    names = [c[0] for c in kb.calls]
    assert names.index("cargo") < names.index("m80d-session.sh")      # built before m80d is started
    assert os.path.isfile(os.path.join(kb.dir, "cargo-build.log"))
    print(out)


def test_a_failed_build_stops_before_the_keyboard(tmp_path):
    kb = StoreKeyboard(tmp_path, tools="missing")
    kb.build_rc = 101
    rc, out = kb.run([""])
    assert rc == UP.EXIT_REFUSED, out
    assert "STOP: the service tools did not build (cargo exit 101)" in out and "  | error[E0599]" in out
    assert not kb.did("m80d-session.sh") and kb.esptools == 0 and not kb.did("ctl.sh")


def test_no_cargo_says_how_to_get_it(tmp_path):
    kb = StoreKeyboard(tmp_path, tools="missing")
    kb.cargo_path = None
    rc, out = kb.run([""])
    assert rc == UP.EXIT_REFUSED and "https://rustup.rs" in out and not kb.did("m80d-session.sh")


# ---- every refusal of the image happens before any device access ---------------------------------------------------

def bad_entries():
    good = image_for("0.2.0")
    cut = good[:-64]
    return {
        "manifest missing": dict(manifest=False),
        "wrong sha": dict(data=good, manifest=manifest_of(good, sha256="f" * 64)),
        "wrong size": dict(data=good, manifest=manifest_of(good, size=len(good) + 1)),
        "version mismatch": dict(data=good, manifest=manifest_of(good, version="0.2.1")),
        "test profile": dict(data=good, manifest=manifest_of(good, profile="test")),
        "test marker": dict(data=image_for("0.2.0", extra=b"debug hook: x\0")),
        "truncated": dict(data=cut, manifest=manifest_of(good)),
        "80 MHz": dict(data=image_for("0.2.0", freq_nibble=0xF)),
        "proto": dict(data=good, manifest=manifest_of(good, proto=2)),
        "folder": dict(data=image_for("0.1.9")),
    }


@pytest.mark.parametrize("case", sorted(bad_entries()))
def test_a_bad_release_is_refused_before_any_device_access(tmp_path, case):
    kb = StoreKeyboard(tmp_path, versions=("0.1.1",))
    put_release(kb.store_dir, "0.2.0", **bad_entries()[case])
    rc, out = kb.run([], version="0.2.0")
    assert rc == UP.EXIT_REFUSED, out
    assert "STOP: m80fw 0.2.0 cannot be installed: " in out and "nothing was touched" in out
    assert kb.untouched() and kb.calls == [] and kb.asked == []
    assert "== the image of m80fw 0.2.0" in log_of(kb)                    # the verdicts are in the log, not shown


def test_no_backup_is_refused_before_any_device_access(kb):
    os.unlink(kb.bak + ".json")
    rc, out = kb.run([], version="0.2.0")
    assert rc == UP.EXIT_REFUSED and "no usable stock backup" in out and kb.untouched()


def test_stock_firmware_points_to_the_first_flash(kb):
    kb.mode = "stock"
    rc, out = kb.run([], version="0.2.0")
    assert rc == UP.EXIT_REFUSED and "the stock firmware runs" in out and "docs/FIRST-FLASH.md" in out
    assert kb.esptools == 0 and not kb.did("m80d-session.sh") and not kb.did("cargo")


def test_another_m80d_is_refused_before_building_or_linking(tmp_path):
    kb = StoreKeyboard(tmp_path, tools="missing")
    kb.owner_m80d = True
    rc, out = kb.run([], version="0.2.0")
    assert rc == UP.EXIT_REFUSED and "an m80d is already running (4242 m80d)" in out and "scripts/update.sh" in out
    assert not kb.did("cargo") and not kb.did("m80d-session.sh") and kb.esptools == 0


# ---- the guarded path is update.sh's own ------------------------------------------------------------------------------

def test_the_write_path_is_inherited_not_copied():
    for name in ("into_download_mode", "catch", "check_installed_app", "write", "restart", "confirm", "installed",
                 "check_backup", "check_keyboard", "check_service", "settled_console", "_run"):
        assert getattr(SU.StoreUpdater, name) is getattr(UP.Updater, name), name
    src = open(os.path.join(HW, "hw_store_update.py")).read()
    for bad in ("write_flash(", "write-flash", "erase", "espefuse", "import serial", "import esptool", "hw_flash_app",
                "hw_info", "os.open(", "shell=True", "os.system"):
        assert bad not in src, bad
    assert src.count("subprocess.run(") == 1 and "[cargo] + BUILD_CMD" in src     # the build, and nothing else


def test_the_keyboards_identity_is_still_checked(kb):
    kb.mac = "aa:bb:cc:dd:ee:ff"
    rc, out = kb.run(["", "y"], expect="0.2.0")
    assert rc == UP.EXIT_STOP and "nothing was written (REFUSED: device MAC aa:bb:cc:dd:ee:ff" in out
    assert "keep the log folder" in out and not app_written(kb)


def test_a_write_that_fails_says_run_it_again(kb):
    class Cut(FakeTool):
        def __init__(self, *a, **k):
            super().__init__(*a, **k)
            self.fail_write_after = 500
    kb.tool_cls = Cut
    rc, out = kb.run(["", "y"], expect="0.2.0")
    assert rc == UP.EXIT_STOP and "do not unplug: run scripts/update.sh 0.2.0 again now" in out


def test_no_link_after_the_write_names_the_way_back(kb):
    kb.reset_starts_app = False
    rc, out = kb.run(["", "y"], expect="0.2.0")
    assert rc == UP.EXIT_STOP and "Unplug it, wait 5 seconds, plug it back in." in out
    assert "to go back, run scripts/update.sh 0.1.1" in out


def test_0_1_0_installed_goes_through_the_catch(tmp_path):
    kb = StoreKeyboard(tmp_path, installed="0.1.0")
    rc, out = kb.run(["", "y"], expect="0.2.0")
    assert rc == UP.EXIT_UPDATED, out
    assert "What happens: you will be asked to unplug the keyboard and plug it back in." in out
    assert "The keyboard cannot go into flash mode by itself (m80fw 0.1.0 has no working flash mode)" in out
    assert "  Unplug the keyboard now." in out


def test_ctrl_c_is_a_stop_not_a_traceback(kb):
    def interrupt(prompt):
        raise KeyboardInterrupt
    kb.ask = interrupt
    rc, out = kb.run()
    assert rc == UP.EXIT_STOP and "STOP: stopped with Ctrl-C." in out
    assert "Ctrl-C" in log_of(kb)


# ---- tools/hw/update.sh is unchanged ----------------------------------------------------------------------------------

def test_tools_hw_update_sh_says_what_it_said(tmp_path):
    """The developers' path from a build directory, word for word as before scripts/update.sh existed."""
    kb = Keyboard(tmp_path)
    rc, out = kb.run()
    lines = out.splitlines()
    assert rc == UP.EXIT_UPDATED and lines[:-1] == [
        "m80fw update (tools/hw/update.sh). Run on one keyboard only.",
        "Checks: image (preflight), backup, tools, one keyboard: ok.",
        "Installed: m80fw 0.1.1 (build 0001020304050607-hw)",
        lines[3],
        "Into download mode: m80fw 0.1.1's flash mode, by command (no hands needed)...",
        "Download mode: /dev/cu.usbmodem21401.",
        "Writing the app slot (0x10000 only). Do not unplug the keyboard...",
        "  written and verified by read-back (0 s).",
        "Restarting the keyboard...",
        "UPDATED: m80fw 0.1.2 (build %s-hw)" % kb.image_bid,
    ]
    assert lines[3].startswith("New:       m80fw 0.1.2 (build ") and kb.did("preflight.sh")
    assert kb.asked == ["Flash? [y/N] "]


def test_tools_hw_update_sh_stops_still_name_it(tmp_path):
    kb = Keyboard(tmp_path)
    kb.owner_m80d = True
    rc, out = kb.run()
    assert "then run tools/hw/update.sh again" in out and "scripts/update.sh" not in out


# ---- the real StoreHost: the tools' freshness and the build command ----------------------------------------------------

def fake_repo(tmp_path):
    r = tmp_path / "repo"
    for rel in ("host/Cargo.toml", "host/Cargo.lock", "host/crates/m80d/src/main.rs", "design/tokens/core.json",
                "host/crates/m80d/tests/big.rs"):
        (r / rel).parent.mkdir(parents=True, exist_ok=True)
        (r / rel).write_text("x")
    age(r.rglob("*"), 3600)
    return r


def put_bins(r, seconds_ago=60):
    rel = r / "host" / "target" / "release"
    rel.mkdir(parents=True, exist_ok=True)
    for n in SU.TOOLS:
        (rel / n).write_text("#!/bin/sh\n")
        (rel / n).chmod(0o755)
    age([rel / n for n in SU.TOOLS], seconds_ago)


def test_tools_state_missing_ok_stale(tmp_path):
    r = fake_repo(tmp_path)
    assert SU.tools_state(str(r))[0] == "missing"
    put_bins(r)
    assert SU.tools_state(str(r)) == ("ok", "")
    os.utime(r / "host" / "crates" / "m80d" / "tests" / "big.rs")            # a test file: not an input
    assert SU.tools_state(str(r))[0] == "ok"
    os.utime(r / "design" / "tokens" / "core.json")                         # m80d includes the tokens
    state, why = SU.tools_state(str(r))
    assert state == "stale" and "design/tokens/core.json" in why
    (r / "host" / "target" / "release" / SU.STAMP).write_text("now\n")      # a build that relinked nothing
    assert SU.tools_state(str(r))[0] == "ok"


def test_store_host_uses_exactly_the_release_binaries(tmp_path, monkeypatch):
    r = fake_repo(tmp_path)
    put_bins(r)
    monkeypatch.delenv("M80D", raising=False)
    monkeypatch.delenv("M80CTL", raising=False)
    h = SU.StoreHost(repo=str(r))
    assert h.service_tools()[0] == "ok"
    assert h.env["M80D"] == str(r / "host/target/release/m80d") and h.env["M80CTL"].endswith("release/m80ctl")
    assert h.bins_missing() == [] or all("python module" in m for m in h.bins_missing())


def test_given_m80d_and_m80ctl_are_used_as_they_are(tmp_path, monkeypatch):
    monkeypatch.setenv("M80D", "/x/m80d")
    monkeypatch.setenv("M80CTL", "/x/m80ctl")
    assert SU.StoreHost(repo=str(fake_repo(tmp_path))).service_tools()[0] == "ok"


def test_the_build_command_runs_in_host(tmp_path):
    """build_service_tools with a fake cargo: the exact command line, in host/, output to the log, the stamp."""
    r = fake_repo(tmp_path)
    bindir = tmp_path / "bin"
    bindir.mkdir()
    cargo = bindir / "cargo"
    cargo.write_text("#!/bin/sh\necho \"cwd=$(pwd) args=$*\"\nmkdir -p target/release\n"
                     "for n in m80d m80ctl; do printf '#!/bin/sh\\n' > target/release/$n; chmod +x target/release/$n; "
                     "done\n")
    cargo.chmod(0o755)
    h = SU.StoreHost(repo=str(r))
    h.env["PATH"] = str(bindir) + os.pathsep + h.env.get("PATH", "")
    assert h.cargo() == str(cargo)
    log = tmp_path / "cargo-build.log"
    assert h.build_service_tools(h.cargo(), str(log)) == 0
    text = log.read_text()
    assert "cwd=%s args=build --release -p m80d -p m80ctl" % os.path.realpath(r / "host") in text.replace(
        str(r / "host"), os.path.realpath(r / "host"))
    assert (r / "host" / "target" / "release" / SU.STAMP).is_file()
    h.env.pop("M80D", None)
    h.env.pop("M80CTL", None)
    assert h.service_tools()[0] == "ok"


# ---- the wrappers ---------------------------------------------------------------------------------------------------

def test_the_scripts_folder():
    for name, module in (("update.sh", "hw_store_update.py"), ("release-firmware.sh", "hw_release.py")):
        p = os.path.join(REPO, "scripts", name)
        assert os.access(p, os.X_OK), name
        assert 'exec "$PY" "$repo/tools/hw/%s" "$@"' % module in open(p).read()


def test_scripts_update_sh_list_runs_on_the_real_store():
    """The real wrapper, on this checkout's store; --list reads files only and returns before any device code."""
    p = subprocess.run([os.path.join(REPO, "scripts", "update.sh"), "--list"], capture_output=True, text=True,
                       timeout=120, env=dict(os.environ, PY=sys.executable))
    assert p.returncode == 0, p.stdout + p.stderr
    store = os.path.join(REPO, "releases", "firmware")
    newest = max(os.listdir(store), key=lambda v: tuple(int(x) for x in v.split(".")))
    assert re.search(r"^  %s    build \S+   \(newest\)$" % re.escape(newest), p.stdout, re.M), p.stdout
    assert "0.2.0    build 19bfab45d36c244b-hw" in p.stdout
    assert "0.1.1    build 70e208be3c989358-hw" in p.stdout


def test_missing_python_modules_refuse_before_a_long_build(tmp_path):
    kb = StoreKeyboard(tmp_path, tools="missing")
    kb.bins_missing = lambda: ["m80d", "python module esptool (the repo's .venv)"]
    rc, out = kb.run([], version="0.2.0")
    assert rc == UP.EXIT_REFUSED and "python module esptool" in out and "uv pip install" in out
    assert not kb.did("cargo") and not kb.did("m80d-session.sh")


def test_an_unknown_installed_version_is_said_plainly(kb):
    kb.mode = "rom"                                                   # no link: the console is on the bus already
    rc, out = kb.run(["", "y"], expect="0.2.0")
    assert rc == UP.EXIT_UPDATED, out
    assert "On the keyboard now: not known (m80fw is not answering over USB)" in out
    assert "cannot say whether this one is older" in out
    assert "The keyboard is already in flash mode" in out and not kb.did("catch")



# ---- review fixes (2026-11-15) ----------------------------------------------------------------------------------------

def test_an_m80d_started_during_the_build_is_caught_before_the_link(tmp_path):
    kb = StoreKeyboard(tmp_path, tools="missing")
    real = kb.build_service_tools

    def build_while_the_app_starts(cargo, log_path):
        kb.owner_m80d = True                                          # the owner opened MASS80 Manager meanwhile
        return real(cargo, log_path)
    kb.build_service_tools = build_while_the_app_starts
    rc, out = kb.run([], version="0.2.0")
    assert rc == UP.EXIT_REFUSED and "an m80d is already running (4242 m80d)" in out
    assert kb.did("cargo") and not kb.did("m80d-session.sh") and kb.esptools == 0
    assert "not answering over USB" not in out and not kb.did("catch")


def test_the_way_back_names_only_another_version_in_the_store(tmp_path):
    kb = StoreKeyboard(tmp_path, installed="0.1.0")                   # 0.1.0 is not in the store
    kb.reset_starts_app = False
    rc, out = kb.run(["", "y"], expect="0.2.0")
    assert rc == UP.EXIT_STOP and "to go back" not in out
    kb2 = StoreKeyboard(tmp_path / "b", installed="0.2.0")             # the same version: no way "back" to it
    kb2.reset_starts_app = False
    rc, out = kb2.run(["", "y"], expect="0.2.0")
    assert rc == UP.EXIT_STOP and "to go back" not in out


# ---- after the write: still in flash mode, the replug, the bounded ending -- the owner's words ------------------------
# (2026-11-16 and 2026-11-19 on the unit: written and verified, then "STOP: the new m80fw did not link within 90 s")

STILL_FLASH = ("m80fw 0.2.0 is written and checked, but the keyboard stayed in flash mode and cannot leave it by itself. "
               "Unplug it, wait 5 seconds, plug it back in.")
WAITING = "Waiting for it to come back (up to 5 minutes)..."


def test_the_owners_normal_update_is_unchanged(kb):
    rc, out = kb.run(["", "y"], expect="0.2.0")
    assert rc == UP.EXIT_UPDATED, out
    lines = out.splitlines()
    assert lines[lines.index("Restarting the keyboard...") - 2:-1] == [
        "Checking the keyboard, then writing m80fw 0.2.0. Do not unplug the keyboard...",
        "  Written and checked (0 s).",
        "Restarting the keyboard...",
        "UPDATED: m80fw 0.2.0 (build %s-hw)" % elf_sha_for("0.2.0").hex()[:16]]
    assert len(kb.did("m80d-session.sh")) == 2 and kb.prompts == []


def test_the_owner_is_told_it_stayed_in_flash_mode_and_the_replug_links(kb):
    kb.reset_starts_app = False
    kb.replugs = [(10, 5, "app")]
    rc, out = kb.run(["", "y"], expect="0.2.0")
    assert rc == UP.EXIT_UPDATED, out
    assert lines_after_reset(out) == [STILL_FLASH, WAITING, "  The keyboard is back. Connecting...",
                                      "UPDATED: m80fw 0.2.0 (build %s-hw)" % elf_sha_for("0.2.0").hex()[:16]]
    assert kb.prompts == [kb.t_reset + UP.CONSOLE_SETTLE_S]           # said 6 s after the reset, not after 30 s


def test_the_owner_replugs_late(kb):
    kb.reset_starts_app = False
    kb.replugs = [(270, 5, "app")]                                    # four and a half minutes later
    rc, out = kb.run(["", "y"], expect="0.2.0")
    assert rc == UP.EXIT_UPDATED, out
    assert lines_after_reset(out)[:3] == [STILL_FLASH, WAITING, "  The keyboard is back. Connecting..."]


def test_the_owner_never_replugs_and_a_rerun_confirms_it(kb):
    """No replug within REPLUG_WAIT_S: NOT CONFIRMED YET, saying the image is written and checked and how to confirm
    it; after the replug, that re-run says UP TO DATE and writes nothing."""
    kb.reset_starts_app = False
    rc, out = kb.run(["", "y"], expect="0.2.0")
    assert rc == UP.EXIT_STOP, out
    assert lines_after_reset(out) == [
        STILL_FLASH, WAITING,
        "NOT CONFIRMED YET: m80fw 0.2.0 is written and checked, but the keyboard did not come back within 5 minutes",
        "  Next: unplug the keyboard, wait 5 seconds, plug it back in, then run scripts/update.sh 0.2.0 again to "
        "confirm it: it should say UP TO DATE (press Enter when it asks whether to write it again). If the screen stays "
        "dark, keep the log folder (the Log: line below); to go back, run scripts/update.sh 0.1.1"]
    assert "STOP" not in out and len(kb.did("hard-reset")) == 1
    assert kb.t - kb.t_reset <= UP.CONSOLE_SETTLE_S + UP.REPLUG_WAIT_S + 1
    kb.unplug()                                                       # the owner, later
    kb.plug_in()
    kb.sleep(2)
    rc, out = kb.run(["", ""], version="0.2.0")                       # Enter: do not write it again
    assert rc == UP.EXIT_UPDATED, out
    assert "UP TO DATE: m80fw 0.2.0 (build %s-hw). Nothing was changed." % elf_sha_for("0.2.0").hex()[:16] in out
    assert len(kb.did("hard-reset")) == 1


def test_a_rerun_line_names_the_chosen_version(tmp_path):
    """An interrupted downgrade re-run with Enter would install the newest: every STOP after the choice names it."""
    class Cut(FakeTool):
        def __init__(self, *a, **k):
            super().__init__(*a, **k)
            self.fail_write_after = 500
    kb = StoreKeyboard(tmp_path, installed="0.2.0")
    kb.tool_cls = Cut
    rc, out = kb.run(["0.1.1", "y", "y"], expect="0.1.1")
    assert rc == UP.EXIT_STOP and "do not unplug: run scripts/update.sh 0.1.1 again now" in out
    kb2 = StoreKeyboard(tmp_path / "b")
    kb2.owner_m80d = True
    rc, out = kb2.run([""])
    assert "then run scripts/update.sh 0.2.0 again" in out


def test_an_empty_app_slot_is_written_again(tmp_path):
    """After a write that did not finish, the slot has no app descriptor: the re-run goes on (flash-app's identity and
    boot-region checks still run) and says why."""
    kb = StoreKeyboard(tmp_path)
    kb.flash[0x10000:0x10000 + 0x2000] = b"\xff" * 0x2000
    kb.mode = "rom"                                                    # no app, no link: the console is there
    rc, out = kb.run(["", "y"], expect="0.2.0")
    assert rc == UP.EXIT_UPDATED, out
    assert "The keyboard has no working firmware (most likely an earlier write did not finish). Writing it again." \
        in out and app_written(kb)
    assert "nothing was written" not in out


def test_an_empty_app_slot_does_not_skip_the_identity_check(tmp_path):
    kb = StoreKeyboard(tmp_path)
    kb.flash[0x10000:0x10000 + 0x2000] = b"\xff" * 0x2000
    kb.mode = "rom"
    kb.mac = "aa:bb:cc:dd:ee:ff"
    rc, out = kb.run(["", "y"], expect="0.2.0")
    assert rc == UP.EXIT_STOP and "REFUSED: device MAC aa:bb:cc:dd:ee:ff" in out and not app_written(kb)


def test_an_unparseable_installed_version_asks_once_more(tmp_path):
    kb = StoreKeyboard(tmp_path, installed="0.3.0-dev")
    rc, out = kb.run(["", "y", "y"], expect="0.2.0")
    assert rc == UP.EXIT_UPDATED, out
    assert "The version on the keyboard (0.3.0-dev) is not a plain release number, so it cannot tell whether " \
        "m80fw 0.2.0 is older." in out
    assert kb.asked[1:] == ["Install m80fw 0.2.0 even if it is older? [y/N] ", "Install m80fw 0.2.0 now? [y/N] "]
    kb2 = StoreKeyboard(tmp_path / "b", installed="0.3.0-dev")
    rc, out = kb2.run(["", "n"], expect="0.2.0")
    assert rc == UP.EXIT_NOT_FLASHED and not app_written(kb2)


def test_missing_python_modules_refuse_before_usb_is_enumerated(tmp_path):
    kb = StoreKeyboard(tmp_path)
    kb.bins_missing = lambda: ["python module serial (the repo's .venv)"]
    rc, out = kb.run([], version="0.2.0")
    assert rc == UP.EXIT_REFUSED and "python module serial" in out and kb.port_looks == 0


def test_ctrl_c_stop_comes_before_the_log_line(kb):
    def interrupt(prompt):
        raise KeyboardInterrupt
    kb.ask = interrupt
    rc, out = kb.run()
    lines = out.splitlines()
    assert lines[-3:-1] == ["STOP: stopped with Ctrl-C.", "  Next: if it said writing, run scripts/update.sh again "
                            "now (the keyboard can always be written again); otherwise nothing was changed."]
    assert lines[-1].startswith("Log: ")


def test_the_writing_line_says_the_keyboard_is_checked_first(kb):
    rc, out = kb.run(["", "y"], expect="0.2.0")
    assert "Checking the keyboard, then writing m80fw 0.2.0. Do not unplug the keyboard..." in out
    assert "\nWriting m80fw" not in out


def test_the_build_ignores_a_redirected_target_and_survives_a_stamp_it_cannot_write(tmp_path):
    r = fake_repo(tmp_path)
    bindir = tmp_path / "bin"
    bindir.mkdir()
    cargo = bindir / "cargo"
    cargo.write_text("#!/bin/sh\necho \"args=$* target_env=${CARGO_TARGET_DIR:-unset} build_target=${CARGO_BUILD_TARGET:-unset}\"\n"
                     "mkdir -p target/release\n"
                     "for n in m80d m80ctl; do printf '#!/bin/sh\\n' > target/release/$n; chmod +x target/release/$n; "
                     "done\nmkdir -p target/release/" + SU.STAMP + "\n")             # a stamp path that cannot be written
    cargo.chmod(0o755)
    h = SU.StoreHost(repo=str(r))
    h.env.update(PATH=str(bindir) + os.pathsep + h.env.get("PATH", ""), CARGO_TARGET_DIR="/elsewhere",
                 CARGO_BUILD_TARGET="riscv32imac-unknown-none-elf")
    log = tmp_path / "cargo-build.log"
    assert h.build_service_tools(h.cargo(), str(log)) == 0
    text = log.read_text()
    assert "--target-dir %s" % (r / "host" / "target") in text and "target_env=unset build_target=unset" in text
    assert "could not write the stamp" in text
