"""Safe mode's USB console after the link port has had the connector (docs/contracts/safemode "USB in safe mode").

On the unit's first flash (image flash-1): after `reboot --mode safe` the screen showed SAFE MODE but the Mac saw no
device at all; after a plain `reboot` the USB-Serial-JTAG console never appeared; `reboot --mode bootloader` booted
m80fw again. The emulator passed all of it, because it reset the USB peripherals with every chip reset and saw the
USB-Serial-JTAG (USJ) the moment its pad was on.

THE MODEL ENCODES A HYPOTHESIS BUILT ON THAT ONE HARDWARE OBSERVATION (emu/usbhost.py, emu/soc.py):
  * esp_restart() is a CPU reset: USB_OTG11 (TinyUSB's core) and the USJ keep running, with their clocks and the PHY
    mux (USB_KEEP_REGS); an RTC-domain reset rebuilds them; a power cycle is a disconnect.
  * The host's port sees a disconnect only if the line has no pull-up for at least one CPU quantum; a hand-over from
    one function to the other inside a quantum (flash-1's three register writes) is none: the port stays with the
    device it enumerated, the USJ is never enumerated (`usj_present` False) -- what the unit did.
  * The P4 ROM picks the boot mode from the latched straps only; a CPU reset does not latch them again, so
    FORCE_DOWNLOAD_BOOT + esp_restart() boots the app (the unit's `reboot --mode bootloader`). The flashing tool
    reaches the downloader with its own reset over an enumerated USJ (kb.esptool_reset()).
If the next hardware session contradicts it (e.g. the console still missing after this image's release + 1 s gap),
the model is what is wrong, not only the firmware.

M80_USB_FW / M80_TEST_FW run these against other images: flash-1's hw image fails
test_reboot_safe_has_a_usb_console and test_reboot_bootloader_*, its test image fails
test_crash_loop_after_the_link_port_has_a_usb_console."""
import os, re, sys
import pytest

sys.path.insert(0, os.path.dirname(__file__))
from m80fw_util import ROOT, Mass80, CONTROL, REBOOT, hello  # noqa: E402
from usb_util import HW_FW, usb_machine, wait_configured, wait_until, LP_SYS_USB_CTRL, usj_conf0  # noqa: E402
from test_m80fw_safemode import decision, in_safe_mode, armed, FLASH_MODE, START_NORMALLY  # noqa: E402

SM_USB_HOST_WAIT_MS = 3000          # components/safemode/include/safemode_core.h
from emu import soc  # noqa: E402

TEST_FW = os.environ.get('M80_TEST_FW') or os.path.join(ROOT, 'firmware', 'build-test', 'm80fw.bin')
requires_hw = pytest.mark.skipif(not os.path.exists(HW_FW), reason=f'{HW_FW} not built (firmware/build.sh hw)')
requires_test = pytest.mark.skipif(not os.path.exists(TEST_FW), reason=f'{TEST_FW} not built (firmware/build.sh test)')
USB_LINE = re.compile(r'safemode: USB at start-up: (\w+) \(USB_CTRL (\d), USJ CONF0 0x(\w+), OTG11 (on|off).*\) -> (.*)$')


def linked():
    """The hw build, booted, with its CDC link up and greeted: the connector is with USB_OTG11 (the link port)."""
    kb = wait_configured(usb_machine(sdcard='').boot(), 5000)
    hello(kb)
    assert not kb.usb.usj_present and kb.m.bus.shadow[LP_SYS_USB_CTRL] & 3 == 3
    return kb


def usb_lines(kb, after=0):
    return [USB_LINE.search(l).groups() for l in kb.lines[after:] if USB_LINE.search(l)]


def console_appears(kb, timeout_ms=5000):
    wait_until(kb, lambda: kb.usb.usj_present, timeout_ms, 'the USB-Serial-JTAG on the bus', step_ms=10)


def touch_ready(kb, timeout_ms=3000):
    """The safe-mode screen resets the touch controller (unless the finger check left it running): it reports
    nothing until it has started (~1.6 s on the unit, emu/periph/i2c.py READY_MS)."""
    wait_until(kb, lambda: kb.m.touch.scanning(), timeout_ms, 'the touch controller scanning', step_ms=10)


# ------------------------------------------------------------------------------------------------ the model
def test_model_hand_over_without_a_gap_is_no_disconnect():
    """Line model, no firmware running: the host follows the line only through a visible gap. The USJ's pad off is no
    gap (the unit, 0.1.1's Flash mode button): it keeps D+ pulled up and only stops answering."""
    m = soc.build(HW_FW if os.path.exists(HW_FW) else soc.DEFAULT_FW)
    h, u = m.usbhost, m.usj

    def run(ms):
        for _ in range(max(1, int(ms * 5))):
            m.time_ns += 200_000; h.tick()
    assert h.usj_present and h.port_dev is u                      # power-on: enumerated during the ROM
    h.board_phy = h.require_phy = 0
    b = u.bus_resets
    m.usj.write(0x18, 4, 0x0200)                                  # pad off, pull-up as it was: still connected ...
    run(1000)
    assert h.port_connected and h.disconnects == 0 and not h.usj_present   # ... but silent
    m.usj.write(0x18, 4, 0x4200)                                  # pad on: back, no new enumeration, no bus reset
    run(1)
    assert h.usj_present and u.bus_resets == b
    m.usj.write(0x18, 4, 0x4100)                                  # pull override, D+ pull-up off: the line is free ...
    run(0.2)                                                      # ... at a tick: a disconnect
    assert not h.port_connected and not h.usj_present and h.disconnects == 1
    m.usj.write(0x18, 4, 0x4200)                                  # back: a connect, debounce, bus reset
    run(200)
    assert h.usj_present and u.read(0x08, 4) & (1 << 9)           # INT_RAW USB_BUS_RESET
    assert u.read(0x08, 4) & (1 << 1) and u.read(0x24, 4) > 0     # SOFs, frame number
    # off and on again inside one quantum (no tick in between): the host notices nothing
    m.usj.write(0x18, 4, 0x4100); m.usj.write(0x18, 4, 0x4200)
    run(0.2)
    assert h.usj_present and h.disconnects == 1
    # connected with its pad off: the enumeration fails, the host tries again 2 s later
    m.usj.write(0x18, 4, 0x4100); run(0.2)
    m.usj.write(0x18, 4, 0x0200); run(500)
    assert h.port_connected and not h.usj_present and h.usj_enum_failures == 1 and h.disconnects == 2
    m.usj.write(0x18, 4, 0x4200); run(1000)
    assert not h.usj_present                                      # no attempt yet
    run(800)                                                      # 2 s after the failed attempt
    assert h.usj_present and h.usj_enum_failures == 1
    # the flashing tool's reset needs the enumerated USJ
    assert h.esptool_reset() and m.force_download_next


# ------------------------------------------------------------------------------------------------ requests
@requires_hw
def test_reboot_safe_has_a_usb_console():
    """`reboot --mode safe` from a boot whose link port had the connector: safe mode with the console on the bus."""
    kb = linked()
    assert kb.link_request(CONTROL, REBOOT, {'mode': 'safe'}) == {}
    r = kb.wait_reset(timeout_ms=2000)
    assert (r['kind'], r['reason'], r['download']) == ('cpu', 0x0C, False)
    n = len(kb.lines)
    left = [t for t, e in kb.usb.events if e == 'device detached (pull-up removed on USB_OTG11)']
    assert left and left[-1] <= r['ms'] + 1                               # the link port left before the restart
    in_safe_mode(kb, 'requested', after=n)
    console_appears(kb)
    assert [d['pid'] for d in kb.usb.devices()] == [0x1001]
    found, ctrl, conf0, otg, action = usb_lines(kb, n)[0]
    assert (found, otg) == ('released', 'off') and action.startswith('released, USB-Serial-JTAG attached')
    gap = int(re.search(r'attached (\d+) ms later', action).group(1))
    assert 1000 <= gap <= 1100
    kb.wait_log(r'USB: a host reset the console \d+ ms after it was attached', timeout_ms=3000)
    kb.wait_log(r'safe mode: USB console: back on the cable after 1\.0 s off, host connected', timeout_ms=3000)
    wait_until(kb, lambda: any('SAFE MODE (requested)' in l for l in kb.usb.usj_lines()), 3000,
               'the start-up lines again on the console, 1 s after the host reset it', step_ms=50)
    kb.run_ms(5000)
    assert kb.reset_count == 1 and kb.usb.usj_present                     # no layer (b): a host answered


@requires_hw
def test_reboot_bootloader_is_flash_mode_and_the_flashing_tool_gets_in():
    """`reboot --mode bootloader`: safe mode for flashing (no force-download restart: it cannot work on a CPU reset),
    and the flashing tool's own reset over the console reaches the ROM downloader."""
    kb = linked()
    assert kb.link_request(CONTROL, REBOOT, {'mode': 'bootloader'}) == {}
    r = kb.wait_reset(timeout_ms=2000)
    assert (r['kind'], r['download']) == ('cpu', False)
    n = len(kb.lines)
    in_safe_mode(kb, 'requested, flash mode', after=n)
    kb.wait_log(r'safemode: flash mode screen up', timeout_ms=5000)
    assert kb.m.bus.shadow.get(soc.LP_SYS_CTRL, 0) >> 2 & 1 == 0          # no force-download flag set
    console_appears(kb)
    assert kb.esptool_reset()
    r = kb.wait_reset(timeout_ms=1000, since=1)
    assert (r['kind'], r['reason'], r['download']) == ('system', 0x17, True)
    m = len(kb.lines)
    kb.run_ms(1000)
    assert kb.m.download_mode and len(kb.lines) == m                      # the ROM downloader, not the app
    assert kb.usb.usj_present                                             # still on the bus for the tool


@requires_hw
def test_reboot_bootloader_of_an_older_image_boots_the_app():
    """The model reproduces the unit: force-download flag + esp_restart() is a CPU reset, which never enters the
    downloader -- a direct register-level check, independent of which image runs."""
    kb = linked()
    kb.m.bus.shadow[soc.LP_SYS_CTRL] = kb.m.bus.shadow.get(soc.LP_SYS_CTRL, 0) | (1 << 2)
    kb.m.request_reset('cpu', 0x0C, 'test: esp_restart with FORCE_DOWNLOAD_BOOT set'); kb.m.apply_reset()
    assert not kb.m.download_mode and not kb.resets[-1]['download']
    n = len(kb.lines)
    d = decision(kb, after=n)
    assert d['reset'] == 'sw'                                             # the app runs
    kb.wait_log(r'USB at start-up(: .*;|, also:) stale force-download flag cleared', timeout_ms=3000)
    assert kb.m.bus.shadow.get(soc.LP_SYS_CTRL, 0) >> 2 & 1 == 0
    kb.m.request_reset('system', 0x03, 'test: a later core reset'); kb.m.apply_reset()
    assert not kb.m.download_mode                                         # ... cannot turn into download mode


@requires_hw
def test_normal_reboot_shows_the_console_during_start_up():
    """A plain `reboot`: the connector is released before the restart, so the console appears during the next
    start-up (the host enumerates the re-attached USB-Serial-JTAG) before the link port takes the connector again.
    The start-up lines printed before that enumeration are not on it (the unit, 0.1.1: "console appeared, 0 lines");
    they are in the link's log capture (logfwd), the normal start's log."""
    kb = linked()
    assert kb.link_request(CONTROL, REBOOT, {'mode': 'normal'}) == {}
    kb.wait_reset(timeout_ms=2000)
    n = len(kb.lines)
    console_appears(kb, timeout_ms=5000)
    wait_configured(kb, 6000)
    assert not kb.usb.usj_present
    assert any('safemode: USB at start-up: released' in l for l in kb.lines[n:])
    hello(kb)
    s = kb.link_get('dbg.safemode')
    assert s['usb']['found'] == 'released' and s['usb']['acted'] and s['usb']['layer'] == 'a'
    assert s['usb']['host_ms'] is not None and 1000 <= s['usb']['gap_ms'] <= 1100
    assert not any('SAFE MODE' in l for l in kb.lines[n:])


# ------------------------------------------------------------------------------------------------ crash loop
@requires_test
def test_crash_loop_after_the_link_port_has_a_usb_console():
    """Three crashes after the link port took the connector, no deliberate restart in between: safe mode on the
    4th boot takes the connector back itself."""
    kb = Mass80(TEST_FW, sdcard='', faults='firmware')
    kb.usb.board_phy = kb.usb.require_phy = 0
    kb.inject('after_usb', 'abort', count=3)
    in_safe_mode(kb, '3 failed starts', timeout_ms=40_000)
    found = [u[0] for u in usb_lines(kb)]
    assert found == ['power_on', 'link_port', 'link_port', 'link_port']   # each crash left it with USB_OTG11
    console_appears(kb)
    kb.run_ms(5000)
    assert kb.reset_count == 3 and kb.usb.usj_present
    assert any('SAFE MODE (3 failed starts)' in l for l in kb.usb.usj_lines())


# ------------------------------------------------------------------------------------------------ the buttons
@requires_hw
def test_flash_mode_button_changes_the_screen_only():
    """0.1.2 (the unit, 0.1.1): with the console already up, Flash mode only shows the flash-mode screen. 0.1.1 took
    the console off the bus (USJ pad off) for 1 s and waited for the host to reset it; the pad going off is no
    disconnect, so no reset came and layer (b) restarted 3 s later -- into SAFE MODE, not flash mode."""
    kb = linked()
    assert kb.link_request(CONTROL, REBOOT, {'mode': 'safe'}) == {}
    kb.wait_reset(timeout_ms=2000)
    kb.wait_log(r'safemode: safe mode screen up', timeout_ms=10_000)
    console_appears(kb)
    kb.wait_log(r'USB: a host reset the console \d+ ms after it was attached', timeout_ms=3000)
    touch_ready(kb)
    d0, b0 = kb.usb.disconnects, kb.m.usj.bus_resets
    kb.tap(*FLASH_MODE)
    kb.wait_log(r'safemode: flash mode screen up', timeout_ms=1000)
    kb.run_ms(SM_USB_HOST_WAIT_MS + 3000)                                 # past layer (b)'s watch
    assert kb.reset_count == 1                                            # no restart, no full reset
    assert kb.usb.disconnects == d0 and kb.m.usj.bus_resets == b0 and kb.usb.usj_present
    assert not any('one full reset' in l for l in kb.lines)
    assert any('Flash mode: the flash-mode screen; USB console unchanged (a host has it)' in l for l in kb.lines)
    assert kb.esptool_reset()                                             # the flashing tool gets in
    r = kb.wait_reset(timeout_ms=1000, since=1)
    assert r['download'] and kb.m.download_mode


@requires_hw
def test_layer_b_on_the_way_to_flash_mode_lands_in_flash_mode():
    """Flash mode tapped before any host has the console (here: the host never resets the re-attached USJ): the
    boot's own layer (b) watch goes on and its full reset comes back to the flash-mode screen, not to SAFE MODE."""
    kb = linked()
    kb.usb.usj_needs_full_reset = True
    assert kb.link_request(CONTROL, REBOOT, {'mode': 'safe'}) == {}
    kb.wait_reset(timeout_ms=2000)
    kb.wait_log(r'safemode: safe mode screen up', timeout_ms=10_000)
    touch_ready(kb)
    kb.tap(*FLASH_MODE)
    kb.wait_log(r'safemode: flash mode screen up', timeout_ms=1000)
    tapped = len(kb.lines)
    kb.wait_log(r'no host reset the console within 3000 ms: one full reset', timeout_ms=5000)
    r = kb.wait_reset(timeout_ms=3000, since=1)
    assert (r['kind'], r['reason']) == ('rtc', 0x10)
    n = len(kb.lines)
    d = decision(kb, after=n)
    assert (d['reset'], d['reason']) == ('wdt', 'requested')
    in_safe_mode(kb, 'requested, flash mode', after=n)
    kb.wait_log(r'safemode: flash mode screen up', timeout_ms=5000)
    console_appears(kb, timeout_ms=5000)
    assert any('this start follows layer (b)' in l for l in kb.lines[n:])
    kb.run_ms(5000)
    assert kb.reset_count == 2                                            # once, never again
    assert any('Flash mode: the flash-mode screen; USB console unchanged (no host yet)' in l
               for l in kb.lines[tapped - 3:n])


@requires_hw
def test_power_on_safe_mode_leaves_the_usb_untouched():
    kb = armed(usb_machine(sdcard='')).set_panel(False)
    in_safe_mode(kb, 'M-Panel removed')
    kb.run_ms(2000)
    assert usb_lines(kb)[0][0] == 'power_on' and usb_lines(kb)[0][4] == 'untouched'
    assert LP_SYS_USB_CTRL not in kb.m.bus.shadow and kb.usb.disconnects == 0
    assert kb.usb.usj_present and kb.usb.enumerations == 0
    kb.wait_log(r'safe mode: USB console: on the cable, host connected', timeout_ms=3000)


# ------------------------------------------------------------------------------------------------ layer (b)
@requires_hw
def test_layer_b_full_reset_when_the_console_does_not_come_back():
    """The alternative hypothesis: the USJ answers again only after an RTC-domain reset. Safe mode sees no host reset
    the re-attached console within 3 s and restarts once through the RTC watchdog's full reset, carrying its
    decision; that boot has the console and never escalates again."""
    kb = linked()
    kb.usb.usj_needs_full_reset = True
    assert kb.link_request(CONTROL, REBOOT, {'mode': 'safe'}) == {}
    kb.wait_reset(timeout_ms=2000)
    kb.wait_log(r'no host reset the console within 3000 ms: one full reset', timeout_ms=10_000)
    r = kb.wait_reset(timeout_ms=3000, since=1)
    assert (r['kind'], r['reason']) == ('rtc', 0x10)
    n = len(kb.lines)
    d = decision(kb, after=n)
    assert (d['reset'], d['record'], d['reason']) == ('wdt', 'kept', 'requested')
    in_safe_mode(kb, 'requested', after=n)
    console_appears(kb, timeout_ms=5000)
    assert usb_lines(kb, n)[0][4].endswith('after a full reset (layer b)')
    kb.wait_log(r'safe mode: USB console: on the cable after a full reset, host connected', timeout_ms=3000)
    kb.run_ms(8000)
    assert kb.reset_count == 2                                            # once, never again


@requires_hw
def test_layer_b_at_most_once_without_any_host():
    """No host at all (a charger): one full reset, then safe mode waits as it is."""
    kb = linked()
    assert kb.link_request(CONTROL, REBOOT, {'mode': 'bootloader'}) == {}
    kb.wait_reset(timeout_ms=2000)
    kb.usb.unplug()
    r = kb.wait_reset(timeout_ms=10_000, since=1)
    assert r['kind'] == 'rtc'
    n = len(kb.lines)
    in_safe_mode(kb, 'requested, flash mode', after=n)
    kb.run_ms(10_000)
    assert kb.reset_count == 2
    assert any('USB console: on the cable after a full reset, no host yet' in l for l in kb.lines[n:])
