"""The owner's unit (vendor 0.13.4 from the real flash dump) with the theme auto-switch turned on, so that the vendor's
M-Panel contact reader runs: re/FINDINGS.md 10.2 (a), observed instead of read from the code.

On the unit itself `other_cfg/theme_auto_en` is 0 and the contacts are never read; here the value is set to 1 in the
dump's NVS partition, in memory only (tools/nvsdump.patch_int). The contacts are the board's (`kb.m.pogo`, bit n =
mux channel n); the emulated mux settles instantly. Skipped without the dump (see test_stock_0134.py). ~5 minutes.
"""
import os, sys
import pytest

sys.path.insert(0, os.path.dirname(__file__))
from test_stock_0134 import DUMP, INSN_NS, pytestmark  # noqa: E402,F401
from emu.harness import Mass80  # noqa: E402
from emu import soc  # noqa: E402
import nvsdump, hwtrace  # noqa: E402  (tools/ is on sys.path via test_stock_0134)

NVS = slice(0x9000, 0xF000)


def wait_new(kb, n, text, timeout_ms):
    """Run until a log line after index n contains text; returns it."""
    end = kb.m.time_ns + int(timeout_ms * 1e6)
    hit = lambda: next((l for l in kb.lines[n:] if text in l), None)
    r = kb.m.run(until=lambda: hit() is not None or kb.m.time_ns >= end, wall=1200)
    assert r is None, r
    assert hit() is not None, f'no {text!r} within {timeout_ms} ms:\n' + '\n'.join(kb.lines[-12:])
    return hit()


@pytest.fixture(scope='module')
def kb():
    img = bytearray(open(DUMP, 'rb').read())
    img[NVS] = nvsdump.patch_int(bytes(img[NVS]), 'other_cfg', 'theme_auto_en', 1)
    k = Mass80(flash_image=bytes(img), chip_rev=soc.REAL_UNIT_CHIP_REV, insn_ns=INSN_NS)
    k.m.pogo.set_value(0xFF)                 # nothing grounded: what 0.13.4 calls "no panel"
    k.trace = hwtrace.Trace(k)
    k.wait_log(r'Pogopin read task started', timeout_ms=30_000, wall=1800)
    k.t_task = k.ms
    k.wait_log(r'All pins 1, showing pin_none hint', timeout_ms=6000, wall=900)
    k.t_first = k.ms
    return k


def test_pins_are_configured_only_when_the_reader_starts(kb):
    ev = [(t, s.split('  <-')[0]) for t, s in kb.trace.events]
    sel = [t for t, s in ev if s == 'gpio_config(pins=[46, 47, 48] mode=output pull_up=0 pull_down=0 intr=0 hys=0)']
    dat = [t for t, s in ev if s == 'gpio_config(pins=[45] mode=input pull_up=0 pull_down=1 intr=0 hys=0)']
    assert len(sel) == 1 and len(dat) == 1 and sel[0] <= dat[0] <= kb.t_task
    assert any('Pogopin GPIO initialized: s0=46, s1=47, s2=48, mux=45' in l for l in kb.lines)
    ldo4 = next(t for t, s in ev if s.startswith('esp_ldo_acquire_channel(chan=4, 3300 mV'))
    assert ldo4 < dat[0] - 3000                                    # the SD card's LDO has long been on
    home = next(i for i, l in enumerate(kb.lines) if 'Home UI elements initialized' in l)
    assert any('Pogopin' in l for l in kb.lines[home:])           # started at the end of the home-UI build


def test_first_scan_three_seconds_after_start(kb):
    reads = [t for t, s in kb.trace.events if s.startswith('gpio_get_level(45)')]
    assert reads and 2990 <= reads[0] - kb.t_task <= 3100           # vTaskDelay(300) after "read task started"
    # one scan: select lines set for channel 0..7, a read each, 10 ms apart
    sets = [s.split('  <-')[0] for t, s in kb.trace.events
            if s.startswith(('gpio_set_level(46,', 'gpio_set_level(47,', 'gpio_set_level(48,')) and t > reads[0]]
    assert sets[:3] == ['gpio_set_level(46, 1)', 'gpio_set_level(47, 0)', 'gpio_set_level(48, 0)']   # channel 1
    gaps = [b - a for a, b in zip(reads, reads[1:8])]
    assert all(5 <= g <= 15 for g in gaps) and 65 <= sum(gaps) <= 75, gaps    # vTaskDelay(1) each: one 10 ms tick


def test_all_ones_means_no_panel(kb):
    assert any('Pogopin changed: 11111111' in l for l in kb.lines)
    # the first scan comes before the home UI has created its hint layer, so no image is shown for it (the hint
    # function returns silently without the layer); test_panel_removed_again shows the image path


def test_contact_5_low_selects_dark(kb):
    n = len(kb.lines)
    kb.m.pogo.set_value(0xDF)
    wait_new(kb, n, 'switching to dark theme', 2500)
    assert any('Pogopin changed: 11011111' in l for l in kb.lines[n:])


def test_contact_4_low_selects_snow_monster(kb):
    n = len(kb.lines)
    kb.m.pogo.set_value(0xEF)
    wait_new(kb, n, 'switching to snowMonster theme', 2500)
    assert any('Pogopin changed: 11101111' in l for l in kb.lines[n:])
    wait_new(kb, n, 'Touch controller reset complete', 8000)       # GPIO22 pulsed after the theme switch
    rst = [s.split('  <-')[0] for t, s in kb.trace.events if s.startswith('gpio_set_level(22,')]
    assert rst[-2:] == ['gpio_set_level(22, 0)', 'gpio_set_level(22, 1)']


def test_panel_removed_again(kb):
    n = len(kb.lines)
    kb.m.pogo.set_value(0xFF)
    wait_new(kb, n, 'All pins 1, showing pin_none hint', 8000)      # once the snowMonster switch has finished
    hint = wait_new(kb, n, 'Loading pogopin hint image: pin_none.bin', 10_000)     # after the theme switch settles
    assert kb.m.stop_reason is None, hint
