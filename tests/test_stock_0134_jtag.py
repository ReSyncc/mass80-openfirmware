"""The owner's unit (vendor 0.13.4 from the real flash dump) in its "update mode" boot: NVS settings/startMode = "jtag".

That is the state Settings -> Enter Flash Mode -> Confirm leaves behind before it restarts (re/FINDINGS.md 10.2 e; the
dialog itself was exercised in the emulator while writing that section). Here the flag is put into the dump's NVS
partition directly (tools/nvsdump.patch_str, in memory only), so the test needs one boot instead of two: the firmware
keeps the USB-Serial-JTAG on the connector, sends its log there, never starts TinyUSB, and clears the flag again.
Skipped without the dump (see test_stock_0134.py). About 4 minutes.
"""
import os, sys
import pytest

sys.path.insert(0, os.path.dirname(__file__))
from test_stock_0134 import DUMP, INSN_NS, pytestmark  # noqa: E402,F401
from emu.harness import Mass80  # noqa: E402
from emu import soc  # noqa: E402
import nvsdump  # noqa: E402  (tools/ is on sys.path via test_stock_0134)

NVS = slice(0x9000, 0xF000)


def start_mode(flash):
    return next(v for _, ns, t, k, v, _ in nvsdump.entries(bytes(flash[NVS])) if k == 'startMode')


@pytest.fixture(scope='module')
def kb():
    img = bytearray(open(DUMP, 'rb').read())
    img[NVS] = nvsdump.patch_str(bytes(img[NVS]), 'settings', 'startMode', 'jtag')
    k = Mass80(flash_image=bytes(img), chip_rev=soc.REAL_UNIT_CHIP_REV, insn_ns=INSN_NS)
    assert start_mode(k.m.flash.data) == 'jtag'
    k.wait_log(r'startMode=jtag, keep USB-Serial-JTAG enabled', timeout_ms=5000, wall=600)
    k.m.run(until=lambda: any('Returned from app_main' in l for l in k.usb.usj_lines()) or k.ms > 30_000, wall=1800)
    k.run_ms(500)
    return k


def test_usb_serial_jtag_stays_and_carries_the_log(kb):
    assert kb.usb.usj_present
    assert [d['kind'] for d in kb.usb.devices()] == ['usb-serial-jtag']
    usj = '\n'.join(kb.usb.usj_lines())
    assert 'Log redirected to USB-Serial-JTAG' in usj and 'Returned from app_main' in usj, usj[-800:]
    assert not any('Returned from app_main' in l for l in kb.lines)        # nothing more on UART0 after the redirect
    assert kb.m.stop_reason is None and 'Guru Meditation' not in usj


def test_tinyusb_is_not_started(kb):
    assert kb.usb.state == 'detached' and kb.usb.enumerations == 0
    assert kb.m.bus.shadow.get(0x50110100, 0) & 3 == 1                    # USB_CTRL: sw_hw_usb_phy_sel=1, USJ on PHY 0
    assert kb.m.usj.reg[0x18] >> 14 & 1                                   # usb_pad_enable stays on


def test_flag_is_one_shot(kb):
    assert start_mode(kb.m.flash.data) == 'otg'
