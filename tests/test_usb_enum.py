"""m80fw hw build (firmware/build-hw) on the emulated USB OTG controller: PHY routing, enumeration by the virtual host
and the descriptors the firmware reports (esp_tinyusb default VID/PID/layout + the CONFIG_M80_LINK_USB_* identity).
The virtual host models the board strictly (usb_util.usb_machine): only a core routed to FSLS PHY 0 is seen."""
import os
import pytest
from m80fw_util import FW, Mass80, assert_healthy
from usb_util import (requires_hw_fw, boot_usb, usb_machine, usbd_state, control_sync, wait_until, fw_config,
                      LP_SYS_USB_CTRL, USJ_CONF0_RESET, USJ_PAD_ENABLE, usj_conf0)
from emu.usbhost import Stall, GET_DESCRIPTOR, GET_CONFIGURATION, GET_STATUS, CDC_GET_LINE_CODING

pytestmark = requires_hw_fw

MAC = bytes.fromhex('c4dd57a1b2c3')


def serial_for(mac):
    return fw_config('M80_LINK_USB_SERIAL_PREFIX', 'M80-') + mac.hex().upper()


@pytest.fixture(scope='module')
def kb():
    return boot_usb(mac=MAC)


def test_firmware_brings_up_usb_cdc_transport(kb):
    kb.wait_log(r'm80\.usb: host opened port \(DTR=1\)', timeout_ms=200)   # SET_CONTROL_LINE_STATE reached the app
    assert_healthy(kb)
    text = '\n'.join(kb.lines)
    assert 'TinyUSB: TinyUSB Driver installed' in text
    assert 'm80link: transport usb-cdc open' in text
    assert kb.link.name == 'usb-cdc'
    assert kb.usb.dev is kb.m.usb_fs                             # TinyUSB rhport 0 = the full-speed OTG11 core
    assert kb.m.usb_fs.dma_mode() == bool(fw_config('TINYUSB_MODE_DMA', True))   # buffer DMA unless built for slave mode
    assert kb.usb.enumerations == 1 and kb.usb.speed == 'fs'


def test_device_descriptor(kb):
    d = kb.usb.desc['device']
    assert (d['idVendor'], d['idProduct'], d['bcdDevice']) == (0x303A, 0x4001, 0x0100)
    assert d['bcdUSB'] == 0x0200 and d['bMaxPacketSize0'] == 64 and d['bNumConfigurations'] == 1
    assert (d['bDeviceClass'], d['bDeviceSubClass'], d['bDeviceProtocol']) == (0xEF, 2, 1)   # IAD composite
    s = kb.usb.desc['strings']
    assert kb.usb.desc['langid'] == 0x0409
    assert s[d['iManufacturer']] == fw_config('M80_LINK_USB_MANUFACTURER') == 'm80 open firmware'
    assert s[d['iProduct']] == fw_config('M80_LINK_USB_PRODUCT') == 'MASS80 Screen (m80fw)'
    assert s[d['iSerialNumber']] == serial_for(MAC) == 'M80-C4DD57A1B2C3'     # factory MAC from eFuse
    # distinct from what every esp_tinyusb default device -- the stock firmware included -- reports
    assert {s[d['iManufacturer']], s[d['iProduct']], s[d['iSerialNumber']]}.isdisjoint(
        {'Espressif Systems', 'Espressif Device', '123456'})
    assert any(f'serial {serial_for(MAC)}' in l for l in kb.lines)


def test_two_keyboards_have_different_serials(kb):
    """The serial comes from each chip's factory MAC, so a host can tell two keyboards apart (and recognise each
    one again: the same MAC gives the same serial on every boot)."""
    other_mac = bytes.fromhex('c4dd57a1b2c4')
    k2 = boot_usb(mac=other_mac)
    d, s = k2.usb.desc['device'], k2.usb.desc['strings']
    assert s[d['iSerialNumber']] == serial_for(other_mac) != kb.usb.desc['strings'][kb.usb.desc['device']['iSerialNumber']]
    assert (d['idVendor'], d['idProduct'], s[d['iProduct']]) == (0x303A, 0x4001, fw_config('M80_LINK_USB_PRODUCT'))


def test_configuration_descriptor_is_one_cdc_acm_function(kb):
    c = kb.usb.desc['config']
    assert c['wTotalLength'] == len(c['raw']) == 75
    assert (c['bConfigurationValue'], c['bmAttributes'], c['bMaxPower']) == (1, 0xA0, 50)   # bus powered, 100 mA
    assert c['iads'] == [{'bFirstInterface': 0, 'bInterfaceCount': 2, 'bFunctionClass': 2, 'bFunctionSubClass': 2,
                          'bFunctionProtocol': 0, 'iFunction': 0}]
    comm, data = c['interfaces']
    assert (comm['bInterfaceNumber'], comm['bInterfaceClass'], comm['bInterfaceSubClass']) == (0, 2, 2)
    assert kb.usb.desc['strings'][comm['iInterface']] == fw_config('M80_LINK_USB_INTERFACE') == 'M80 Link'
    assert [(e['bEndpointAddress'], e['type'], e['wMaxPacketSize']) for e in comm['endpoints']] == [(0x81, 'interrupt', 8)]
    assert (data['bInterfaceNumber'], data['bInterfaceClass']) == (1, 0x0A)
    assert sorted((e['bEndpointAddress'], e['type'], e['wMaxPacketSize']) for e in data['endpoints']) == \
        [(0x02, 'bulk', 64), (0x82, 'bulk', 64)]
    cdc = kb.usb.cdc
    assert (cdc.comm_itf, cdc.data_itf, cdc.ep_in, cdc.ep_out, cdc.ep_notif) == (0, 1, 2, 2, 1)


def test_full_speed_device_stalls_qualifier_and_ms_os_string(kb):
    """Windows-style probes during enumeration: both are unsupported on a FS TinyUSB device -> STALL, after which
    EP0 keeps working (the host continued to SET_CONFIGURATION)."""
    assert kb.usb.desc['probes'] == {'device_qualifier': 'STALL', 'ms_os_string': 'STALL'}
    assert kb.m.usb_fs.stats['stall'] >= 2


def test_tinyusb_state_and_device_registers(kb):
    st = usbd_state(kb)
    assert st == {'connected': True, 'addressed': True, 'suspended': False, 'cfg_num': 1, 'speed': 0}  # TUSB_SPEED_FULL
    dev = kb.m.usb_fs
    assert dev.r[0x800] >> 4 & 0x7F == kb.usb.desc['address'] == 1      # DCFG.DAD programmed by SET_ADDRESS
    assert dev.stats['toggle_err'] == 0 and kb.usb.toggle_errors == 0 and dev.stats['dma_err'] == 0


def test_standard_and_class_requests_after_enumeration(kb):
    assert control_sync(kb, 0x80, GET_CONFIGURATION, 0, 0, 1).result == b'\x01'
    assert control_sync(kb, 0x80, GET_STATUS, 0, 0, 2).result in (b'\x00\x00', b'\x01\x00', b'\x02\x00')
    lc = control_sync(kb, 0xA1, CDC_GET_LINE_CODING, 0, 0, 7).result
    assert lc == bytes.fromhex('00c2010000' '0008')                         # 115200 8N1 as set by the host
    bad = control_sync(kb, 0x80, 0x55, 0, 0, 4)                             # unknown standard request
    assert isinstance(bad.error, Stall)
    bad = control_sync(kb, 0x80, GET_DESCRIPTOR, 0x0300 | 9, 0x0409, 255)  # string index past the table
    assert isinstance(bad.error, Stall)
    again = control_sync(kb, 0x80, GET_DESCRIPTOR, 0x0100, 0, 18)           # EP0 recovered from the STALLs
    assert again.error is None and again.result[:2] == b'\x12\x01'
    assert_healthy(kb)


def test_otg11_routed_to_the_connector_phy(kb):
    """Same end state as the stock image's "Start USB CDC" (test_usb_stock.py): USB_OTG11 on FSLS PHY 0 (GPIO24/25,
    where the connector is [inferred]), USB-Serial-JTAG moved to PHY 1 with its pad function off, nothing else in
    USB_SERIAL_JTAG.CONF0 touched. The host is strict (require_phy=0), so enumeration itself proves the routing."""
    assert fw_config('M80_BOARD_USB_PHY0') is True
    assert kb.m.usb_fs.fs_phy() == 0 and kb.usb.require_phy == 0 and kb.usb.phy_warning is None
    assert kb.m.bus.shadow[LP_SYS_USB_CTRL] & 3 == 3                         # sw_hw_usb_phy_sel, sw_usb_phy_sel
    assert usj_conf0(kb) == USJ_CONF0_RESET & ~USJ_PAD_ENABLE                 # 0x0200
    text = '\n'.join(kb.lines)
    assert 'board.usb: USB_OTG11 -> FSLS PHY 0 (GPIO24/25)' in text
    assert text.index('board.usb: USB_OTG11 -> FSLS PHY 0') < text.index('TinyUSB: TinyUSB Driver installed')


def test_uart_build_leaves_usb_detached():
    """The emulator profile never initialises TinyUSB: no pull-up, no enumeration, link stays on UART1."""
    if not os.path.exists(FW): pytest.skip('firmware/build/m80fw.bin not built')
    u = Mass80(FW).boot()
    u.run_ms(300)
    assert u.usb.state == 'detached' and u.usb.dev is None and u.usb.enumerations == 0
    assert u.link.name == 'uart1'
    assert u.m.bus.shadow.get(LP_SYS_USB_CTRL, 0) == 0 and u.m.usb_fs.fs_phy() == 1    # PHY routing left alone
    assert not any('board.usb' in l or 'm80.usb' in l for l in u.lines)


def test_require_phy_refuses_misrouted_core():
    """The strict host model never sees a core routed to the other PHY: on a (hypothetical) board wired to PHY 1 the
    hw build, which routes USB_OTG11 to PHY 0, does not enumerate."""
    k = usb_machine(board_phy=1)
    k.boot()
    wait_until(k, lambda: k.m.time_ns > 1_200_000_000, 2000, 'time')
    assert k.usb.state == 'detached' and k.usb.enumerations == 0
    assert 'routed to FSLS PHY 0' in k.usb.phy_warning
