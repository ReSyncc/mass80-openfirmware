"""Safe mode (docs/contracts/safemode) in the emulator: the four triggers and their bounds, the safe-mode screen and its
two buttons, control.REBOOT safe / bootloader, control.INFO boot_count / reset_reason, boot confirmation, and -- on
the hw profile -- that safe mode leaves the USB-Serial-JTAG on the connector (the flashing tool's way in) while a
normal boot moves the connector to the CDC device.

Crash and hang injection (boot loop, watchdog resets) needs the test build: tests/test_m80fw_safemode_crash.py."""
import os, re, struct, sys
import pytest

sys.path.insert(0, os.path.dirname(__file__))
from m80fw_util import (FW, requires_fw, Mass80, LinkError, check_golden, CONTROL, INFO, REBOOT,  # noqa: E402
                        hello)
from usb_util import HW_FW, usb_machine, usj_conf0, LP_SYS_USB_CTRL, USJ_CONF0_RESET  # noqa: E402
from emu import soc  # noqa: E402

requires_hw = pytest.mark.skipif(not os.path.exists(HW_FW), reason='firmware/build-hw/m80fw.bin not built (firmware/build.sh hw)')

START_NORMALLY, FLASH_MODE = (240, 348), (240, 428)       # button centres (components/safemode/safemode_ui.c)
BOOT_LINE = r'safemode: boot: reset (\w+), record (\w+), failed starts (\d+)(.*) -> (\w+) \(M-Panel 0x(..), (\d+) ms; touch (\w+), (\d+) ms\)'
SM_MAGIC = 0x4D53384D


def machine(fw=FW, **kw):
    return Mass80(fw, sdcard='', **kw)


def armed(kb, panel=0xDF):
    """The M-Panel trigger is self-arming (docs/contracts/hw-align): it only fires on a unit where an earlier confirmed
    boot stored the id of the panel it saw. Store one, as such a boot would have (NVS safemode/panel_seen)."""
    return kb.nvs_set_u8('safemode', 'panel_seen', panel)


def decision(kb, after=0, timeout_ms=10_000):
    """Run until the next safe-mode decision line; returns its fields."""
    rx = re.compile(BOOT_LINE)
    def found():
        return next((m for m in (rx.search(l) for l in kb.lines[after:]) if m), None)
    kb.m.run(until=lambda: found() is not None or kb.m.time_ns > 60e9, wall=300)
    m = found()
    assert m, 'no safe-mode decision line:\n' + '\n'.join(kb.lines[-15:])
    g = m.groups()
    return {'reset': g[0], 'record': g[1], 'failed': int(g[2]), 'bypassed': 'checks skipped' in g[3], 'reason': g[4],
            'pogo': int(g[5], 16), 'panel_ms': int(g[6]), 'touch': g[7], 'touch_ms': int(g[8])}


def touch_ready(kb, timeout_ms=3000):
    """The safe-mode screen resets the touch controller unless the finger check left it running; it reports nothing
    until it has started (~1.6 s on the unit, emu/periph/i2c.py READY_MS). A tap before that is not seen."""
    end = kb.ms + timeout_ms
    while not kb.m.touch.scanning():
        assert kb.ms < end, 'the touch controller never started'
        kb.run_ms(10)


def safe_mode_text(kb):
    return [l for l in kb.lines if 'SAFE MODE (' in l]


def in_safe_mode(kb, why, after=0, timeout_ms=10_000):
    """Run until safe mode is entered for `why`; check that this boot (from its decision line on) did nothing a
    normal start-up does."""
    kb.wait_log(re.escape(f'SAFE MODE ({why})'), timeout_ms=timeout_ms)
    safe = max(i for i, l in enumerate(kb.lines) if f'SAFE MODE ({why})' in l)
    start = max([i for i, l in enumerate(kb.lines[:safe]) if 'safemode: boot:' in l] + [after])
    boot = kb.lines[start:]
    assert not any('main_task: Returned from app_main' in l for l in boot), 'normal start-up ran'
    assert not any(s in l for l in boot for s in ('settings: brightness', 'board.sd', 'vfs_fat', 'm80link: transport',
                                                  'board.usb')), 'safe mode touched NVS / the SD card / the link / the USB PHY'


def rtc_record(kb, boot_count, flags=0, entries=0):
    """A sealed safe-mode record, as the firmware would have left it (safemode_core.h layout)."""
    import zlib
    body = struct.pack('<IHHII', SM_MAGIC, 1, boot_count, flags, entries)
    kb.m.write(kb.m.sym_by_name['safemode_rtc'], body + struct.pack('<I', zlib.crc32(body)))


# ------------------------------------------------------------------------------------------------ normal boot
@requires_fw
def test_normal_boot_reports_and_confirms_after_30s():
    kb = machine().boot()
    d = decision(kb)
    assert (d['reset'], d['record'], d['failed'], d['reason'], d['pogo'], d['touch']) == \
        ('poweron', 'new', 0, 'none', 0xDF, 'no_finger')                     # the default board: a "dark" M-Panel
    assert d['panel_ms'] <= 20 + 2 * 10 + 20                               # well inside its bound
    # the finger window after a power-on (hw-fix2): no reset, the controller ready at once, the 1 s window
    assert 1000 <= d['touch_ms'] <= 1000 + 3 * 20 + 10
    hello(kb)
    info = kb.link_request(CONTROL, INFO)
    assert info['boot_count'] == 1 and info['reset_reason'] == 'poweron'     # this boot, not confirmed yet
    s = kb.link_get('dbg.safemode')
    assert (s['reason'], s['confirmed'], s['record_valid'], s['touch']) == ('none', False, False, 'no_finger')
    for task in ('link', 'UI'):      # (the link task starts before app_main returns: its line may be behind us)
        if not any(f'safemode: task watchdog: {task} task subscribed' in l for l in kb.lines):
            kb.wait_log(rf'safemode: task watchdog: {task} task subscribed')
    t = kb.ms
    kb.wait_log(r'safemode: boot confirmed', timeout_ms=40_000)
    assert 30_000 <= kb.ms < 31_000 and t < 30_000                           # 30 s after start-up, not before
    assert kb.link_request(CONTROL, INFO)['boot_count'] == 0
    assert kb.link_get('dbg.safemode')['confirmed'] is True
    assert kb.reset_count == 0 and not safe_mode_text(kb)


# ------------------------------------------------------------------------------------------------ panel removed
@requires_fw
def test_panel_removed_enters_safe_mode_and_stays():
    kb = armed(machine()).set_panel(False)                                    # armed unit, every contact high now
    d = decision(kb)
    assert (d['reason'], d['pogo'], d['touch'], d['touch_ms']) == ('panel_removed', 0xFF, 'not_checked', 0)
    assert 40 <= d['panel_ms'] <= 60                                          # 20 ms settling + 3 reads, 10 ms apart
    in_safe_mode(kb, 'M-Panel removed')
    kb.wait_log(r'safemode: safe mode screen up')
    kb.run_ms(500)
    check_golden(kb.image(), 'safemode_panel_removed')
    kb.run_ms(60_000)                                                         # never times out into a normal start
    assert kb.reset_count == 0 and len(safe_mode_text(kb)) == 1
    assert not any('Returned from app_main' in l for l in kb.lines)
    assert kb.m.uart1.reg.get(0x0C, 0) == 0                                   # no link (UART1 driver never installed)
    assert any('safe mode (M-Panel removed): waiting' in l for l in kb.lines)


@requires_fw
def test_panel_removed_with_dead_touch_and_failing_display():
    """The panel check needs neither: touch controller NACKing and an LCD that never answers (the DSI driver spins
    forever in the safe-mode display task) -- safe mode is entered and keeps running."""
    kb = armed(machine()).set_panel(False).set_touch_controller(False).set_display(False)
    in_safe_mode(kb, 'M-Panel removed')
    kb.run_ms(12_000)                                                         # > 2 x the task watchdog timeout
    assert kb.reset_count == 0 and kb.m.stop_reason is None
    assert not any('safe mode screen up' in l for l in kb.lines) and kb.m.panel.frames == 0
    assert any('the display did not come up within 2000 ms; continuing without it' in l for l in kb.lines)
    assert any('safe mode (M-Panel removed): waiting' in l for l in kb.lines)   # the loop is alive (every 10 s)


# ------------------------------------------------------------------------------------------------ finger held
@requires_fw
def test_finger_held_enters_safe_mode():
    kb = machine().touch_down(240, 240)                                       # held from power-on
    d = decision(kb)
    assert (d['reason'], d['touch']) == ('finger_held', 'held')
    assert 1500 <= d['touch_ms'] <= 1500 + 3 * 20 + 10        # power-on: no reset, valid at once, the 1.5 s hold
    kb.touch_up()
    in_safe_mode(kb, 'finger held')


@requires_fw
def test_finger_still_down_on_a_button_does_not_press_it():
    """Held over "Start normally" from power-on: safe mode comes up under the finger, and lifting it is no click."""
    kb = machine().touch_down(*START_NORMALLY)
    in_safe_mode(kb, 'finger held')
    kb.wait_log(r'safemode: safe mode screen up')
    kb.run_ms(500)
    kb.touch_up()
    kb.run_ms(1000)
    assert kb.reset_count == 0                                                # still in safe mode
    kb.tap(*START_NORMALLY)                                                   # a deliberate tap does work
    kb.wait_reset(timeout_ms=2000, since=0)
    assert kb.resets[0]['kind'] == 'cpu' and any('start normally: restarting' in l for l in kb.lines)


@requires_fw
def test_short_tap_boots_normally():
    kb = machine().touch_down(240, 240)
    kb.wait_log(r'main_task: Calling app_main', timeout_ms=5000)
    kb.run_ms(600)                                                            # lifted well before 1.5 s
    kb.touch_up()
    d = decision(kb)
    assert (d['reason'], d['touch']) == ('none', 'released')
    assert 500 <= d['touch_ms'] < 1500
    kb.wait_log(r'main_task: Returned from app_main')
    assert not safe_mode_text(kb)


@requires_fw
def test_absent_touch_controller_boots_normally_within_budget():
    kb = machine().set_touch_controller(False).boot()
    d = decision(kb)
    assert (d['reason'], d['touch']) == ('none', 'no_controller')
    assert d['touch_ms'] <= 10 + 100 + 2 * 20                                 # no answer within 100 ms of its reset
    assert any('touch init failed; continuing without touch' in l for l in kb.lines)
    assert not safe_mode_text(kb)


# ------------------------------------------------------------------------------------------------ requests, buttons
@requires_fw
def test_reboot_safe_then_start_normally_reaches_home():
    kb = armed(machine()).boot()
    hello(kb)
    assert kb.link_request(CONTROL, REBOOT, {'mode': 'safe'}) == {}
    kb.wait_log(r'reboot requested by host \(mode safe\)')
    r = kb.wait_reset(timeout_ms=2000)
    assert (r['kind'], r['reason'], r['download']) == ('cpu', 0x0C, False)
    n = len(kb.lines)
    d = decision(kb, after=n)
    assert (d['reset'], d['record'], d['failed'], d['reason']) == ('sw', 'kept', 0, 'requested')
    assert d['pogo'] == 0 and d['touch'] == 'not_checked'                    # later triggers not evaluated
    in_safe_mode(kb, 'requested', after=n)
    kb.wait_log(r'safemode: safe mode screen up')
    touch_ready(kb)
    kb.run_ms(300)
    n0 = kb.reset_count
    kb.tap(*START_NORMALLY)
    r = kb.wait_reset(timeout_ms=2000, since=n0)
    assert r['kind'] == 'cpu'
    n = len(kb.lines)
    d = decision(kb, after=n)
    assert d['bypassed'] and d['reason'] == 'none' and d['pogo'] == 0        # checks skipped for this boot
    kb.wait_log(r'ui: screen: home')
    kb.wait_log(r'main_task: Returned from app_main')
    hello(kb)
    info = kb.link_request(CONTROL, INFO)
    assert info['boot_count'] == 1 and info['reset_reason'] == 'sw'          # "resets the counter to 1, not 0"
    assert kb.link_get('dbg.safemode')['bypassed'] is True
    # only for that boot: the next boot (REBOOT normal) evaluates the triggers again
    kb.set_panel(False)
    assert kb.link_request(CONTROL, REBOOT, {'mode': 'normal'}) == {}
    kb.wait_reset(timeout_ms=2000)
    n = len(kb.lines)
    assert decision(kb, after=n)['reason'] == 'panel_removed'


@requires_fw
def test_reboot_bootloader_is_flash_mode():
    """REBOOT bootloader: safe mode for the flashing tool ("Asked for flash mode", the USB-Serial-JTAG on the
    connector); the tool's own reset gets the ROM downloader. (Before hw-fix1 it set the force-download flag and
    restarted -- on the unit that just booted m80fw again: a CPU reset never latches the boot straps.)"""
    kb = machine().boot()
    hello(kb)
    assert kb.link_request(CONTROL, REBOOT, {'mode': 'bootloader'}) == {}
    r = kb.wait_reset(timeout_ms=2000)
    assert (r['kind'], r['reason'], r['download']) == ('cpu', 0x0C, False)
    n = len(kb.lines)
    d = decision(kb, after=n)
    assert (d['reset'], d['reason']) == ('sw', 'requested')
    in_safe_mode(kb, 'requested, flash mode', after=n)
    kb.wait_log(r'safemode: flash mode screen up')
    kb.run_ms(500)
    assert kb.reset_count == 1 and kb.usb.usj_present
    assert kb.esptool_reset()                                                 # the flashing tool's reset
    r = kb.wait_reset(timeout_ms=1000, since=1)
    assert (r['kind'], r['download']) == ('system', True) and kb.m.download_mode
    m = len(kb.lines)
    kb.run_ms(1000)
    assert len(kb.lines) == m                                                 # the ROM downloader, not the app
    kb.power_cycle().boot()                                                   # a power cycle leaves it
    assert decision(kb, after=m)['reset'] == 'poweron'


@requires_fw
def test_flash_mode_button():
    """Flash mode: the flash-mode screen, nothing else (hw-fix2) -- no restart, the console as it was; safe mode
    stays. (0.1.1 took the console "off the bus" for 1 s here; on the unit that was no disconnect and led to layer
    (b)'s restart: tests/test_m80fw_safemode_usb.py test_flash_mode_button_changes_the_screen_only.)"""
    kb = armed(machine()).set_panel(False)
    in_safe_mode(kb, 'M-Panel removed')
    kb.wait_log(r'safemode: safe mode screen up')
    touch_ready(kb)
    kb.run_ms(300)
    kb.tap(*FLASH_MODE)
    kb.wait_log(r'safemode: flash mode screen up', timeout_ms=1000)          # the flash-mode screen, in place
    assert any('Flash mode: the flash-mode screen; USB console unchanged (a host has it)' in l for l in kb.lines)
    kb.run_ms(4000)
    assert kb.reset_count == 0 and kb.usb.usj_present and kb.usb.disconnects == 0
    assert not kb.m.bus.shadow.get(soc.LP_SYS_CTRL, 0) >> 2 & 1               # no force-download flag


# ------------------------------------------------------------------------------------------------ the RTC record
@requires_fw
def test_boot_loop_record_and_corruption():
    """The counter lives in RTC memory: 3 failed starts on record -> safe mode at the next (non power-on) boot; a
    corrupted record or a power cycle counts as zero. (Real crashes: tests/test_m80fw_safemode_crash.py.)"""
    kb = machine().boot()
    rtc_record(kb, boot_count=3)                                              # three unconfirmed boots behind it
    kb.m.request_reset('cpu', 0x0C, 'test: restart'); kb.m.apply_reset()
    n = len(kb.lines)
    d = decision(kb, after=n)
    assert (d['reset'], d['record'], d['failed'], d['reason']) == ('sw', 'kept', 3, 'boot_loop')
    in_safe_mode(kb, '3 failed starts', after=n)
    # corrupted (one byte flipped): treated as zero
    rtc_record(kb, boot_count=3)
    a = kb.m.sym_by_name['safemode_rtc'] + 6
    kb.m.write(a, bytes([kb.m.read(a, 1)[0] ^ 0x01]))
    kb.m.request_reset('cpu', 0x0C, 'test: restart'); kb.m.apply_reset()
    n = len(kb.lines)
    d = decision(kb, after=n)
    assert (d['record'], d['failed'], d['reason']) == ('new', 0, 'none')
    # intact but the power was off: zero as well
    kb.boot()
    rtc_record(kb, boot_count=5)
    a = kb.m.sym_by_name['safemode_rtc']
    keep = kb.m.read(a, 20)
    kb.power_cycle()
    kb.m.write(a, keep)                                                       # (RTC memory content after power-up)
    n = len(kb.lines)
    d = decision(kb, after=n)
    assert (d['reset'], d['record'], d['failed'], d['reason']) == ('poweron', 'new', 0, 'none')


# ------------------------------------------------------------------------------------------------ hw profile: USB
@requires_hw
def test_hw_safe_mode_keeps_usb_serial_jtag_and_no_cdc():
    kb = armed(usb_machine(sdcard='')).set_panel(False)
    in_safe_mode(kb, 'M-Panel removed')
    kb.run_ms(3000)
    assert LP_SYS_USB_CTRL not in kb.m.bus.shadow                             # PHY routing never written
    assert usj_conf0(kb) == USJ_CONF0_RESET
    assert kb.usb.usj_present and kb.usb.dev is None and kb.usb.enumerations == 0
    assert [d['kind'] for d in kb.usb.devices()] == ['usb-serial-jtag']
    assert kb.usb.devices()[0]['vid'] == 0x303A and kb.usb.devices()[0]['pid'] == 0x1001
    console = kb.usb.usj_lines()
    assert any('SAFE MODE (M-Panel removed)' in l for l in console)           # log output goes to it
    kb.run_ms(12_000)                                                         # watchdogs (panic profile) stay fed
    assert kb.reset_count == 0 and kb.usb.usj_present
    kb.tap(*FLASH_MODE)                                                       # "Flash mode": the screen only
    kb.wait_log(r'Flash mode: the flash-mode screen; USB console unchanged \(a host has it\)', timeout_ms=3000)
    kb.run_ms(4000)
    assert kb.reset_count == 0 and kb.usb.usj_present and kb.usb.disconnects == 0
    assert kb.esptool_reset()                                                 # and the flashing tool gets in
    r = kb.wait_reset(timeout_ms=1000, since=0)
    assert r['download'] and kb.m.download_mode and kb.usb.usj_present        # the ROM downloader, reachable


@requires_hw
def test_hw_safe_mode_survives_a_dead_display():
    kb = armed(usb_machine(sdcard='')).set_panel(False).set_display(False).set_touch_controller(False)
    in_safe_mode(kb, 'M-Panel removed')
    kb.run_ms(12_000)                                                         # > 2 x task watchdog timeout (panic)
    assert kb.reset_count == 0 and kb.usb.usj_present and kb.m.panel.frames == 0
    assert any('the display did not come up within 2000 ms' in l for l in kb.usb.usj_lines())
    assert any('waiting for the flashing tool' in l for l in kb.usb.usj_lines())


@requires_hw
def test_hw_normal_boot_cdc_instead_of_usb_serial_jtag():
    kb = usb_machine(sdcard='').boot()
    kb.run_ms(1500)
    assert kb.usb.state == 'configured' and not kb.usb.usj_present
    assert [d['kind'] for d in kb.usb.devices()] == ['otg'] and kb.usb.devices()[0]['cdc']
    ev = [e for _, e in kb.usb.events]
    assert ev[0] == 'USB-Serial-JTAG (303a:1001) attached' and 'USB-Serial-JTAG (303a:1001) detached' in ev
    assert ev.index('USB-Serial-JTAG (303a:1001) detached') < next(i for i, e in enumerate(ev) if e.startswith('device attached'))
    # the boot was decided while the USB-Serial-JTAG was still there, and logged over it
    assert any(re.search(BOOT_LINE, l) for l in kb.usb.usj_lines())


@requires_hw
def test_hw_bootloader_restart_puts_usb_serial_jtag_back():
    """After a normal boot moved the connector to USB_OTG11, REBOOT bootloader (over the CDC link) releases it before
    the restart (the CPU reset keeps LP_SYS.USB_CTRL and USB_OTG11 running) and the next boot attaches the
    USB-Serial-JTAG after a visible disconnect: the host enumerates it and the flashing tool reaches the downloader.
    (tests/test_m80fw_safemode_usb.py has the rest of this.)"""
    kb = usb_machine(sdcard='').boot()
    hello(kb)
    assert kb.m.bus.shadow[LP_SYS_USB_CTRL] & 3 == 3 and not kb.usb.usj_present
    assert kb.link_request(CONTROL, REBOOT, {'mode': 'bootloader'}) == {}
    r = kb.wait_reset(timeout_ms=2000)
    assert not r['download'] and not kb.m.download_mode
    kb.wait_log(r'SAFE MODE \(requested, flash mode\)', timeout_ms=5000)
    assert kb.m.bus.shadow[LP_SYS_USB_CTRL] & 2 == 0 and usj_conf0(kb) & (1 << 14)   # USJ -> PHY 0, pads on
    kb.wait_log(r'USB: a host reset the console \d+ ms after it was attached', timeout_ms=3000)
    kb.run_ms(100)                                    # (the host's first try came while its pad was still off)
    assert kb.usb.usj_present and [d['kind'] for d in kb.usb.devices()] == ['usb-serial-jtag']
    assert kb.esptool_reset()
    kb.wait_reset(timeout_ms=1000, since=1)
    assert kb.m.download_mode
