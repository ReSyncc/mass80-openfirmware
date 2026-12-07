"""Shared helpers for the USB tests (tests/test_usb_*.py): m80fw's hardware profile (firmware/build-hw, M80 Link over
TinyUSB CDC-ACM on the full-speed OTG core) talking to the virtual USB host in emu/usbhost.py."""
import functools, json, os, struct
import pytest
from m80fw_util import ROOT, Mass80, m80link, CONTROL, PING  # noqa: F401  (re-exported for the tests)

# M80_USB_FW runs the USB tests against another USB build, e.g. a TinyUSB slave-mode variant
# (CONFIG_TINYUSB_MODE_SLAVE=y) to exercise the controller model's FIFO path with the real driver.
HW_FW = os.path.abspath(os.environ.get('M80_USB_FW') or os.path.join(ROOT, 'firmware', 'build-hw', 'm80fw.bin'))
HW_ELF = os.path.splitext(HW_FW)[0] + '.elf'

# PHY routing registers (ESP32-P4): LP_SYS.USB_CTRL bit0 sw_hw_usb_phy_sel, bit1 sw_usb_phy_sel;
# USB_SERIAL_JTAG.CONF0 bit14 usb_pad_enable (silicon reset value 0x4200: pad enabled, dp_pullup set), modelled by
# emu/periph/usj.py (usj_conf0() reads it).
LP_SYS_USB_CTRL = 0x50110100
USJ_CONF0, USJ_CONF0_RESET, USJ_PAD_ENABLE = 0x500D2018, 0x4200, 1 << 14


def usj_conf0(kb):
    """USB_SERIAL_JTAG.CONF0 as the firmware left it."""
    return kb.m.usj.reg[USJ_CONF0 & 0xFFF]
# eFuse BLK1 words holding the factory MAC (EFUSE_RD_MAC_SYS_0/1): mac[2..5] in word 0, mac[0..1] in word 1 [15:0].
EFUSE_RD_MAC_SYS_0, EFUSE_RD_MAC_SYS_1 = 0x5012D044, 0x5012D048


def fw_config(key, default=None):
    """A Kconfig value of the USB build under test (from <build>/config/sdkconfig.json)."""
    try:
        with open(os.path.join(os.path.dirname(HW_FW), 'config', 'sdkconfig.json')) as f:
            return json.load(f).get(key, default)
    except FileNotFoundError:
        return default

requires_hw_fw = pytest.mark.skipif(not os.path.exists(HW_FW),
                                    reason='firmware/build-hw/m80fw.bin not built (firmware/build.sh hw)')


def wait_until(kb, cond, timeout_ms=3000, what='condition', step_ms=1):
    """Run the machine until cond() is true (checked every step_ms of virtual time)."""
    end = kb.m.time_ns + int(timeout_ms * 1e6)
    while not cond():
        if kb.m.time_ns >= end:
            raise TimeoutError(f'{what} not reached within {timeout_ms} ms; usb events: {kb.usb.events[-8:]}\n'
                               + '\n'.join(kb.lines[-10:]))
        kb.run_ms(step_ms)


def wait_configured(kb, timeout_ms=3000):
    """Until the host has enumerated the device and bound its CDC-ACM function."""
    wait_until(kb, lambda: kb.usb.cdc.configured or kb.usb.state == 'failed', timeout_ms, 'USB enumeration')
    assert kb.usb.state == 'configured', f'enumeration failed: {kb.usb.error}; {kb.usb.events}'
    return kb


def set_factory_mac(kb, mac):
    """Program the emulated eFuse factory MAC (6 bytes, most significant first) before boot."""
    kb.m.bus.shadow[EFUSE_RD_MAC_SYS_0] = int.from_bytes(mac[2:6], 'big')
    kb.m.bus.shadow[EFUSE_RD_MAC_SYS_1] = int.from_bytes(mac[0:2], 'big')


def usb_machine(mac=None, board_phy=0, **kw):
    """The hw build, not booted yet, on a strictly modelled board: the virtual host only sees a core routed to the
    connector's FSLS PHY (board_phy; the MASS80 connector is on PHY 0 [inferred]), and USB_SERIAL_JTAG.CONF0 starts
    at its silicon reset value."""
    k = Mass80(HW_FW, **kw)
    k.usb.board_phy = k.usb.require_phy = board_phy
    assert usj_conf0(k) == USJ_CONF0_RESET
    if mac is not None: set_factory_mac(k, mac)
    return k


def boot_usb(mac=None, **kw):
    """Boot the hw build and wait until the virtual host has the CDC link up."""
    return wait_configured(usb_machine(mac, **kw).boot())


@functools.lru_cache(maxsize=None)
def symbol(name, elf=None):
    """Address of a data object of the USB build (static ones included), from its ELF symbol table."""
    from elftools.elf.elffile import ELFFile
    with open(elf or HW_ELF, 'rb') as f:
        for s in ELFFile(f).get_section_by_name('.symtab').iter_symbols():
            if s.name == name and s['st_info']['type'] == 'STT_OBJECT': return s['st_value']
    raise KeyError(name)


def usbd_state(kb):
    """TinyUSB's own view of the device (usbd.c `_usbd_dev`): read from guest memory via the ELF symbol."""
    addr = symbol('_usbd_dev')
    flags, cfg_num, speed = struct.unpack('<BBB', kb.m.read(addr, 3))
    return {'connected': bool(flags & 1), 'addressed': bool(flags & 2), 'suspended': bool(flags & 4),
            'cfg_num': cfg_num, 'speed': speed}


USB_STATS = ('rx_bytes', 'rx_resyncs', 'tx_frames', 'tx_bytes', 'tx_waits', 'tx_drop_full', 'tx_drop_closed',
             'tx_drop_oversize', 'sessions')


def usb_stats(kb):
    """The transport's counters (m80_usb_stats_t: the first member of transport_usb_cdc.c's `s_usb_flow`)."""
    addr = symbol('s_usb_flow')
    return dict(zip(USB_STATS, struct.unpack(f'<{len(USB_STATS)}I', kb.m.read(addr, 4 * len(USB_STATS)))))


def control_sync(kb, *args, timeout_ms=1000):
    """Run a host control transfer to completion; returns the ControlRequest (result or error)."""
    req = kb.usb.control(*args)
    wait_until(kb, lambda: req.done, timeout_ms, f'control transfer {args}')
    return req


def ping(kb, payload, timeout_ms=5000):
    f = kb.link_call(CONTROL, PING, payload, timeout_ms=timeout_ms)
    assert f['kind'] == m80link.RSP
    return f['payload']
