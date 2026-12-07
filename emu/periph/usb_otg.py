"""Synopsys DWC2 USB OTG controller in *device* mode: ESP32-P4 USB_OTG11 (full speed) and USB_OTG (high speed).

Which instance is used is the firmware's choice: TinyUSB's dcd_dwc2 maps rhport 0 to the FS core at 0x50040000
(`CONFIG_TINYUSB_RHPORT_FS`, both m80fw's hw build and -- inferred -- the stock image) and rhport 1 to the HS core
at 0x50000000.  Both are the same model with different identity registers; the virtual host (emu/usbhost.py)
attaches to whichever core pulls D+ up first.

Firmware side -- what TinyUSB (dcd_dwc2.c / dwc2_common.c, tinyusb 0.19) and ESP-IDF's usb_phy touch:
  * identity: GSNPSID 4.00a; GHWCFG1-4 built from soc/esp32p4/include/soc/usb_dwc_cfg.h (FS: config set 1 --
    internal-DMA architecture, 6 device EPs + EP0, 5 IN EPs, 256-word DFIFO, dedicated FS PHY; HS: the P4 values
    of tinyusb's dwc2_info.md).  Values are derived from those headers, not read from silicon.
  * clock gate / reset: registers read 0 and ignore writes until HP_SYS_CLKRST.SOC_CLK_CTRL1 enables the core's
    bus clock (IDF startup turns it off); LP_AON_CLKRST.HP_USB_CLKRST_CTRL1 rst_en_usb_otg11/20 resets the model.
  * GRSTCTL: core soft reset (CSRST self-clears, pre-4.20a behaviour), TX/RX FIFO flush complete immediately,
    AHB master always idle.  GOTGCTL reports a B-device with a valid session (ESP-IDF forces bvalid/vbusvalid
    high through the GPIO matrix in device mode).
  * GINTSTS (W1C event bits + derived RXFLVL/GOUTNAKEFF/IEPINT/OEPINT/OTGINT), GINTMSK, GAHBCFG.GINT -> one level
    interrupt source through the interrupt matrix (`USB_OTG11_CH0` / `USB_OTG`).
  * device: DCFG (speed, address), DCTL (soft disconnect, global IN/OUT NAK, remote-wakeup signalling),
    DSTS (enumerated speed, frame number, suspend), DAINT/DAINTMSK, DIEPMSK/DOEPMSK, DIEPEMPMSK.
  * endpoints (EP0 + num_dev_ep), IN and OUT: DxEPCTL (EPENA / EPDIS, SNAK / CNAK with NAKSTS, STALL, USBAEP,
    SD0PID / SD1PID with a modelled data toggle, MPS, type, TX FIFO number), DxEPINT (W1C; IN: XFRC, EPDISD,
    INEPNE, TXFE (level); OUT: XFRC, EPDISD, STUP, STPKTRX, AHBERR), DxEPTSIZ (xfer size / packet count /
    SETUP count, decremented as packets move), DxEPDMA (advanced as data moves), DTXFSTS.
  * Buffer-DMA mode (GAHBCFG.DMAEN -- what TinyUSB selects on this core, `CONFIG_TINYUSB_MODE_DMA`): OUT/SETUP data
    is written to and IN data read from guest memory at DxEPDMA.  A SETUP arriving while EP0 OUT is disabled is
    held (as the real core holds it in the RX FIFO) and delivered when the firmware re-enables EP0 OUT.
  * Slave mode (DMAEN clear): the shared RX FIFO (GRXFSIZ words; status words popped through GRXSTSP / peeked
    through GRXSTSR, data read through the FIFO window; XFRC / STUP raised when the "complete" entry is popped)
    and per-endpoint TX FIFOs written through the FIFO window (sizes from DIEPTXF0 / DIEPTXFn, DTXFSTS space,
    TXFE empty / half-empty level per GAHBCFG.TXFELVL).
  * USB_WRAP.OTG_CONF (FS only) pad pull override: TinyUSB's dcd_disconnect() forces D+ low through it.  USB_WRAP,
    the UTMI PHY block (0x5009C000) and the clock/reset registers otherwise stay plain shadow registers: nothing on
    the ESP-IDF usb_phy / TinyUSB path polls them (no PLL-lock or PHY-ready waits).

Bus side (called by emu/usbhost.py, never from MMIO callbacks): `bus_attached()`, `bus_reset_begin/end()`,
`bus_suspend()`, `bus_resume()`, `bus_sof()`, and token-level transactions `bus_setup()`, `bus_out()`,
`bus_in()` that return the handshake the device would send ('ACK', 'NAK', 'STALL', DATA, or None for no
response).  Every firmware write that could unblock the bus (endpoint control, DCTL, ...) calls `listener()`
so the host retries NAKed transactions without polling.  All of it runs in virtual time between CPU quanta.

Board wiring (FS only, [inferred] from the stock image which swaps the FSLS PHYs before starting TinyUSB): the
MASS80 connector is on FSLS PHY 0 (GPIO24/25).  `fs_phy()` reports which PHY the OTG11 core is routed to
(LP_SYS.USB_CTRL sw_hw_usb_phy_sel / sw_usb_phy_sel); the host only *checks* this when created with
`require_phy=0`, by default it records a warning and attaches anyway.

Validation: the FS core in buffer-DMA mode runs m80fw's hw build and the stock image (tests/test_usb_*.py); the slave
(FIFO) path and the HS core were also run against TinyUSB's real driver with ad-hoc m80fw variants
(CONFIG_TINYUSB_MODE_SLAVE=y passes all of tests/test_usb_{enum,cdc,link}.py via M80_USB_FW=...;
CONFIG_TINYUSB_RHPORT_HS=y enumerates at high speed with 512-byte bulk endpoints); tests/test_usb_model.py drives
the register interface directly.

Not modelled: host mode, OTG HNP/SRP/ADP, LPM, isochronous and high-bandwidth endpoints, scatter/gather DMA,
the multi-processor per-endpoint interrupt line, NYET/PING, babble and CRC errors, FIFO RAM overlap checks,
SOF interrupts other than when GINTMSK.SOFM is set (frame numbers are computed from virtual time).
"""
from unicorn import UcError
from emu.machine import Device

# ---- global registers
GOTGCTL, GOTGINT, GAHBCFG, GUSBCFG, GRSTCTL, GINTSTS, GINTMSK = 0x000, 0x004, 0x008, 0x00C, 0x010, 0x014, 0x018
GRXSTSR, GRXSTSP, GRXFSIZ, GNPTXFSIZ, GNPTXSTS = 0x01C, 0x020, 0x024, 0x028, 0x02C
GUID, GSNPSID, GHWCFG1, GHWCFG2, GHWCFG3, GHWCFG4, GDFIFOCFG = 0x03C, 0x040, 0x044, 0x048, 0x04C, 0x050, 0x05C
HPTXFSIZ, DIEPTXF1 = 0x100, 0x104
DCFG, DCTL, DSTS, DIEPMSK, DOEPMSK, DAINT, DAINTMSK, DIEPEMPMSK = 0x800, 0x804, 0x808, 0x810, 0x814, 0x818, 0x81C, 0x834
PCGCCTL, FIFO_BASE = 0xE00, 0x1000

# ---- GINTSTS bits
GI_SOF, GI_RXFLVL, GI_GINAKEFF, GI_GOUTNAKEFF = 1 << 3, 1 << 4, 1 << 6, 1 << 7
GI_ESUSP, GI_USBSUSP, GI_USBRST, GI_ENUMDNE = 1 << 10, 1 << 11, 1 << 12, 1 << 13
GI_IEPINT, GI_OEPINT, GI_OTGINT, GI_WKUINT = 1 << 18, 1 << 19, 1 << 2, 1 << 31
GI_W1C = 0xF0F0FC0A                          # event bits the firmware clears by writing 1
GAHBCFG_GINT, GAHBCFG_DMAEN, GAHBCFG_TXFELVL = 1 << 0, 1 << 5, 1 << 7
GRSTCTL_CSRST, GRSTCTL_RXFFLSH, GRSTCTL_TXFFLSH, GRSTCTL_AHBIDL = 1 << 0, 1 << 4, 1 << 5, 1 << 31
GUSBCFG_FHMOD = 1 << 29
DCTL_RWUSIG, DCTL_SDIS, DCTL_GINSTS, DCTL_GONSTS = 1 << 0, 1 << 1, 1 << 2, 1 << 3
DCTL_SGINAK, DCTL_CGINAK, DCTL_SGONAK, DCTL_CGONAK = 1 << 7, 1 << 8, 1 << 9, 1 << 10

# ---- endpoint registers
EPCTL_USBAEP, EPCTL_STALL, EPCTL_CNAK, EPCTL_SNAK = 1 << 15, 1 << 21, 1 << 26, 1 << 27
EPCTL_SD0PID, EPCTL_SD1PID, EPCTL_EPDIS, EPCTL_EPENA = 1 << 28, 1 << 29, 1 << 30, 1 << 31
EPCTL_ACTIONS = EPCTL_CNAK | EPCTL_SNAK | EPCTL_SD0PID | EPCTL_SD1PID | EPCTL_EPDIS | EPCTL_EPENA | (3 << 16)
EP_XFRC, EP_EPDISD, EP_AHBERR = 1 << 0, 1 << 1, 1 << 2
DIEP_INEPNE, DIEP_TXFE = 1 << 6, 1 << 7
DOEP_STUP, DOEP_STPKTRX = 1 << 3, 1 << 15
PKTSTS_OUT, PKTSTS_OUT_DONE, PKTSTS_SETUP_DONE, PKTSTS_SETUP = 2, 3, 4, 6

ENUMSPD_HS, ENUMSPD_FS_HSPHY, ENUMSPD_FS = 0, 1, 3

# ---- SoC glue (ESP32-P4)
SOC_CLK_CTRL1 = 0x500E6018                   # HP_SYS_CLKRST: bit15 usb_otg11_sys_clk_en, bit16 usb_otg20_sys_clk_en
USB_CLKRST_CTRL1 = 0x50111048                # LP_AON_CLKRST.hp_usb_clkrst_ctrl1: bit3 rst_en_usb_otg11, bit2 _otg20
LP_SYS_USB_CTRL = 0x50110100                 # bit0 sw_hw_usb_phy_sel, bit1 sw_usb_phy_sel
USB_WRAP_OTG_CONF = 0x50080000               # bit12 pad_pull_override, bit13 dp_pullup, bit18 usb_pad_enable
USB_WRAP_PAD_ENABLE = 1 << 18                # set by ESP-IDF's usb_new_phy (usb_wrap_ll_phy_set_defaults); cleared by
                                             # gpio_config() on GPIO26/27 (gpio_ll_func_sel) -- e.g. the LCD reset.
                                             # Simplification: a register nothing has written yet counts as enabled.

FS_CONFIG = dict(name='USB_OTG11', irq='USB_OTG11_CH0', clk_bit=15, rst_bit=3, hs=False,
                 gsnpsid=0x4F54400A, ghwcfg=(0x00000000, 0x224DD930, 0x010004B5, 0xD3F0A030))
HS_CONFIG = dict(name='USB_OTG', irq='USB_OTG', clk_bit=16, rst_bit=2, hs=True,
                 gsnpsid=0x4F54400A, ghwcfg=(0x00000000, 0x215FFFD0, 0x03805EB5, 0xDFF1A030))


class Ep:
    """One endpoint direction.  `ctl` holds the read/write DxEPCTL bits; NAKSTS and DPID live in nak/pid."""
    __slots__ = ('n', 'is_in', 'ctl', 'intr', 'tsiz', 'dma', 'nak', 'pid', 'fifo')

    def __init__(self, n, is_in):
        self.n, self.is_in = n, is_in
        self.reset()

    def reset(self):
        self.ctl = EPCTL_USBAEP if self.n == 0 else 0
        self.intr = self.tsiz = self.dma = self.pid = 0
        self.nak = True
        self.fifo = bytearray()                # slave-mode TX FIFO (IN endpoints)

    @property
    def enabled(self): return bool(self.ctl & EPCTL_EPENA)
    @property
    def stalled(self): return bool(self.ctl & EPCTL_STALL)
    @property
    def active(self): return self.n == 0 or bool(self.ctl & EPCTL_USBAEP)
    @property
    def mps(self):
        return (64, 32, 16, 8)[self.ctl & 3] if self.n == 0 else (self.ctl & 0x7FF)
    @property
    def eptype(self): return 0 if self.n == 0 else (self.ctl >> 18) & 3

    # DxEPTSIZ fields (EP0 uses narrower fields; the firmware never writes values that overflow them)
    def xfer_size(self): return self.tsiz & 0x7FFFF
    def pkt_cnt(self): return (self.tsiz >> 19) & 0x3FF
    def set_tsiz(self, size, pkts): self.tsiz = (self.tsiz & ~0x1FFFFFFF) | (pkts << 19) | (size & 0x7FFFF)


class DwcOtg(Device):
    def __init__(self, intc, cfg=FS_CONFIG, dfifo_words=None):
        super().__init__()
        self.intc = intc
        self.cfg = cfg
        self.name, self.irq, self.hs = cfg['name'], cfg['irq'], cfg['hs']
        self.ghwcfg2 = cfg['ghwcfg'][1]
        self.num_eps = ((self.ghwcfg2 >> 10) & 0xF) + 1
        self.dfifo_words = dfifo_words or (cfg['ghwcfg'][2] >> 16)
        self.listener = None                   # host callback: firmware changed something the bus may wait on
        self.ein = [Ep(i, True) for i in range(16)]
        self.eout = [Ep(i, False) for i in range(16)]
        self.irq_level = False
        self.stats = {'setup': 0, 'in': 0, 'out': 0, 'nak': 0, 'stall': 0, 'toggle_err': 0, 'dma_err': 0}
        self._hw_reset()

    # ------------------------------------------------------------------------------------- state
    def _hw_reset(self):
        """Power-on / peripheral-reset state."""
        self.r = {GAHBCFG: 0, GUSBCFG: 0x1440 if not self.hs else 0x1400, GINTMSK: 0, GRXFSIZ: self.dfifo_words,
                  GNPTXFSIZ: (self.dfifo_words << 16) | self.dfifo_words, GDFIFOCFG: (self.dfifo_words << 16) | self.dfifo_words,
                  DCFG: 0x08200000, DCTL: DCTL_SDIS, DIEPMSK: 0, DOEPMSK: 0, DAINTMSK: 0, DIEPEMPMSK: 0, PCGCCTL: 0,
                  GOTGCTL: 0, GUID: 0}
        self.dieptxf = [0] * 15
        self.gintsts = 0                        # latched (W1C) event bits
        self.gotgint = 0
        self.gin_nak = self.gon_nak = False
        for ep in self.ein + self.eout: ep.reset()
        self.rxq = []                           # slave RX FIFO: [status word, data]
        self.rx_cur = b''; self.rx_pos = 0
        self.pending_setup = None               # DMA mode: SETUP waiting for EP0 OUT to be enabled
        self.addr = 0                           # address the device answers to (DCFG.DAD, latched per control xfer)
        self.speed = None                       # ENUMSPD after the last bus reset
        self.suspended = False
        self.frame_base_ns = 0
        self._update()

    def _soft_reset(self):
        """GRSTCTL.CSRST: state machines, FIFOs and event bits; configuration registers survive."""
        self.gintsts = 0; self.gotgint = 0
        self.gin_nak = self.gon_nak = False
        for ep in self.ein + self.eout:
            ep.ctl &= ~(EPCTL_EPENA | EPCTL_STALL); ep.intr = 0; ep.fifo = bytearray(); ep.nak = True
        self.rxq = []; self.rx_cur = b''; self.pending_setup = None

    def clocked(self):
        sh = self.m.bus.shadow
        return bool(sh.get(SOC_CLK_CTRL1, 0) >> self.cfg['clk_bit'] & 1) and \
            not (sh.get(USB_CLKRST_CTRL1, 0) >> self.cfg['rst_bit'] & 1)

    def on_periph_reset(self, value):
        """Write hook for LP_AON_CLKRST.hp_usb_clkrst_ctrl1: while the reset bit is set the core is held in reset."""
        if value >> self.cfg['rst_bit'] & 1:
            self._hw_reset()
        self._notify()

    def dma_mode(self): return bool(self.r[GAHBCFG] & GAHBCFG_DMAEN)

    def _notify(self):
        if self.listener: self.listener()

    # ------------------------------------------------------------------------------------- interrupts
    def _ep_int(self, ep):
        """DIEPINTn including the TXFE level bit."""
        v = ep.intr
        if ep.is_in:
            depth = self._txfifo_depth(ep) * 4
            used = len(ep.fifo)
            half = not (self.r[GAHBCFG] & GAHBCFG_TXFELVL)
            if used == 0 or (half and used <= depth // 2): v |= DIEP_TXFE
        return v

    def _daint(self):
        v = 0
        imsk, omsk, emp = self.r[DIEPMSK], self.r[DOEPMSK], self.r[DIEPEMPMSK]
        for i in range(self.num_eps):
            ei, eo = self.ein[i], self.eout[i]
            if ei.intr or (emp >> i & 1):
                if self._ep_int(ei) & (imsk | (DIEP_TXFE if emp >> i & 1 else 0)): v |= 1 << i
            if eo.intr & omsk: v |= 1 << (16 + i)
        return v

    def _gintsts(self):
        v = self.gintsts
        if self.r[GUSBCFG] & GUSBCFG_FHMOD: v |= 1                     # CMOD (host mode is not modelled)
        if self.gotgint: v |= GI_OTGINT
        if self.rxq: v |= GI_RXFLVL
        if self.gin_nak: v |= GI_GINAKEFF
        if self.gon_nak: v |= GI_GOUTNAKEFF
        d = self._daint() & self.r[DAINTMSK]
        if d & 0xFFFF: v |= GI_IEPINT
        if d >> 16: v |= GI_OEPINT
        return v

    def _update(self):
        lvl = bool(self.r[GAHBCFG] & GAHBCFG_GINT) and bool(self._gintsts() & self.r[GINTMSK])
        if lvl != self.irq_level or lvl:
            self.irq_level = lvl
            if self.intc is not None: self.intc.set(self.irq, lvl)

    # ------------------------------------------------------------------------------------- MMIO
    def read(self, off, size):
        sh = 8 * (off & 3)
        return self._read32(off & ~3) >> sh

    def _read32(self, off):
        if not self.clocked(): return 0
        if off >= FIFO_BASE: return self._fifo_read()
        if off >= 0x900 and off < 0xD00: return self._ep_read(off)
        r = self.r
        if off == GINTSTS: return self._gintsts()
        if off == GOTGCTL: return (r[GOTGCTL] & 0xFF) | (1 << 16) | (1 << 17) | (1 << 19)   # B-device, session valid
        if off == GOTGINT: return self.gotgint
        if off == GRSTCTL: return GRSTCTL_AHBIDL
        if off == GSNPSID: return self.cfg['gsnpsid']
        if GHWCFG1 <= off <= GHWCFG4: return self.cfg['ghwcfg'][(off - GHWCFG1) // 4]
        if off in (GRXSTSR, GRXSTSP):
            if not self.rxq: return 0
            st = self.rxq[0][0]
            if off == GRXSTSP: self._rx_pop()
            return st
        if off == GNPTXSTS: return (4 << 16) | self._txfifo_free(self.ein[0])
        if off == HPTXFSIZ: return 0
        if DIEPTXF1 <= off < DIEPTXF1 + 4 * 15: return self.dieptxf[(off - DIEPTXF1) // 4]
        if off == DCTL: return r[DCTL] | (DCTL_GINSTS if self.gin_nak else 0) | (DCTL_GONSTS if self.gon_nak else 0)
        if off == DSTS:
            spd = self.speed if self.speed is not None else (ENUMSPD_HS if self.hs else ENUMSPD_FS)
            return int(self.suspended) | (spd << 1) | ((self.frame_number() & 0x3FFF) << 8)
        if off == DAINT: return self._daint()
        return r.get(off, 0)

    def write(self, off, size, val):
        if not self.clocked(): return
        if size != 4 and off < FIFO_BASE and (off & ~3) not in (GRXSTSR, GRXSTSP):
            sh = 8 * (off & 3); mask = ((1 << (8 * size)) - 1) << sh   # byte/halfword store: merge
            val = (self._read32(off & ~3) & ~mask) | ((val << sh) & mask)
        off &= ~3
        val &= 0xFFFFFFFF
        if off >= FIFO_BASE:
            self._fifo_write((off - FIFO_BASE) >> 12, val); return
        if 0x900 <= off < 0xD00:
            self._ep_write(off, val); self._update(); return
        r = self.r
        if off == GINTSTS: self.gintsts &= ~(val & GI_W1C)
        elif off == GOTGINT: self.gotgint &= ~val
        elif off == GRSTCTL:
            if val & GRSTCTL_CSRST: self._soft_reset()
            if val & GRSTCTL_RXFFLSH: self.rxq = []; self.rx_cur = b''
            if val & GRSTCTL_TXFFLSH:
                n = (val >> 6) & 0x1F
                for ep in self.ein:
                    if n == 0x10 or self._txfifo_num(ep) == n: ep.fifo = bytearray()
        elif off == DCTL:
            if val & DCTL_SGINAK: self.gin_nak = True
            if val & DCTL_CGINAK: self.gin_nak = False
            if val & DCTL_SGONAK: self.gon_nak = True
            if val & DCTL_CGONAK: self.gon_nak = False
            r[DCTL] = val & ~(DCTL_GINSTS | DCTL_GONSTS | 0xF80)
            self._notify()
        elif off in (GRXSTSR, GRXSTSP, GSNPSID, DSTS, DAINT, GNPTXSTS) or GHWCFG1 <= off <= GHWCFG4:
            pass                                       # read-only
        elif DIEPTXF1 <= off < DIEPTXF1 + 4 * 15:
            self.dieptxf[(off - DIEPTXF1) // 4] = val
        else:
            r[off] = val
            if off in (DCFG, GUSBCFG, GAHBCFG, GINTMSK, PCGCCTL, GOTGCTL): self._notify()
        self._update()

    # ---- endpoint registers
    def _ep_of(self, off):
        o = off - 0x900
        is_in = o < 0x200
        ep = (self.ein if is_in else self.eout)[(o & 0x1FF) >> 5]
        return ep, o & 0x1F

    def _ep_read(self, off):
        ep, reg = self._ep_of(off)
        if reg == 0x00: return ep.ctl | (int(ep.nak) << 17) | (ep.pid << 16)
        if reg == 0x08: return self._ep_int(ep)
        if reg == 0x10: return ep.tsiz
        if reg == 0x14: return ep.dma
        if reg == 0x18 and ep.is_in: return self._txfifo_free(ep)
        return 0

    def _ep_write(self, off, val):
        ep, reg = self._ep_of(off)
        if reg == 0x08: ep.intr &= ~val; return
        if reg == 0x10: ep.tsiz = val; return
        if reg == 0x14: ep.dma = val; return
        if reg != 0x00: return
        keep = ep.ctl & EPCTL_EPENA
        new = val & ~EPCTL_ACTIONS
        if ep.n == 0:
            new = (new & ~(0x7FC | (3 << 18))) | EPCTL_USBAEP          # EP0: 2-bit MPS, control type, always active
            if not ep.is_in: new = (new & ~3) | (self.ein[0].ctl & 3)  # DOEPCTL0.MPS mirrors DIEPCTL0
            if ep.ctl & EPCTL_STALL: new |= EPCTL_STALL                  # EP0 STALL is cleared by the core only
        ep.ctl = new | keep
        if val & EPCTL_SNAK:
            ep.nak = True
            if ep.is_in: ep.intr |= DIEP_INEPNE       # nothing is in flight: NAK is effective at once
        if val & EPCTL_CNAK:
            ep.nak = False
            if ep.is_in: ep.intr &= ~DIEP_INEPNE
        if val & EPCTL_SD0PID: ep.pid = 0
        if val & EPCTL_SD1PID: ep.pid = 1
        if val & EPCTL_EPDIS and ep.enabled:
            ep.ctl &= ~EPCTL_EPENA; ep.intr |= EP_EPDISD
        if val & EPCTL_EPENA and not val & EPCTL_EPDIS:
            ep.ctl |= EPCTL_EPENA
            if ep.n == 0 and not ep.is_in and self.pending_setup is not None and self.dma_mode():
                s, self.pending_setup = self.pending_setup, None
                self._deliver_setup_dma(s)
        self._notify()

    # ---- FIFOs (slave mode)
    def _txfifo_num(self, ep): return 0 if ep.n == 0 else (ep.ctl >> 22) & 0xF
    def _txfifo_depth(self, ep):
        n = self._txfifo_num(ep)
        return (self.r[GNPTXFSIZ] if n == 0 else self.dieptxf[n - 1]) >> 16
    def _txfifo_free(self, ep): return max(0, self._txfifo_depth(ep) - len(ep.fifo) // 4) & 0xFFFF

    def _fifo_write(self, n, val):
        for ep in self.ein[:self.num_eps]:                 # FIFO n belongs to the IN endpoint whose TXFNUM is n
            if self._txfifo_num(ep) == n:
                ep.fifo += val.to_bytes(4, 'little')
                self._update()
                self._notify()
                return

    def _fifo_read(self):
        if self.rx_pos >= len(self.rx_cur): return 0
        w = self.rx_cur[self.rx_pos:self.rx_pos + 4].ljust(4, b'\0')
        self.rx_pos += 4
        return int.from_bytes(w, 'little')

    def _rx_used_words(self): return sum(1 + (len(d) + 3) // 4 for _, d in self.rxq)

    def _rx_push(self, pktsts, ep, data=b'', pid=0):
        st = ep | (len(data) << 4) | ((2 if pid else 0) << 15) | (pktsts << 17)
        self.rxq.append([st, bytes(data)])

    def _rx_pop(self):
        st, data = self.rxq.pop(0)
        self.rx_cur, self.rx_pos = data, 0
        pkt, n = (st >> 17) & 0xF, st & 0xF
        if pkt == PKTSTS_OUT_DONE: self.eout[n].intr |= EP_XFRC
        elif pkt == PKTSTS_SETUP_DONE: self.eout[n].intr |= DOEP_STUP
        self._update()

    # ------------------------------------------------------------------------------------- bus side
    def bus_attached(self):
        """D+ pull-up present: core clocked and out of reset, device mode, not soft-disconnected and (FS) the
        USB_WRAP pad enabled, its pull override not forcing the pull-up off."""
        if not self.clocked() or self.r[DCTL] & DCTL_SDIS or self.r[GUSBCFG] & GUSBCFG_FHMOD: return False
        if not self.hs:
            conf = self.m.bus.shadow.get(USB_WRAP_OTG_CONF, USB_WRAP_PAD_ENABLE)
            if not conf & USB_WRAP_PAD_ENABLE: return False
            if conf >> 12 & 1 and not conf >> 13 & 1: return False
        return True

    def fs_phy(self):
        """FSLS PHY the OTG11 core is routed to (0 = GPIO24/25, 1 = GPIO26/27); None for the HS core."""
        if self.hs: return None
        v = self.m.bus.shadow.get(LP_SYS_USB_CTRL, 0)
        return (0 if v >> 1 & 1 else 1) if v & 1 else 1

    def max_speed(self):
        """'hs' or 'fs' from DCFG.DSPD (the FS core can only do full speed)."""
        return 'hs' if self.hs and (self.r[DCFG] & 3) == 0 else 'fs'

    def frame_number(self):
        return max(0, self.m.time_ns - self.frame_base_ns) // 1_000_000 if self.speed is not None else 0

    def bus_reset_begin(self):
        self.gintsts |= GI_USBRST
        self.suspended = False
        self.addr = 0
        self.pending_setup = None
        self.rxq = []
        for ep in self.ein + self.eout: ep.pid = 0
        self._update()

    def bus_reset_end(self, speed):
        self.speed = {'hs': ENUMSPD_HS, 'fs': ENUMSPD_FS if not self.hs else ENUMSPD_FS_HSPHY}[speed]
        self.frame_base_ns = self.m.time_ns
        self.gintsts |= GI_ENUMDNE
        self._update()

    def bus_suspend(self):
        if not self.suspended:
            self.suspended = True
            self.gintsts |= GI_ESUSP | GI_USBSUSP
            self._update()

    def bus_resume(self):
        if self.suspended:
            self.suspended = False
            self.gintsts |= GI_WKUINT
            self._update()

    def wants_sof(self): return bool(self.r[GINTMSK] & GI_SOF) and self.speed is not None and not self.suspended

    def bus_sof(self):
        self.gintsts |= GI_SOF
        self._update()

    def remote_wakeup_signalled(self): return bool(self.r[DCTL] & DCTL_RWUSIG)

    def _addressed(self, addr): return addr == self.addr

    def bus_setup(self, addr, data):
        """SETUP + DATA0(8 bytes). The device always ACKs a SETUP addressed to it."""
        if not self.bus_attached() or not self._addressed(addr) or self.suspended: return None
        self.stats['setup'] += 1
        self.addr = self.r[DCFG] >> 4 & 0x7F       # address changes take effect at the start of the next transfer
        for ep in (self.ein[0], self.eout[0]):
            ep.ctl &= ~EPCTL_STALL; ep.nak = True; ep.pid = 1
        e0 = self.eout[0]
        if self.dma_mode():
            if e0.enabled: self._deliver_setup_dma(data)
            else: self.pending_setup = bytes(data)
        else:
            e0.tsiz = (e0.tsiz & ~(3 << 29)) | ((max(0, (e0.tsiz >> 29 & 3) - 1)) << 29)
            self._rx_push(PKTSTS_SETUP, 0, data)
            self._rx_push(PKTSTS_SETUP_DONE, 0)
        self._update()
        return 'ACK'

    def _deliver_setup_dma(self, data):
        e0 = self.eout[0]
        if not self._dma_write(e0, data): return
        e0.dma = (e0.dma + 8) & 0xFFFFFFFF
        cnt = e0.tsiz >> 29 & 3
        e0.tsiz = (e0.tsiz & ~(3 << 29)) | (max(0, cnt - 1) << 29)
        e0.ctl &= ~EPCTL_EPENA                     # the core disables EP0 OUT once the SETUP phase is done
        e0.nak = True
        e0.intr |= DOEP_STUP | DOEP_STPKTRX
        self._update()

    def _dma_write(self, ep, data):
        if not data: return True
        try:
            self.m.write(ep.dma, data); return True
        except UcError:
            ep.intr |= EP_AHBERR; self.stats['dma_err'] += 1; self._update(); return False

    def _dma_read(self, ep, n):
        if not n: return b''
        try:
            return self.m.read(ep.dma, n)
        except UcError:
            ep.intr |= EP_AHBERR; self.stats['dma_err'] += 1; self._update(); return None

    def bus_out(self, addr, n, data, pid):
        """OUT token + DATAx to endpoint n. Returns 'ACK', 'NAK', 'STALL' or None (no response)."""
        if not self.bus_attached() or not self._addressed(addr) or self.suspended or n >= self.num_eps: return None
        ep = self.eout[n]
        if not ep.active: return None
        if ep.stalled: self.stats['stall'] += 1; return 'STALL'
        dma = self.dma_mode()
        if not ep.enabled or ep.nak or self.gon_nak or \
                (not dma and self._rx_used_words() + 1 + (len(data) + 3) // 4 + 1 > self.r[GRXFSIZ] & 0xFFFF):
            self.stats['nak'] += 1; return 'NAK'
        if pid != ep.pid:                           # data toggle mismatch: ACK and discard (a retried packet)
            self.stats['toggle_err'] += 1; return 'ACK'
        ep.pid ^= 1
        self.stats['out'] += 1
        size, pkts = ep.xfer_size(), ep.pkt_cnt()
        take = min(len(data), size)                 # more than programmed would be babble: excess is dropped
        if dma:
            if not self._dma_write(ep, data[:take]): return 'ACK'
            ep.dma = (ep.dma + take) & 0xFFFFFFFF
        else:
            self._rx_push(PKTSTS_OUT, n, data, pid)
        ep.set_tsiz(size - take, max(0, pkts - 1))
        if len(data) < ep.mps or pkts <= 1:
            ep.ctl &= ~EPCTL_EPENA; ep.nak = True
            if dma: ep.intr |= EP_XFRC
            else: self._rx_push(PKTSTS_OUT_DONE, n)
        self._update()
        return 'ACK'

    def bus_in(self, addr, n):
        """IN token to endpoint n. Returns ('DATA', bytes, pid), 'NAK', 'STALL' or None (no response)."""
        if not self.bus_attached() or not self._addressed(addr) or self.suspended or n >= self.num_eps: return None
        ep = self.ein[n]
        if not ep.active: return None
        if ep.stalled: self.stats['stall'] += 1; return 'STALL'
        if not ep.enabled or ep.nak or self.gin_nak:
            self.stats['nak'] += 1; return 'NAK'
        size, pkts = ep.xfer_size(), ep.pkt_cnt()
        k = min(size, ep.mps)
        if self.dma_mode():
            data = self._dma_read(ep, k)
            if data is None: return 'NAK'
            ep.dma = (ep.dma + k) & 0xFFFFFFFF
        else:
            need = (k + 3) // 4 * 4
            if len(ep.fifo) < need:                 # firmware has not written the packet yet
                self.stats['nak'] += 1; return 'NAK'
            data = bytes(ep.fifo[:k]); del ep.fifo[:need]
        pid = ep.pid; ep.pid ^= 1
        self.stats['in'] += 1
        ep.set_tsiz(size - k, max(0, pkts - 1))
        if pkts <= 1:
            ep.ctl &= ~EPCTL_EPENA
            ep.intr |= EP_XFRC
        if n == 0: self.addr = self.r[DCFG] >> 4 & 0x7F   # SET_ADDRESS takes effect after its status stage
        self._update()
        return ('DATA', data, pid)
