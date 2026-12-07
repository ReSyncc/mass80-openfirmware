"""Stock vendor firmware: its USB CDC path on the emulated USB OTG controller.

CDC is not started at boot; the home tabview's last page (Wallpaper / Theme / Style Images / Start USB CDC / Start USB
MSC / Restart as JTAG) has a "Start USB CDC" button whose LV_EVENT_CLICKED callback (0x40012694) routes USB_OTG11 to
FSLS PHY 0 and installs TinyUSB with default descriptors (re/FINDINGS.md section 8).  The test finds the button
object by a tracepoint on the lv_obj_add_event_cb() call that registers that callback, swipes the tabview until the
button is on screen and taps it, like a user would.  ~3 minutes (the stock boot alone is ~2.5)."""
import json, os, struct, sys
import pytest
sys.path.insert(0, os.path.join(os.path.dirname(__file__), '..'))
from emu.harness import Mass80  # noqa: E402
from emu import soc  # noqa: E402
from usb_util import wait_until, LP_SYS_USB_CTRL, USJ_CONF0_RESET, USJ_PAD_ENABLE, usj_conf0  # noqa: E402

pytestmark = pytest.mark.skipif(not os.path.exists(soc.DEFAULT_FW), reason='stock firmware image not present')

ADD_CDC_BUTTON_CB_RET = 0x40015cb6        # right after lv_obj_add_event_cb(btn, start_usb_cdc_cb, CLICKED); s1 = btn


def _coords(m, obj): return struct.unpack('<4i', m.read(obj + 20, 16))          # lv_obj_t.coords (LVGL 9.2)


@pytest.fixture(scope='module')
def kb():
    k = Mass80()
    assert usj_conf0(k) == USJ_CONF0_RESET                               # silicon reset value (emu/periph/usj.py)
    btn = []
    k.m.tracepoint(ADD_CDC_BUTTON_CB_RET, lambda m: btn.append(m.reg('s1')))
    k.boot()
    k.cdc_button = btn[0]
    return k


def test_cdc_is_not_started_at_boot(kb):
    kb.run_ms(500)
    assert kb.usb.state == 'detached' and kb.usb.enumerations == 0
    assert not any('CDC started' in l for l in kb.lines)
    assert kb.m.usb_fs.fs_phy() == 1                                      # default routing until CDC is started


def test_start_usb_cdc_button_enumerates(kb):
    for _ in range(6):                                                    # tabview pages are 480 px wide
        x1, y1, x2, y2 = _coords(kb.m, kb.cdc_button)
        if 0 <= x1 and x2 < 480: break
        kb.swipe(440, 300, 40, 300, ms=200).run_ms(800)
    x1, y1, x2, y2 = _coords(kb.m, kb.cdc_button)
    assert 0 <= x1 and x2 < 480, 'settings page not reached'
    kb.tap((x1 + x2) // 2, (y1 + y2) // 2)
    wait_until(kb, lambda: kb.usb.cdc.configured or kb.usb.state == 'failed', 3000, 'stock CDC enumeration', step_ms=5)
    assert kb.usb.state == 'configured', kb.usb.events
    kb.wait_log(r'usb_cdc_driver: Line state changed on channel 0: DTR:1, RTS:1', timeout_ms=500)
    text = '\n'.join(kb.lines)
    assert 'home_tabview: CDC started successfully' in text and 'TinyUSB: TinyUSB Driver installed' in text
    assert kb.m.stop_reason is None and 'Guru Meditation' not in text
    assert kb.usb.dev is kb.m.usb_fs and kb.m.usb_fs.dma_mode()
    assert kb.m.usb_fs.fs_phy() == 0 and kb.usb.phy_warning is None     # stock routes OTG11 to the connector's PHY
    # ...by LP_SYS.USB_CTRL |= 1, |= 2, then USB_SERIAL_JTAG.CONF0 &= ~(1 << 14) (usb_pad_enable off, the other bits --
    # pull-up included -- untouched): the sequence firmware/components/board/board_usb.c reproduces
    assert kb.m.bus.shadow[LP_SYS_USB_CTRL] & 3 == 3
    assert usj_conf0(kb) == USJ_CONF0_RESET & ~USJ_PAD_ENABLE


def test_stock_descriptors(kb):
    d = kb.usb.desc
    dev = d['device']
    assert (dev['idVendor'], dev['idProduct'], dev['bcdDevice'], dev['bcdUSB']) == (0x303A, 0x4001, 0x0100, 0x0200)
    assert (dev['bDeviceClass'], dev['bDeviceSubClass'], dev['bDeviceProtocol'], dev['bMaxPacketSize0']) == (0xEF, 2, 1, 64)
    assert d['strings'] == {1: 'Espressif Systems', 2: 'Espressif Device', 3: '123456', 4: 'Espressif CDC Device'}
    c = d['config']
    assert (c['wTotalLength'], c['bmAttributes'], c['bMaxPower'], len(c['interfaces'])) == (75, 0xA0, 50, 2)
    eps = [(e['bEndpointAddress'], e['type'], e['wMaxPacketSize']) for i in c['interfaces'] for e in i['endpoints']]
    assert eps == [(0x81, 'interrupt', 8), (0x02, 'bulk', 64), (0x82, 'bulk', 64)]
    assert d['speed'] == 'fs' and d['probes'] == {'device_qualifier': 'STALL', 'ms_os_string': 'STALL'}


def test_stock_json_protocol_over_cdc(kb):
    """PC -> device JSON (re/FINDINGS.md section 4) reaches the vendor parser over the emulated USB link."""
    kb.usb.cdc.host_read()
    kb.usb.cdc.host_write(json.dumps({'action': 'get_time', 'time': '2026-11-12 10:41:05'}).encode())
    kb.wait_log(r'usb_cdc_driver: System time synchronized successfully', timeout_ms=3000)
    perf = {'action': 'get_performance', 'cpu_usage': 12, 'cpu_freq': 3200, 'cpu_freq_full': 4500, 'cpu_temp': 45,
            'memory_usage': 30, 'net_upload': 1, 'net_download': 2}
    kb.usb.cdc.host_write(json.dumps(perf).encode())
    kb.wait_log(r'usb_cdc_driver: Performance info updated successfully', timeout_ms=3000)
    assert any('Updated cpu_clock_label: 3200 MHz' in l for l in kb.lines)
    kb.run_ms(100)
    echo = kb.usb.cdc.host_read()                                         # the vendor build echoes what it parsed
    assert echo.startswith(b'[CDC-RX] (') and b'"action": "get_performance"' in echo
    assert kb.m.usb_fs.stats['toggle_err'] == 0 and kb.usb.toggle_errors == 0
