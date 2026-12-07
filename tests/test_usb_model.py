"""emu/periph/usb_otg.py on its own: the DWC2 device controller driven register by register from Python (no firmware),
for the paths the hw firmware does not take -- slave mode RX/TX FIFOs, multi-packet transfers, STALL, endpoint
disable / NAK handshakes, the global OUT NAK, interrupt gating, clock gate and peripheral reset."""
import os, sys
import pytest
from unicorn import UcError, UC_ERR_READ_UNMAPPED, UC_ERR_WRITE_UNMAPPED
sys.path.insert(0, os.path.join(os.path.dirname(__file__), '..'))
from emu.periph import usb_otg as U  # noqa: E402

DIEPCTL, DIEPINT, DIEPTSIZ, DIEPDMA, DTXFSTS = 0x900, 0x908, 0x910, 0x914, 0x918
DOEPCTL, DOEPINT, DOEPTSIZ, DOEPDMA = 0xB00, 0xB08, 0xB10, 0xB14
BULK = 2 << 18


class FakeMachine:
    def __init__(self):
        self.mem = bytearray(0x1000); self.time_ns = 0
        self.bus = type('Bus', (), {})(); self.bus.shadow = {U.SOC_CLK_CTRL1: 1 << 15}
    def read(self, a, n):
        if not 0x100 <= a <= len(self.mem) - n: raise UcError(UC_ERR_READ_UNMAPPED)
        return bytes(self.mem[a:a + n])
    def write(self, a, b):
        if not 0x100 <= a <= len(self.mem) - len(b): raise UcError(UC_ERR_WRITE_UNMAPPED)
        self.mem[a:a + len(b)] = b


class FakeIntc:
    def __init__(self): self.level = {}
    def set(self, src, lvl): self.level[src] = lvl


@pytest.fixture
def d():
    m, ic = FakeMachine(), FakeIntc()
    dev = U.DwcOtg(ic, U.FS_CONFIG); dev.m = m; dev.base = 0x50040000
    dev.ic = ic
    w = lambda off, v: dev.write(off, 4, v)
    dev.w = w; dev.rd = lambda off: dev.read(off, 4)
    w(U.DCTL, 0)                                                  # connected
    w(U.GINTMSK, U.GI_OEPINT | U.GI_IEPINT | U.GI_RXFLVL | U.GI_USBRST | U.GI_ENUMDNE | U.GI_USBSUSP | U.GI_WKUINT | U.GI_SOF)
    w(U.DAINTMSK, 0x00FF00FF); w(U.DIEPMSK, 0x1); w(U.DOEPMSK, 0x9)
    w(U.GRXFSIZ, 64); w(U.GNPTXFSIZ, (16 << 16) | 64); w(U.DIEPTXF1, (32 << 16) | 80)
    w(DIEPCTL + 0x20, U.EPCTL_USBAEP | BULK | (1 << 22) | 64)    # EP1 IN bulk, TX FIFO 1
    w(DOEPCTL + 0x20, U.EPCTL_USBAEP | BULK | 64)                # EP1 OUT bulk
    w(U.GAHBCFG, U.GAHBCFG_GINT | U.GAHBCFG_TXFELVL)
    return dev


def irq(d): return d.ic.level.get('USB_OTG11_CH0', False)


def test_identity_clock_gate_and_peripheral_reset(d):
    assert d.rd(U.GSNPSID) == 0x4F54400A
    hw2 = d.rd(U.GHWCFG2)
    assert (hw2 >> 3) & 3 == 2 and (hw2 >> 10) & 0xF == 6 and (hw2 >> 6) & 3 == 0   # internal DMA, 6+1 EPs, no HS PHY
    assert d.rd(U.GHWCFG3) >> 16 == 256 and d.rd(U.GRSTCTL) & U.GRSTCTL_AHBIDL
    assert d.bus_attached() and d.fs_phy() == 1
    d.m.bus.shadow[U.SOC_CLK_CTRL1] = 0                           # bus clock off: registers read 0, writes dropped
    assert d.rd(U.GSNPSID) == 0 and not d.bus_attached()
    d.w(U.GINTMSK, 0)
    d.m.bus.shadow[U.SOC_CLK_CTRL1] = 1 << 15
    assert d.rd(U.GINTMSK) != 0
    d.on_periph_reset(1 << 3)                                     # LP_AON rst_en_usb_otg11
    assert d.rd(U.GINTMSK) == 0 and d.rd(U.DCTL) & U.DCTL_SDIS and not d.bus_attached()
    d.m.bus.shadow[U.USB_WRAP_OTG_CONF] = 1 << 12                 # TinyUSB dcd_disconnect: pull override, no pull-up
    d.w(U.DCTL, 0)
    assert not d.bus_attached()
    d.m.bus.shadow[U.LP_SYS_USB_CTRL] = 3
    assert d.fs_phy() == 0


def test_bus_events_and_interrupt_gating(d):
    d.bus_reset_begin()
    assert d.rd(U.GINTSTS) & U.GI_USBRST and irq(d)
    d.w(U.GAHBCFG, 0)                                             # global interrupt mask
    assert not irq(d)
    d.w(U.GAHBCFG, U.GAHBCFG_GINT)
    d.bus_reset_end('fs')
    assert (d.rd(U.DSTS) >> 1) & 3 == U.ENUMSPD_FS and d.rd(U.GINTSTS) & U.GI_ENUMDNE
    d.w(U.GINTSTS, U.GI_USBRST | U.GI_ENUMDNE)
    assert not d.rd(U.GINTSTS) & (U.GI_USBRST | U.GI_ENUMDNE) and not irq(d)
    d.m.time_ns += 5_500_000
    assert (d.rd(U.DSTS) >> 8) & 0x3FFF == 5                      # frame number from virtual time
    d.bus_suspend()
    assert d.rd(U.DSTS) & 1 and d.rd(U.GINTSTS) & U.GI_USBSUSP and d.bus_in(0, 1) is None
    d.bus_resume()
    assert not d.rd(U.DSTS) & 1 and d.rd(U.GINTSTS) & U.GI_WKUINT
    assert d.wants_sof()
    d.bus_sof()
    assert d.rd(U.GINTSTS) & U.GI_SOF
    d.w(U.DCTL, U.DCTL_RWUSIG)
    assert d.remote_wakeup_signalled()


def test_slave_mode_out_packets_through_the_rx_fifo(d):
    d.w(DOEPTSIZ + 0x20, (2 << 19) | 128)
    assert d.bus_out(0, 1, b'x' * 64, 0) == 'NAK'                 # not enabled yet
    d.w(DOEPCTL + 0x20, d.rd(DOEPCTL + 0x20) | U.EPCTL_CNAK | U.EPCTL_EPENA)
    assert d.bus_out(0, 1, bytes(range(64)), 0) == 'ACK'
    assert d.rd(U.GINTSTS) & U.GI_RXFLVL and irq(d)
    assert d.bus_out(0, 1, b'tail!', 0) == 'ACK'                  # DATA0 again = a retry: ACKed and dropped
    assert d.stats['toggle_err'] == 1 and len(d.rxq) == 1
    assert d.bus_out(0, 1, b'tail!', 1) == 'ACK'                  # short DATA1 packet ends the transfer
    st = d.rd(U.GRXSTSR)
    assert st == d.rd(U.GRXSTSP) and (st >> 17) & 0xF == U.PKTSTS_OUT and (st >> 4) & 0x7FF == 64 and st & 0xF == 1
    assert b''.join(d.rd(0x1000).to_bytes(4, 'little') for _ in range(16)) == bytes(range(64))
    st = d.rd(U.GRXSTSP)
    assert (st >> 4) & 0x7FF == 5 and d.rd(0x1000).to_bytes(4, 'little') + d.rd(0x1000).to_bytes(4, 'little')[:1] == b'tail!'
    assert not d.rd(DOEPINT + 0x20) & U.EP_XFRC                   # XFRC only once the "complete" entry is popped
    st = d.rd(U.GRXSTSP)
    assert (st >> 17) & 0xF == U.PKTSTS_OUT_DONE
    assert d.rd(DOEPINT + 0x20) & U.EP_XFRC and d.rd(U.DAINT) == 1 << 17 and d.rd(U.GINTSTS) & U.GI_OEPINT
    assert not d.rd(DOEPCTL + 0x20) & U.EPCTL_EPENA and d.rd(DOEPCTL + 0x20) & (1 << 17)   # disabled, NAKing
    assert d.rd(DOEPTSIZ + 0x20) & 0x7FFFF == 128 - 69
    d.w(DOEPINT + 0x20, U.EP_XFRC)
    assert not d.rd(U.GINTSTS) & (U.GI_OEPINT | U.GI_RXFLVL) and not irq(d)


def test_slave_mode_setup_and_tx_fifo(d):
    assert d.bus_setup(0, b'\x80\x06\x00\x01\x00\x00\x40\x00') == 'ACK'
    assert (d.rd(U.GRXSTSP) >> 17) & 0xF == U.PKTSTS_SETUP
    assert d.rd(0x1000) == 0x01000680 and d.rd(0x1000) == 0x00400000
    assert (d.rd(U.GRXSTSP) >> 17) & 0xF == U.PKTSTS_SETUP_DONE and d.rd(DOEPINT) & U.DOEP_STUP
    # EP1 IN: 100 bytes in two packets through TX FIFO 1 (32 words)
    d.w(DIEPTSIZ + 0x20, (2 << 19) | 100)
    d.w(DIEPCTL + 0x20, d.rd(DIEPCTL + 0x20) | U.EPCTL_CNAK | U.EPCTL_EPENA)
    assert d.rd(DTXFSTS + 0x20) == 32 and d.rd(DIEPINT + 0x20) & U.DIEP_TXFE
    assert d.bus_in(0, 1) == 'NAK'                                # FIFO empty: underrun is a NAK
    data = bytes(range(100)) + b'\0\0\0\0'
    for i in range(0, 100, 4): d.w(0x2000, int.from_bytes(data[i:i + 4], 'little'))
    assert d.rd(DTXFSTS + 0x20) == 32 - 25 and not d.rd(DIEPINT + 0x20) & U.DIEP_TXFE
    assert d.bus_in(0, 1) == ('DATA', bytes(range(64)), 0)
    assert d.bus_in(0, 1) == ('DATA', bytes(range(64, 100)), 1)
    assert d.rd(DIEPINT + 0x20) & (U.EP_XFRC | U.DIEP_TXFE) == U.EP_XFRC | U.DIEP_TXFE
    assert d.rd(U.DAINT) & 2 and d.bus_in(0, 1) == 'NAK'


def test_dma_multi_packet_transfers_and_zlp(d):
    d.w(U.GAHBCFG, U.GAHBCFG_GINT | U.GAHBCFG_DMAEN)
    d.w(DOEPTSIZ + 0x20, (3 << 19) | 192); d.w(DOEPDMA + 0x20, 0x200)
    d.w(DOEPCTL + 0x20, d.rd(DOEPCTL + 0x20) | U.EPCTL_CNAK | U.EPCTL_EPENA | U.EPCTL_SD0PID)
    for i in range(3): assert d.bus_out(0, 1, bytes([i]) * 64, i & 1) == 'ACK'
    assert d.m.mem[0x200:0x2C0] == b'\0' * 64 + b'\1' * 64 + b'\2' * 64
    assert d.rd(DOEPDMA + 0x20) == 0x2C0 and d.rd(DOEPINT + 0x20) & U.EP_XFRC and d.rd(DOEPTSIZ + 0x20) == 0
    d.m.mem[0x300:0x380] = bytes(range(128))
    d.w(DIEPTSIZ + 0x20, (2 << 19) | 128); d.w(DIEPDMA + 0x20, 0x300)
    d.w(DIEPCTL + 0x20, d.rd(DIEPCTL + 0x20) | U.EPCTL_CNAK | U.EPCTL_EPENA)
    assert d.bus_in(0, 1)[1] == bytes(range(64)) and not d.rd(DIEPINT + 0x20) & U.EP_XFRC
    assert d.bus_in(0, 1)[1] == bytes(range(64, 128)) and d.rd(DIEPINT + 0x20) & U.EP_XFRC
    d.w(DIEPINT + 0x20, U.EP_XFRC)
    d.w(DIEPTSIZ + 0x20, 1 << 19); d.w(DIEPDMA + 0x20, 0)        # ZLP (NULL buffer is fine for 0 bytes)
    d.w(DIEPCTL + 0x20, d.rd(DIEPCTL + 0x20) | U.EPCTL_CNAK | U.EPCTL_EPENA)
    assert d.bus_in(0, 1) == ('DATA', b'', 0) and d.rd(DIEPINT + 0x20) & U.EP_XFRC
    d.w(DOEPTSIZ + 0x20, (1 << 19) | 64); d.w(DOEPDMA + 0x20, 0x8000)   # DMA into unmapped memory -> AHBERR
    d.w(DOEPCTL + 0x20, d.rd(DOEPCTL + 0x20) | U.EPCTL_CNAK | U.EPCTL_EPENA)
    d.bus_out(0, 1, b'z' * 8, 1)
    assert d.rd(DOEPINT + 0x20) & U.EP_AHBERR and d.stats['dma_err'] == 1


def test_dma_setup_is_held_until_ep0_out_is_enabled(d):
    d.w(U.GAHBCFG, U.GAHBCFG_GINT | U.GAHBCFG_DMAEN)
    setup = b'\x00\x05\x07\x00\x00\x00\x00\x00'
    assert d.bus_setup(0, setup) == 'ACK' and d.pending_setup == setup and not d.rd(DOEPINT) & U.DOEP_STUP
    d.w(DOEPTSIZ, (1 << 29) | (1 << 19) | 8); d.w(DOEPDMA, 0x400)
    d.w(DOEPCTL, d.rd(DOEPCTL) | U.EPCTL_EPENA)                   # dma_setup_prepare(): no CNAK
    assert bytes(d.m.mem[0x400:0x408]) == setup and d.rd(DOEPINT) & (U.DOEP_STUP | U.DOEP_STPKTRX)
    assert not d.rd(DOEPCTL) & U.EPCTL_EPENA and d.rd(DOEPDMA) == 0x408 and (d.rd(DOEPTSIZ) >> 29) == 0
    d.w(DOEPCTL, d.rd(DOEPCTL) | U.EPCTL_EPENA)                   # armed for SETUP but NAKing OUT data
    assert d.bus_out(0, 0, b'', 1) == 'NAK'
    assert d.bus_setup(0, setup) == 'ACK' and d.rd(DOEPINT) & U.DOEP_STUP


def test_stall_toggle_and_disable_handshakes(d):
    d.w(DIEPCTL + 0x20, d.rd(DIEPCTL + 0x20) | U.EPCTL_STALL)
    assert d.bus_in(0, 1) == 'STALL' and d.stats['stall'] == 1
    d.w(DIEPCTL + 0x20, (d.rd(DIEPCTL + 0x20) & ~U.EPCTL_STALL) | U.EPCTL_SD0PID)   # clear_stall + DATA0
    assert d.bus_in(0, 1) == 'NAK'
    d.w(DIEPCTL, d.rd(DIEPCTL) | U.EPCTL_STALL)                   # EP0 STALL: software cannot clear it...
    d.w(DIEPCTL, d.rd(DIEPCTL) & ~U.EPCTL_STALL)
    assert d.bus_in(0, 0) == 'STALL'
    d.bus_setup(0, bytes(8))                                      # ...a SETUP does
    assert not d.rd(DIEPCTL) & U.EPCTL_STALL and (d.rd(DIEPCTL) >> 16) & 1 == 1    # and EP0 toggles go to DATA1
    # OUT toggle: a retried packet (same PID) is ACKed and dropped
    d.w(U.GAHBCFG, U.GAHBCFG_GINT | U.GAHBCFG_DMAEN)
    d.w(DOEPTSIZ + 0x20, (2 << 19) | 128); d.w(DOEPDMA + 0x20, 0x200)
    d.w(DOEPCTL + 0x20, d.rd(DOEPCTL + 0x20) | U.EPCTL_CNAK | U.EPCTL_EPENA | U.EPCTL_SD1PID)
    assert d.bus_out(0, 1, b'a' * 64, 0) == 'ACK' and d.stats['toggle_err'] == 1 and d.rd(DOEPDMA + 0x20) == 0x200
    assert d.bus_out(0, 1, b'a' * 64, 1) == 'ACK' and d.rd(DOEPDMA + 0x20) == 0x240
    # TinyUSB edpt_disable() on an enabled IN endpoint: SNAK -> INEPNE, EPDIS -> EPDISD
    d.w(DIEPTSIZ + 0x20, (1 << 19) | 10)
    d.w(DIEPCTL + 0x20, d.rd(DIEPCTL + 0x20) | U.EPCTL_CNAK | U.EPCTL_EPENA)
    d.w(DIEPCTL + 0x20, d.rd(DIEPCTL + 0x20) | U.EPCTL_SNAK)
    assert d.rd(DIEPINT + 0x20) & U.DIEP_INEPNE
    d.w(DIEPCTL + 0x20, d.rd(DIEPCTL + 0x20) | U.EPCTL_EPDIS)
    assert d.rd(DIEPINT + 0x20) & U.EP_EPDISD and not d.rd(DIEPCTL + 0x20) & U.EPCTL_EPENA
    # global OUT NAK (needed before disabling an OUT endpoint)
    d.w(U.DCTL, U.DCTL_SGONAK)
    assert d.rd(U.GINTSTS) & U.GI_GOUTNAKEFF and d.rd(U.DCTL) & U.DCTL_GONSTS
    assert d.bus_out(0, 1, b'b' * 64, 0) == 'NAK'
    d.w(U.DCTL, U.DCTL_CGONAK)
    assert not d.rd(U.GINTSTS) & U.GI_GOUTNAKEFF
    # inactive endpoint / wrong address: no handshake at all
    assert d.bus_in(0, 3) is None and d.bus_in(5, 1) is None and d.bus_out(0, 9, b'', 0) is None


def test_address_takes_effect_after_status_stage(d):
    d.w(U.GAHBCFG, U.GAHBCFG_GINT | U.GAHBCFG_DMAEN)
    d.w(DOEPCTL, d.rd(DOEPCTL) | U.EPCTL_EPENA); d.w(DOEPDMA, 0x400); d.w(DOEPTSIZ, (1 << 29) | (1 << 19) | 8)
    assert d.bus_setup(0, b'\x00\x05\x09\x00\x00\x00\x00\x00') == 'ACK'
    d.w(U.DCFG, (d.rd(U.DCFG) & ~0x7F0) | (9 << 4))               # dcd_set_address() before the status stage
    d.w(DIEPTSIZ, 1 << 19); d.w(DIEPCTL, d.rd(DIEPCTL) | U.EPCTL_CNAK | U.EPCTL_EPENA)
    assert d.bus_in(9, 0) is None                                 # still at address 0 during the status stage
    assert d.bus_in(0, 0) == ('DATA', b'', 1)
    assert d.bus_in(0, 0) is None and d.bus_in(9, 0) == 'NAK'     # new address from now on


def test_hs_core_identity_and_speed():
    m, ic = FakeMachine(), FakeIntc()
    m.bus.shadow[U.SOC_CLK_CTRL1] = 1 << 16                       # usb_otg20_sys_clk_en
    hs = U.DwcOtg(ic, U.HS_CONFIG); hs.m = m
    assert (hs.read(U.GHWCFG2, 4) >> 6) & 3 == 3 and hs.num_eps == 16 and hs.fs_phy() is None   # UTMI+/ULPI, 15+1 EPs
    hs.write(U.DCTL, 4, 0)
    assert hs.bus_attached() and hs.max_speed() == 'hs'           # DCFG.DSPD = 0: high speed
    hs.bus_reset_begin(); hs.bus_reset_end('hs')
    assert (hs.read(U.DSTS, 4) >> 1) & 3 == U.ENUMSPD_HS and hs.read(U.GINTSTS, 4) & U.GI_ENUMDNE
    hs.write(U.DCFG, 4, (hs.read(U.DCFG, 4) & ~3) | 1)            # DSPD = 1: full speed on the HS PHY
    assert hs.max_speed() == 'fs'
    hs.bus_reset_end('fs')
    assert (hs.read(U.DSTS, 4) >> 1) & 3 == U.ENUMSPD_FS_HSPHY
