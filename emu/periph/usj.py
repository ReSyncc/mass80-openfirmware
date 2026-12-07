"""ESP32-P4 USB-Serial-JTAG (USJ): the fixed-function USB device the ROM downloader and the console use.

Chip side, the register subset ESP-IDF's console / vfs driver and the PHY helpers touch:
  * EP1 (0x00): console FIFO, 64 bytes. EP1_CONF (0x04): WR_DONE (flush), SERIAL_IN_EP_DATA_FREE (room in the FIFO),
    SERIAL_OUT_EP_DATA_AVAIL (never: the host sends nothing). INT_RAW (0x08) bit 3 SERIAL_IN_EMPTY; INT_ST (0x0C) =
    RAW & INT_ENA (0x10), and the USB_SERIAL_JTAG interrupt line follows INT_ST, which is what the interrupt-driven
    `usb_serial_jtag` driver (e.g. the vendor 0.13.4 build's log redirect in `startMode=jtag`) needs to move its ring
    buffer into the FIFO. INT_CLR (0x14) is accepted (SERIAL_IN_EMPTY is a level: it stays set while the FIFO is empty).
  * CONF0 (0x18): reset value 0x4200 (DP_PULLUP, USB_PAD_ENABLE). The D+ pull-up follows DP_PULLUP / the pull
    override only (`pulled_up()`), together with LP_SYS.USB_CTRL (sw_hw_usb_phy_sel / sw_usb_phy_sel), the FSLS PHY
    mux it shares with USB_OTG11 (`on_bus()`). USB_PAD_ENABLE = 0 (usb_serial_jtag_ll_phy_enable_pad(false)) does NOT
    take the pull-up off: the device stays connected for the host but does not answer (`answers()`: no enumeration,
    no console data, no bus reset or SOF seen). Seen on the unit (0.1.1, the safe-mode screen's Flash mode button):
    the pad off for 1 s with the mux unchanged was no disconnect -- the Mac kept the console listed and never reset
    it, until layer (b)'s RTC-domain reset 4-6 s later. The console's disappearance at a normal start-up comes from
    the mux moving the USJ to PHY 1 (board_usb), not from the pad.
  * INT_RAW bit 9 USB_BUS_RESET (set when the host resets the device: `bus_reset()`, called by emu/usbhost.py when it
    enumerates the USJ) and bit 1 SOF (set every 1 ms while an enabled host port sends SOFs and the USJ is the
    device on the line); INT_CLR clears them. FRAM_NUM (0x24) counts those SOFs (11 bits).
  * Chip resets (emu/soc.py): the USJ is not reset by a CPU or core reset -- the flashing tool resets the chip through
    it and goes on talking to it -- so the same object, registers and host-side state survive those; RTC-domain and
    power resets rebuild it.

Host side lives in emu/usbhost.py (UsbHost: `usj_present`, `usj_rx`, `usj_lines()`, `devices()`): while the device is
on the bus the host reads the console FIFO as fast as it fills (a terminal is open); while it is not, the FIFO fills
up and DATA_FREE drops, as on the chip with no host.

Not modelled: enumeration traffic of the USJ itself (only its presence on the connector), the JTAG bridge, host ->
device serial data, the DTR/RTS reset/download sequence of the flashing tool (the harness's power_cycle() / the
force-download flag stand in for it), interrupt sources other than SERIAL_IN_EMPTY.
"""
from emu.machine import Device

EP1, EP1_CONF, INT_RAW, INT_ST, INT_ENA, INT_CLR, CONF0, FRAM_NUM = 0x00, 0x04, 0x08, 0x0C, 0x10, 0x14, 0x18, 0x24
SERIAL_IN_EMPTY, INT_SOF, INT_BUS_RESET = 1 << 3, 1 << 1, 1 << 9
WR_DONE, DATA_FREE = 1 << 0, 1 << 1
PAD_PULL_OVERRIDE, DP_PULLUP, USB_PAD_ENABLE = 1 << 8, 1 << 9, 1 << 14
CONF0_RESET = DP_PULLUP | USB_PAD_ENABLE
FIFO_LEN = 64
LP_SYS_USB_CTRL = 0x50110100            # bit0 sw_hw_usb_phy_sel, bit1 sw_usb_phy_sel
VID, PID, PRODUCT = 0x303A, 0x1001, 'USB JTAG/serial debug unit'


def usj_phy(lp_usb_ctrl):
    """FSLS PHY the USJ is on: chip default (sw_hw_usb_phy_sel = 0, eFuse USB_PHY_SEL = 0) is PHY 0; under software
    control sw_usb_phy_sel = 1 swaps it to PHY 1 (and USB_OTG11 to PHY 0)."""
    return (1 if lp_usb_ctrl >> 1 & 1 else 0) if lp_usb_ctrl & 1 else 0


class UsbSerialJtag(Device):
    name = 'USB_SERIAL_JTAG'
    def __init__(self, conf0=None, intc=None):
        super().__init__()
        self.intc = intc
        self.reg[CONF0] = CONF0_RESET if conf0 is None else conf0
        self.fifo = bytearray()
        self.host = None                 # UsbHost (set by emu/soc.py): receives the console bytes
        self.written = 0
        self.int_latched = 0             # event bits (BUS_RESET, SOF) until INT_CLR
        self.bus_resets = 0
        self.sof_clr_ns = 0              # SOF raw bit: set again 1 ms after it was last cleared, while SOFs flow

    # ---- connector
    def phy(self): return usj_phy(self.m.bus.shadow.get(LP_SYS_USB_CTRL, 0))
    def pulled_up(self):
        """D+ pulled up: no pull override, or the override with DP_PULLUP -- whatever USB_PAD_ENABLE says (the unit)."""
        c = self.reg.get(CONF0, 0)
        return not c & PAD_PULL_OVERRIDE or bool(c & DP_PULLUP)
    def answers(self):
        """Its transceiver is on (USB_PAD_ENABLE): it sees bus resets and SOFs and answers the host."""
        return bool(self.reg.get(CONF0, 0) & USB_PAD_ENABLE)
    def on_bus(self, board_phy=0):
        """The USJ presents itself on the board's connector: D+ pulled up, routed to that PHY (answering or not)."""
        return self.pulled_up() and self.phy() == board_phy

    def drain(self):
        """The host collects whatever the console FIFO holds (only while the device is on the bus)."""
        if self.fifo and self.host is not None and self.host.usj_present:
            self.host.usj_receive(bytes(self.fifo)); self.fifo.clear()
            self._update()
    # ---- events from the host (emu/usbhost.py)
    def bus_reset(self):
        if not self.answers(): return                # pads off: the reset is not seen
        self.int_latched |= INT_BUS_RESET; self.bus_resets += 1
        self._update()
    def _sof_flowing(self):
        f = getattr(self.host, 'usj_sof_active', None)
        return bool(f and f()) and self.answers()
    def _sof_raw(self):
        if not self._sof_flowing(): return 0
        return INT_SOF if self.m.time_ns - self.sof_clr_ns >= 1_000_000 else 0
    def _raw(self):
        return (SERIAL_IN_EMPTY if not self.fifo else 0) | self.int_latched | self._sof_raw()
    def _update(self):
        if self.intc is not None:
            self.intc.set('USB_SERIAL_JTAG', bool(self._raw() & self.reg.get(INT_ENA, 0)))

    # ---- bus side
    def read(self, off, size):
        if off == EP1: return 0
        if off == EP1_CONF:
            self.drain()
            return DATA_FREE if len(self.fifo) < FIFO_LEN else 0
        if off == INT_RAW: return self._raw()
        if off == INT_ST: return self._raw() & self.reg.get(INT_ENA, 0)
        if off == FRAM_NUM:
            f = getattr(self.host, 'usj_frame', None)
            return f() & 0x7FF if f else 0
        return super().read(off, size)
    def write(self, off, size, val):
        if off == EP1:
            if len(self.fifo) < FIFO_LEN:
                self.fifo.append(val & 0xFF); self.written += 1
            if len(self.fifo) >= FIFO_LEN: self.drain()
            self._update()
            return
        if off == EP1_CONF:
            if val & WR_DONE: self.drain()
            return
        if off == INT_CLR:                   # SERIAL_IN_EMPTY is a level; the event bits clear
            if val & INT_SOF: self.int_latched &= ~INT_SOF; self.sof_clr_ns = self.m.time_ns
            self.int_latched &= ~(val & INT_BUS_RESET)
            self._update()
            return
        super().write(off, size, val)
        if off == INT_ENA: self._update()
        if off == CONF0 and self.host is not None: self.host.poke()
