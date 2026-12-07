"""Hardware alignment (docs/contracts/hw-align), the parts that need the hw or the test profile:

  B7  the hw profile's flash runs at 40 MHz like the firmware on the owner's unit (vendor 0.13.4), and nothing sets
      CONFIG_BOOTLOADER_WDT_DISABLE_IN_USER_CODE (the build refuses it)
  B1  m80fw draws after every kind of chip reset -- power cycle, esp_restart, panic, watchdog -- on the emulator's
      ST7701 model, which stays blank unless it saw a reset pulse since the last chip reset (test build: firmware/build.sh
      test, crash / hang injection)
  B2/B3 on the hw profile: the USB CDC link still comes up although GPIO27 (a USB PHY 1 pad) is now the LCD reset

Each part skips itself when its image is not built."""
import os, re, sys
import pytest

sys.path.insert(0, os.path.dirname(__file__))
from m80fw_util import ROOT, Mass80, CONTROL, INFO, REBOOT, hello, assert_healthy  # noqa: E402
from usb_util import HW_FW, usb_machine  # noqa: E402
from emu.periph.usb_otg import USB_WRAP_OTG_CONF, USB_WRAP_PAD_ENABLE  # noqa: E402

TEST_FW = os.path.join(ROOT, 'firmware', 'build-test', 'm80fw.bin')
EMU_FW = os.path.join(ROOT, 'firmware', 'build', 'm80fw.bin')
VENDOR_APP = os.path.join(ROOT, 'third_party', 'device_dump', 'smartKeyboard_0.13.4_device.bin')
requires_hw = pytest.mark.skipif(not os.path.exists(HW_FW), reason='firmware/build-hw/m80fw.bin not built')
requires_test = pytest.mark.skipif(not os.path.exists(TEST_FW), reason='firmware/build-test/m80fw.bin not built')

# ESP image header byte 3: flash size (high nibble) | flash frequency (low nibble; ESP32-P4: 0x0 = 40 MHz, 0xF = 80 MHz)
FREQ_40M, FREQ_80M, SIZE_8MB = 0x0, 0xF, 0x3


def sdkconfig(build):
    path = os.path.join(ROOT, 'firmware', build, 'sdkconfig')
    return open(path).read() if os.path.exists(path) else None


def header_byte3(path):
    with open(path, 'rb') as f:
        h = f.read(8)
    assert h[0] == 0xE9
    return h[3]


# ------------------------------------------------------------------------------------------------- B7
@requires_hw
def test_b7_hw_flash_runs_at_40mhz_like_the_unit():
    cfg = sdkconfig('build-hw')
    assert 'CONFIG_ESPTOOLPY_FLASHFREQ_40M=y' in cfg and 'CONFIG_ESPTOOLPY_FLASHFREQ="40m"' in cfg
    b = header_byte3(HW_FW)
    assert (b >> 4, b & 0xF) == (SIZE_8MB, FREQ_40M)
    if os.path.exists(VENDOR_APP):                                   # the app from the owner's flash dump
        assert header_byte3(VENDOR_APP) == b
    if os.path.exists(EMU_FW):                                       # the emulator profile may keep 80 MHz
        assert header_byte3(EMU_FW) >> 4 == SIZE_8MB
    cfg = sdkconfig('build-test')
    if cfg: assert 'CONFIG_ESPTOOLPY_FLASHFREQ="40m"' in cfg          # the test profile is the hw profile + hooks


def test_b7_bootloader_wdt_disable_option_is_refused():
    for build in ('build', 'build-hw', 'build-test'):
        cfg = sdkconfig(build)
        if cfg is not None:
            assert 'CONFIG_BOOTLOADER_WDT_DISABLE_IN_USER_CODE=y' not in cfg, build
            assert 'CONFIG_BOOTLOADER_WDT_DISABLE_IN_USER_CODE' in cfg   # (the option exists and is off)
    for name in ('sdkconfig.defaults', 'sdkconfig.hw', 'sdkconfig.test'):
        text = open(os.path.join(ROOT, 'firmware', name)).read()
        assert not re.search(r'^CONFIG_BOOTLOADER_WDT_DISABLE_IN_USER_CODE=y', text, re.M), name
    # the build checks: CMake fails the configure step, the C file fails to compile
    cmake = open(os.path.join(ROOT, 'firmware', 'main', 'CMakeLists.txt')).read()
    assert re.search(r'if\(CONFIG_BOOTLOADER_WDT_DISABLE_IN_USER_CODE\)\s*\n\s*message\(FATAL_ERROR', cmake)
    c = open(os.path.join(ROOT, 'firmware', 'components', 'safemode', 'safemode_esp.c')).read()
    assert re.search(r'#if CONFIG_BOOTLOADER_WDT_DISABLE_IN_USER_CODE\s*\n#error', c)


# ------------------------------------------------------------------------------------------------- B1 across resets
def panel_drawing(kb):
    """This boot's panel (the model is rebuilt by every chip reset): one reset pulse, initialised, frames coming."""
    kb.wait_log(r'main_task: Returned from app_main', timeout_ms=30_000)
    kb.run_ms(400)
    p = kb.m.panel
    assert len(p.reset_pulses) == 1, p.reset_pulses
    low, high = p.reset_pulses[0]
    assert 10 <= high - low <= 11 and p.first_cmd_ms - high >= 120
    assert p.ready and p.display_on and p.frames > 0 and p.blank_reason is None
    return p


@requires_test
def test_b1_draws_after_power_cycle_esp_restart_panic_and_watchdog_reset():
    kb = Mass80(TEST_FW, sdcard='', faults='firmware')
    panel_drawing(kb)                                                # power-on
    hello(kb)
    assert kb.link_request(CONTROL, REBOOT, {'mode': 'normal'}) == {}
    r = kb.wait_reset(timeout_ms=3000)                               # esp_restart()
    assert (r['kind'], r['reason']) == ('cpu', 0x0C)
    panel_drawing(kb)
    kb.inject('ui_task', 'abort', count=1)                           # a panic in normal operation
    kb.wait_log(r'debug hook: abort at stage 5', timeout_ms=5000)
    kb.wait_reset(timeout_ms=5000)
    panel_drawing(kb)
    hello(kb)
    assert kb.link_request(CONTROL, INFO)['reset_reason'] == 'panic'
    kb.inject('link_task', 'hang_irq_off', count=1)                  # a hang only a watchdog can end
    kb.wait_log(r'debug hook: hang, interrupts off at stage 4', timeout_ms=5000)
    kb.wait_reset(timeout_ms=15_000)
    panel_drawing(kb)
    hello(kb)
    assert kb.link_request(CONTROL, INFO)['reset_reason'] in ('int_wdt', 'wdt')
    kb.power_cycle()
    panel_drawing(kb)
    assert kb.reset_count == 4
    assert not any('[emu] ST7701' in l for l in kb.lines)            # never an init table without a reset before it


# ------------------------------------------------------------------------------------------------- hw profile
@requires_hw
def test_hw_normal_boot_with_lcd_and_touch_resets_still_brings_up_cdc():
    """GPIO27 (FSLS PHY 1's D+) is configured as the LCD reset before TinyUSB starts -- the vendor's order, which
    clears USB_WRAP's pad enable until TinyUSB's PHY set-up turns it on again -- and the CDC link comes up."""
    kb = usb_machine(sdcard='').boot()
    kb.run_ms(1500)
    assert kb.usb.state == 'configured' and not kb.usb.usj_present
    assert kb.m.bus.shadow[USB_WRAP_OTG_CONF] & USB_WRAP_PAD_ENABLE          # TinyUSB's PHY set-up turned it on again
    hello(kb)
    info = kb.link_request(CONTROL, INFO)
    assert info['panel'] == {'early': 0xDF, 'late': None, 'seen': None, 'armed': False}
    assert kb.m.panel.ready and kb.m.gpio.driven(27) == 1 and kb.m.gpio.driven(20) == 0
    assert kb.m.touch.reset_pulses == [] and kb.m.ledc.freq_hz(0) == 5000   # power-on: running, never reset
    # the wake from a DCS sleep pulses GPIO27 again -- without configuring the pin again, which would clear the pad
    # enable of the OTG core that now carries the link
    attached = sum('device attached' in e for _, e in kb.usb.events)
    assert kb.link_set('dbg.panel_sleep', {'on': True}) == {}
    kb.link_event(6, 1, {'state': 'display_off', 'idle_s': 0})
    kb.run_ms(3000)
    kb.link_event(6, 1, {'state': 'active', 'idle_s': 0})
    kb.run_ms(1500)
    assert len(kb.m.panel.reset_pulses) == 2 and kb.m.panel.ready
    assert kb.usb.state == 'configured' and sum('device attached' in e for _, e in kb.usb.events) == attached
    assert kb.link_request(CONTROL, INFO)['uptime_ms'] > 0
    assert_healthy(kb)
