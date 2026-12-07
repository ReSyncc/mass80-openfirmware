"""The owner's unit in the emulator: vendor app smartKeyboard 0.13.4 (ESP-IDF v5.5.3) booted from the real 8 MB flash
dump (its bootloader is not run, its partition table, NVS and factory app are used as read), on an ESP32-P4 v1.3.

The dump is private and untracked: it is looked up in $M80_FLASH_DUMP, then third_party/device_dump/ of this checkout,
then of the main checkout this worktree belongs to; without it the module is skipped. The vendor SD-card themes
(build/sdcard.img) are needed as well, as for the other stock tests.

One boot is shared by the module (about 3-4 minutes); each test only adds a little virtual time. The hardware
bring-up asserted here is what re/FINDINGS.md section 10 reports (observed in emulation): it is recorded by
tools/hwtrace.py hooks installed before the first instruction runs.
"""
import os, subprocess, sys
import pytest

sys.path.insert(0, os.path.dirname(__file__))
from m80fw_util import ROOT, check_golden  # noqa: E402
sys.path.insert(0, os.path.join(ROOT, 'tools'))
from emu.harness import Mass80  # noqa: E402
from emu import soc  # noqa: E402
from emu.flash import parse_partition_table, PARTITIONS  # noqa: E402
import hwtrace  # noqa: E402

DUMP_NAME = 'third_party/device_dump/mass80-flash-dump-A.bin'
APP_SHA256 = 'a2005a2d4094d705d663697dd19307005fd0afd5ad4dd4e4ab694e119f333a14'   # the factory app in the dump
INSN_NS = 3          # 333 MIPS virtual: this build's start-up work then fits its own watchdog / lock timeouts


def find_dump():
    cands = [os.environ.get('M80_FLASH_DUMP'), os.path.join(ROOT, DUMP_NAME)]
    try:   # a worktree: the main checkout is the parent of the common .git directory
        common = subprocess.run(['git', '-C', ROOT, 'rev-parse', '--path-format=absolute', '--git-common-dir'],
                                capture_output=True, text=True, timeout=10).stdout.strip()
        if common: cands.append(os.path.join(os.path.dirname(common), DUMP_NAME))
    except (OSError, subprocess.SubprocessError):
        pass
    return next((c for c in cands if c and os.path.isfile(c) and os.path.getsize(c) == 8 * 1024 * 1024), None)


DUMP = find_dump()
pytestmark = [pytest.mark.skipif(DUMP is None, reason='flash dump of the real unit not present (M80_FLASH_DUMP)'),
              pytest.mark.skipif(not os.path.exists(os.path.join(ROOT, 'build/sdcard.img')), reason='no SD image')]


def boot_unit(**kw):
    return Mass80(flash_image=DUMP, chip_rev=soc.REAL_UNIT_CHIP_REV, insn_ns=INSN_NS, **kw)


@pytest.fixture(scope='module')
def kb():
    k = boot_unit()
    k.trace = hwtrace.Trace(k)
    k.boot(wall=1800)
    k.run_ms(1500)            # the first frames of the home page
    return k


def text(kb): return '\n'.join(kb.lines)


# ------------------------------------------------------------------------------------------------- boot
def test_boots_the_dumped_app_from_its_own_partition_table(kb):
    import hashlib
    fl = kb.m.flash
    assert parse_partition_table(fl.data) == [p for p in PARTITIONS]      # the unit's table is the vendor table
    assert fl.app_offset == 0x10000
    assert hashlib.sha256(kb.m.img.raw).hexdigest() == APP_SHA256
    t = text(kb)
    for s in ('App version:      0.13.4', 'ESP-IDF:          v5.5.3', 'Chip rev:         v1.3',
              "Found partition 'coredump' @ 610000", 'esp_psram: Found 32MB PSRAM device', 'esp_psram: Speed: 200MHz',
              'startMode=otg, CDC will auto-start after UI init', 'LCD initialization completed',
              'SD card mounted at /sdcard', 'Touch FT5x06 initialized', 'Home page loaded',
              'USB CDC auto-started successfully', 'main_task: Returned from app_main()'):
        assert s in t, s
    assert 'Guru Meditation' not in t and 'abort()' not in t and kb.m.stop_reason is None
    assert kb.reset_count == 0


def test_reads_settings_from_the_real_nvs(kb):
    # the NVS partition is the unit's: an erased one would make the firmware log "startMode read failed"; the unit has
    # the theme auto-switch off, so the pogo contacts are never read (re/FINDINGS.md 10.2 a)
    t = text(kb)
    assert 'startMode read failed' not in t
    assert 'Pogopin task skipped (theme auto switch disabled)' in t
    assert not any(s.startswith('gpio_config(pins=[46, 47, 48]') for _, s in kb.trace.events)


def test_deterministic_start():
    a = boot_unit().wait_log(r'Calling app_main')
    b = boot_unit().wait_log(r'Calling app_main')
    assert a.m.insn_count == b.m.insn_count and a.lines == b.lines


# ------------------------------------------------------------------------------------------------- display
def test_panel_bring_up(kb):
    ev = [s for _, s in kb.trace.events]
    assert any(s.startswith('esp_ldo_acquire_channel(chan=3, 2500 mV') for s in ev)          # MIPI D-PHY supply
    assert any('esp_lcd_new_dsi_bus(bus_id=0 num_data_lanes=2' in s and 'lane_bit_rate_mbps=500 ' in s for s in ev)
    dpi = next(s for s in ev if s.startswith('esp_lcd_new_panel_dpi('))
    for f in ('dpi_clock_freq_mhz=20 ', 'pixel_format=2 ', 'num_fbs=3 ', 'h/v=480/480 ', 'hsync=10 ', 'hbp=20 ',
              'hfp=30 ', 'vsync=10 ', 'vbp=30 ', 'vfp=30 '):
        assert f in dpi, (f, dpi)
    # LCD reset = GPIO27, active low, driven by the esp_lcd_st7701 driver (reset_gpio_num = 27)
    rst = [(t, s) for t, s in kb.trace.events if s.startswith('gpio_set_level(27,')]
    assert [s.split('<-')[0].strip() for _, s in rst] == ['gpio_set_level(27, 0)', 'gpio_set_level(27, 1)']
    first_dcs = min(t for t, _, _ in kb.m.panel.commands)
    assert 0 < rst[1][0] - rst[0][0] <= 10.5 and 100 <= first_dcs - rst[1][0] <= 130


def test_vendor_init_table_differs_from_march_build_in_one_command(kb):
    import json
    march = [(c['dt'], bytes.fromhex(c['data'])) for c in json.load(open(os.path.join(ROOT, 're/st7701_init_capture.json')))]
    now = [(dt, d) for _, dt, d in kb.m.panel.commands]
    assert len(now) == 46 and len(march) == 50
    assert now[:43] == march[:43]
    assert march[43] == (0x39, bytes([0x44, 0x00, 0x77])) and now[43] == (0x39, bytes([0x44, 0x00, 0xC8]))  # tear scanline
    assert now[44:] == march[44:46] == [(0x05, b'\x29'), (0x05, b'\x29')]       # display on (table), display on (app)
    assert [d[:1] for _, d in march[46:]] == [b'\xFF', b'\xC7', b'\xFF', b'\x36']     # March only: mirror + MADCTL


def test_backlight(kb):
    t = next(s for _, s in kb.trace.events if s.startswith('ledc_timer_config('))
    assert 'duty_resolution=13 bits' in t and 'freq=5000 Hz' in t
    c = next(s for _, s in kb.trace.events if s.startswith('ledc_channel_config('))
    assert 'gpio=23 ' in c and 'channel=0 ' in c and 'flags=0x0 ' in c                       # not inverted
    assert kb.m.ledc.duty(0) == 8191 and kb.m.ledc.resolution_bits(0) == 13


def test_renders_the_home_page(kb):
    p = kb.m.panel
    assert p.display_on and p.frames > 60 and p.error is None
    assert kb.m.dma2d.jpeg_frames > 0 and kb.m.dma2d.jpeg_errors == 0       # the MJPEG wallpaper, via the JPEG path
    img = kb.image()
    import numpy as np
    px = np.asarray(img)
    assert img.size == (480, 480) and px.std() > 20                         # the grey wallpaper, not a flat colour
    assert len(np.unique(px.reshape(-1, 3), axis=0)) > 64
    check_golden(img, 'stock_0134_home', max_mean=6.0, max_frac=0.08)       # the wallpaper is animated


# ------------------------------------------------------------------------------------------------- touch
def test_touch_controller_bring_up(kb):
    ev = [s for _, s in kb.trace.events]
    assert any('i2c_param_config(port=0 mode=1 sda=7 scl=8 sda_pullup=1 scl_pullup=1 clk_speed=400000 Hz' in s for s in ev)
    assert any(s.startswith('gpio_config(pins=[21] mode=input pull_up=0 pull_down=0 intr=2') for s in ev)  # INT, falling
    rst = [s.split('<-')[0].strip() for s in ev if s.startswith('gpio_set_level(22,')]
    assert rst[:2] == ['gpio_set_level(22, 0)', 'gpio_set_level(22, 1)']                    # touch reset, active low
    # esp_lcd_touch_ft5x06's init writes (thresholds and report periods)
    r = kb.m.touch.regs
    assert bytes(r[0x80:0x8A]) == bytes([70, 60, 16, 60, 10, 20, 0, 2, 12, 40])


def test_touch_switches_tabs(kb):
    n = len(kb.lines)
    before = kb.image()
    kb.tap(213, 438)                     # dock: settings
    kb.run_ms(1500)
    new = kb.lines[n:]
    assert any('Nav button clicked: switching to tab 5 (Settings)' in l for l in new), new[-10:]
    from m80fw_util import image_diff
    assert image_diff(before, kb.image())[1] > 0.3        # the settings list replaced the wallpaper


# ------------------------------------------------------------------------------------------------- USB / power
def test_usb_cdc_starts_on_its_own(kb):
    assert kb.usb.state == 'configured' and kb.m.usb_fs.fs_phy() == 0
    d = kb.usb.desc
    dev = d['device']
    assert (dev['idVendor'], dev['idProduct'], dev['bcdDevice'], dev['bcdUSB']) == (0x303A, 0x4003, 0x0100, 0x0200)
    assert d['strings'] == {1: 'Espressif Systems', 2: 'Espressif Device', 3: '123456'}
    c = d['config']
    assert (c['wTotalLength'], c['bmAttributes'], c['bMaxPower'], c['bNumInterfaces']) == (75, 0xC0, 50, 2)
    eps = [(e['bEndpointAddress'], e['type'], e['wMaxPacketSize']) for i in c['interfaces'] for e in i['endpoints']]
    assert eps == [(0x81, 'interrupt', 8), (0x02, 'bulk', 64), (0x82, 'bulk', 64)]
    # PHY switch (OTG11 -> FSLS PHY 0, USJ pads off, pull-up bit kept), then TinyUSB -- after the UI is up
    usb = [s for _, s in kb.trace.events if s.startswith(('LP_SYS.USB_CTRL', 'USB_SERIAL_JTAG.CONF0', 'tinyusb'))]
    assert usb[:3] == ['LP_SYS.USB_CTRL = 0x1 (sw_hw_usb_phy_sel=1 sw_usb_phy_sel=0)',
                       'LP_SYS.USB_CTRL = 0x3 (sw_hw_usb_phy_sel=1 sw_usb_phy_sel=1)',
                       'USB_SERIAL_JTAG.CONF0 = 0x200 (usb_pad_enable=0 dp_pullup=1)']
    assert usb[3].startswith('tinyusb_driver_install(')
    t_switch = next(t for t, s in kb.trace.events if s.startswith('LP_SYS.USB_CTRL'))
    t_home = next(i for i, l in enumerate(kb.lines) if 'Home page loaded' in l)
    assert t_switch > 5000 and t_home < next(i for i, l in enumerate(kb.lines) if 'USB CDC auto-started' in l)


def test_host_disconnect_turns_the_backlight_off(kb):
    """DTR dropped (the host app closed the port) -> backlight duty 0; DTR back -> the previous brightness."""
    n = len(kb.lines)
    kb.usb.cdc.set_control_line_state(dtr=False, rts=False)
    kb.run_ms(600)
    assert any('Host disconnected, forcing screen off' in l for l in kb.lines[n:])
    assert kb.m.ledc.duty(0) == 0
    assert all(d[:1] not in (b'\x28', b'\x10') for _, _, d in kb.m.panel.commands)        # no DCS display-off / sleep
    kb.usb.cdc.set_control_line_state(dtr=True, rts=True)
    kb.run_ms(600)
    assert any('Host reconnected, restoring screen' in l for l in kb.lines[n:])
    assert kb.m.ledc.duty(0) in (8190, 8191)          # 100 % through the brightness map: 1228 + 100 * 69.6
