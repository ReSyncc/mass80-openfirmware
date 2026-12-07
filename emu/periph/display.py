"""Display path: DW-GDMA (framebuffer DMA) + MIPI-DSI host command channel + ST7701 panel.

The stock firmware drives the 480x480 ST7701 in DPI video mode: a DW-GDMA channel streams the PSRAM
framebuffer into the DSI bridge once per refresh and raises "transfer done"; the driver re-arms it.
We do not model pixel timing -- each armed transfer completes one refresh period later, at which point
the framebuffer is snapshotted as the visible frame.
"""
import struct
from emu.machine import Device

FRAME_NS = 16_666_667
EV_BLOCK_DONE, EV_TFR_DONE = 1, 2

class DwGdma(Device):
    def __init__(self, intc, panel):
        super().__init__(); self.intc = intc; self.panel = panel
        self.chen = 0
        self.deadline = [None] * 4
        self.int_st = [0] * 4
    def _ch(self, off): return (off - 0x100) >> 8, (off - 0x100) & 0xFF
    def read(self, off, size):
        if off == 0x18: return self.chen
        if off == 0x1C: return 0                            # CHEN1: abort requests complete at once
        if off == 0x30:
            v = 0
            for c in range(4):
                if self.int_st[c] & self.reg.get(0x100 + c * 0x100 + 0x90, 0): v |= 1 << c
            return v
        if off == 0x58: return 0
        if 0x100 <= off < 0x500:
            c, r = self._ch(off)
            if r == 0x88: return self.int_st[c]
        return super().read(off, size)
    def write(self, off, size, val):
        if off == 0x18:
            for c in range(4):
                if val & (0x100 << c):
                    if val & (1 << c):
                        self.chen |= 1 << c
                        self.deadline[c] = self.m.time_ns + FRAME_NS
                    else:
                        self.chen &= ~(1 << c); self.deadline[c] = None
            return
        if off == 0x1C:                                     # CHEN1: channel abort (dw_gdma_ll_channel_abort, on restart)
            for c in range(4):
                if val & (0x101 << c) == 0x101 << c:
                    self.chen &= ~(1 << c); self.deadline[c] = None
            return
        if 0x100 <= off < 0x500:
            c, r = self._ch(off)
            if r == 0x98:
                self.int_st[c] &= ~val; self._update(); return
        super().write(off, size, val)
    def _update(self):
        pend = any(self.int_st[c] & self.reg.get(0x100 + c * 0x100 + 0x90, 0) for c in range(4))
        self.intc.set('DW_GDMA', pend)
    def segments(self, c):
        """Walk the channel's linked list: [(src_addr, nbytes)]."""
        base = 0x100 + c * 0x100
        llp = (self.reg.get(base + 0x28, 0) & ~0x3F)
        segs = []; seen = set()
        while llp and llp not in seen and len(segs) < 64:
            seen.add(llp)
            sar, _, dar, _, block_ts, _, nxt, _, ctl0, ctl1 = struct.unpack('<10I', self.m.read(llp, 40))
            width = 1 << ((ctl0 >> 8) & 7)
            segs.append((sar, (block_ts + 1) * width))
            if ctl1 & (1 << 30): break                      # last item in list
            llp = nxt & ~0x3F
        return segs
    def tick(self):
        now = self.m.time_ns
        for c in range(4):
            if self.deadline[c] is not None and now >= self.deadline[c]:
                self.deadline[c] = None
                self.chen &= ~(1 << c)
                try: self.panel.present(self.segments(c))
                except Exception as e: self.panel.error = repr(e)
                self.int_st[c] |= (EV_BLOCK_DONE | EV_TFR_DONE) & self.reg.get(0x100 + c * 0x100 + 0x80, 0xFFFFFFFF)
                self._update()
    def next_event_ns(self):
        ds = [d for d in self.deadline if d is not None]
        return min(ds) if ds else None

class DsiHost(Device):
    """DW MIPI-DSI host: logs generic/DCS packets sent to the panel (the ST7701 init sequence)."""
    def __init__(self, panel):
        super().__init__(); self.panel = panel; self.payload = bytearray(); self.rx = bytearray()
    def read(self, off, size):
        if off == 0x74: return 0x05 | (0 if self.rx else 0x10)   # CMD_PKT_STATUS: tx FIFOs empty; rx empty unless reply queued
        if off == 0x70:                                     # GEN_PLD_DATA: pop read-back payload
            d = bytes(self.rx[:4]); del self.rx[:4]
            return int.from_bytes(d.ljust(4, b'\0'), 'little')
        if off == 0xB0: return 0x1BD                        # PHY_STATUS: locked, lanes in stop state
        return super().read(off, size)
    def write(self, off, size, val):
        if off == 0x70:                                     # GEN_PLD_DATA
            self.payload += struct.pack('<I', val)
        elif off == 0x6C:                                   # GEN_HDR: fires the packet
            dt = val & 0x3F; b1 = (val >> 8) & 0xFF; b2 = (val >> 16) & 0xFF
            if dt in (0x05, 0x15, 0x13, 0x23, 0x03): data = bytes([b1] + ([b2] if dt in (0x15, 0x23) else []))
            else: data = bytes(self.payload[:b1 | (b2 << 8)])
            self.payload.clear()
            if dt in (0x06, 0x04, 0x14, 0x24):              # DCS / generic read request
                self.rx += self.panel.dcs_read(b1)
            self.panel.dcs(dt, data)
        else: super().write(off, size, val)

class Panel:
    """ST7701 480x480 panel + backlight + TE output.

    RESX (rst_pin, GPIO27, active low -- re/FINDINGS.md 10.2 (b)): the panel only shows anything once it has seen a
    reset pulse -- driven low, then driven high -- since power-on *or since the last chip reset of any kind* (this
    object is rebuilt by every chip reset, so a firmware that relies on a reset from an earlier boot is caught), and
    after that pulse the init sequence up to sleep-out (0x11). Until then it stays blank: frames are not taken
    (`frames` stays 0, `frame` None) and `blank_reason` says why; a pulse arriving later starts that over (the panel's
    registers are back at their defaults, so the init table has to be sent again). DCS packets are always recorded
    in `commands`; `reset_pulses` lists (ms low, ms released) of this chip reset's pulses, `first_cmd_ms` the first
    packet after the last release."""
    W = H = 480
    def __init__(self, m, gpio, te_pin=17, rst_pin=27):
        self.m = m; self.gpio = gpio; self.te_pin = te_pin; self.rst_pin = rst_pin
        self.commands = []            # (virtual_ms, data_type, bytes)
        self.frame = None             # latest RGB565 framebuffer snapshot (bytes)
        self.frames = 0
        self.error = None
        self.display_on = False
        self.next_te = FRAME_NS
        self.te_high_until = None
        self.listeners = []           # fn(panel) after each presented frame
        self.connected = True         # False: no panel on the DSI link -- packets go nowhere, reads never answer
        self.reset_pulses = []        # [(ms driven low, ms released)] since this chip reset
        self.first_cmd_ms = None      # first DCS packet after the last reset release
        self.in_reset = False         # RESX driven low right now
        self.ready = False            # reset pulse seen, then sleep-out: frames are shown
        self.blank_reason = 'no reset pulse on GPIO27 since the last chip reset'
        self._low_ns = None
        self._warned = False
        gpio.drive_listeners.append(self._on_drive)
    def _on_drive(self, pin, state):
        if pin != self.rst_pin: return
        now = self.m.time_ns
        if state == 0:
            self.in_reset = True; self._low_ns = now
            self.ready = False; self.display_on = False
            self.blank_reason = 'held in reset (GPIO27 low)'
        elif state == 1 and self.in_reset:
            self.in_reset = False
            self.reset_pulses.append((self._low_ns / 1e6, now / 1e6))
            self.first_cmd_ms = None
            self.blank_reason = 'reset, no init sequence (sleep-out) since'
    def dcs(self, dt, data):
        if not self.connected: return
        now_ms = self.m.time_ns / 1e6
        self.commands.append((self.m.time_ns // 1_000_000, dt, bytes(data)))
        if self.in_reset: return                            # the controller ignores the bus while RESX is low
        if self.reset_pulses and self.first_cmd_ms is None: self.first_cmd_ms = now_ms
        if not self.reset_pulses:
            if not self._warned:
                self._warned = True
                sink = getattr(getattr(self.m, 'board', None), 'uart_sink', None)
                if sink: sink('[emu] ST7701: commands before any reset pulse on GPIO27 since the last chip reset -- '
                              'the panel stays blank')
            return
        if data[:1] == b'\x11': self.ready = True; self.blank_reason = None
        if data[:1] == b'\x29': self.display_on = True
        if data[:1] == b'\x28': self.display_on = False
    def dcs_read(self, cmd):
        if not self.connected: return b''                   # no bus turnaround: the host's read FIFO stays empty
        if cmd == 0x04: return b'\xFF\x77\x01\x00'          # RDDID (placeholder ST7701 identity)
        return b'\x00\x00\x00\x00'
    def present(self, segs):
        if not self.connected or not self.ready: return
        buf = b''.join(self.m.read(a, n) for a, n in segs)
        self.frame = buf; self.frames += 1
        for fn in self.listeners: fn(self)
    def tick(self):
        now = self.m.time_ns
        if self.te_high_until is not None and now >= self.te_high_until:
            self.te_high_until = None; self.gpio.set_input(self.te_pin, 0)      # falling edge = start of vblank
        if now >= self.next_te:
            self.next_te += FRAME_NS
            if now > self.next_te: self.next_te = now + FRAME_NS
            self.gpio.set_input(self.te_pin, 1); self.te_high_until = now + 500_000
    def next_event_ns(self):
        return min(self.next_te, self.te_high_until) if self.te_high_until is not None else self.next_te
    def image(self):
        """Latest frame as a PIL image (RGB565 little-endian -> RGB888)."""
        import numpy as np
        from PIL import Image
        if not self.frame: return None
        n = self.W * self.H
        px = np.frombuffer(self.frame[:n * 2], dtype='<u2')
        if px.size < n: return None
        r = ((px >> 11) & 0x1F).astype(np.uint8); g = ((px >> 5) & 0x3F).astype(np.uint8); b = (px & 0x1F).astype(np.uint8)
        rgb = np.stack([(r << 3) | (r >> 2), (g << 2) | (g >> 4), (b << 3) | (b >> 2)], axis=-1).reshape(self.H, self.W, 3)
        return Image.fromarray(rgb, 'RGB')
