"""ESP32-P4 UART (UART0..4 register layout) with a host-side byte pipe.

Firmware side: the register subset the ESP-IDF uart driver (and the console) uses -- FIFO, INT_RAW/ST/ENA/CLR,
STATUS, CONF0 FIFO resets, CONF1 thresholds, TOUT_CONF, REG_UPDATE.
  * TX drains instantly: written bytes go to the host (or, in line mode, to the console sink).
  * RX is fed by host_write() at the line rate (10 bits per byte at `baud`), paced by *virtual* time, into a
    128-byte FIFO. When the FIFO is full the remaining bytes wait (as if hardware flow control were on), so
    nothing the host sends is ever lost.
  * Interrupts: RXFIFO_FULL (level: count >= threshold), TXFIFO_EMPTY (level: always, the TX FIFO is never
    occupied), RXFIFO_TOUT (FIFO non-empty and the line idle for rx_tout_thrhd bit times), TX_DONE (after a
    write). INT_CLR clears the latched ones; level conditions re-assert immediately, as on the real chip.

Host side (tests, TCP bridge): host_write(bytes) / host_read() -> bytes.
Everything is driven by virtual time, so runs stay deterministic as long as host_write() is called at
deterministic points (between Machine.run() calls).
"""
from emu.machine import Device

FIFO_LEN = 128
INT_RXFIFO_FULL, INT_TXFIFO_EMPTY, INT_RXFIFO_OVF, INT_RXFIFO_TOUT, INT_TX_DONE = 1 << 0, 1 << 1, 1 << 4, 1 << 8, 1 << 14
R_FIFO, R_INT_RAW, R_INT_ST, R_INT_ENA, R_INT_CLR = 0x00, 0x04, 0x08, 0x0C, 0x10
R_STATUS, R_CONF0, R_CONF1, R_TOUT_CONF, R_FSM_STATUS, R_REG_UPDATE = 0x1C, 0x20, 0x24, 0x64, 0x70, 0x98

class Uart(Device):
    def __init__(self, sink=None, intc=None, irq=None, line_mode=True, baud=921600):
        super().__init__()
        self.sink = sink                  # line mode: fn(str) per console line
        self.line_mode = line_mode        # True: TX bytes form console lines; False: TX bytes go to host_read()
        self.intc = intc; self.irq = irq
        self.buf = bytearray(); self.lines = []
        self.tx_out = bytearray()         # bytes sent by the firmware, not yet collected by the host
        self.rx_pending = bytearray()     # bytes sent by the host, not yet on the "wire"
        self.rx_fifo = bytearray()
        self.latched = 0
        self.byte_ns = 10 * 1_000_000_000 // baud
        self.next_byte_ns = None          # virtual time the next pending byte lands in the FIFO
        self.last_rx_ns = 0
        self.tx_bytes = 0; self.rx_bytes = 0
        self.reg[R_CONF1] = 0x6060        # reset values: rxfifo_full_thrhd = txfifo_empty_thrhd = 96
        self.reg[R_TOUT_CONF] = 10 << 2   # rx_tout_thrhd = 10

    # ---- host side ------------------------------------------------------------------------------
    def host_write(self, data):
        self.rx_pending += bytes(data)
        if self.next_byte_ns is None:
            self.next_byte_ns = self.m.time_ns + self.byte_ns
    def host_read(self):
        out = bytes(self.tx_out); self.tx_out.clear(); return out

    # ---- interrupt logic ------------------------------------------------------------------------
    def _thr_full(self): return self.reg.get(R_CONF1, 0) & 0xFF
    def _raw(self):
        v = self.latched | INT_TXFIFO_EMPTY
        thr = self._thr_full()
        if self.rx_fifo and len(self.rx_fifo) >= max(thr, 1): v |= INT_RXFIFO_FULL
        return v
    def _tout_ns(self):
        t = self.reg.get(R_TOUT_CONF, 0)
        if not t & 1: return None
        return max((t >> 2) & 0x3FF, 1) * self.byte_ns // 10
    def _update(self):
        if self.intc is not None and self.irq:
            self.intc.set(self.irq, bool(self._raw() & self.reg.get(R_INT_ENA, 0)))

    # ---- time -----------------------------------------------------------------------------------
    def tick(self):
        now = self.m.time_ns
        changed = False
        while self.rx_pending and self.next_byte_ns is not None and self.next_byte_ns <= now:
            if len(self.rx_fifo) >= FIFO_LEN:          # flow-controlled: wait for the driver to read
                self.next_byte_ns = now + self.byte_ns
                break
            self.rx_fifo.append(self.rx_pending.pop(0))
            self.rx_bytes += 1
            self.last_rx_ns = self.next_byte_ns
            self.next_byte_ns += self.byte_ns
            changed = True
        if not self.rx_pending: self.next_byte_ns = None
        tout = self._tout_ns()
        if self.rx_fifo and tout is not None and not self.latched & INT_RXFIFO_TOUT \
                and now - self.last_rx_ns >= tout and not self.rx_pending:
            self.latched |= INT_RXFIFO_TOUT; changed = True
        if changed: self._update()
    def next_event_ns(self):
        ev = [self.next_byte_ns] if self.next_byte_ns is not None else []
        tout = self._tout_ns()
        if self.rx_fifo and tout is not None and not self.latched & INT_RXFIFO_TOUT and not self.rx_pending:
            ev.append(self.last_rx_ns + tout)
        return min(ev) if ev else None

    # ---- bus side -------------------------------------------------------------------------------
    def read(self, off, size):
        if off == R_FIFO:
            if not self.rx_fifo: return 0
            b = self.rx_fifo.pop(0)
            if not self.rx_fifo: self._update()
            return b
        if off == R_INT_RAW: return self._raw()
        if off == R_INT_ST: return self._raw() & self.reg.get(R_INT_ENA, 0)
        if off == R_STATUS: return min(len(self.rx_fifo), 0xFF)   # txfifo_cnt = 0: TX is never backed up
        if off == R_FSM_STATUS: return 0x80000000                # TX/RX state machines idle
        if off == R_REG_UPDATE: return 0                         # register sync completes immediately
        return super().read(off, size)

    def write(self, off, size, val):
        if off == R_FIFO:
            c = val & 0xFF
            self.tx_bytes += 1
            if self.line_mode:
                if c == 0x0A:
                    line = self.buf.decode('utf-8', 'replace').rstrip('\r'); self.buf.clear()
                    self.lines.append(line)
                    if self.sink: self.sink(line)
                    else: print(f"[uart] {line}", flush=True)
                else: self.buf.append(c)
            else:
                self.tx_out.append(c)
            if self.irq:
                self.latched |= INT_TX_DONE; self._update()
            return
        if off == R_REG_UPDATE: return
        if off == R_INT_CLR:
            self.latched &= ~val; self._update(); return
        super().write(off, size, val)
        if off == R_CONF0 and size == 4:
            if val & (1 << 22): self.rx_fifo.clear()
            if val & (1 << 22) or off == R_INT_ENA: self._update()
        if off in (R_INT_ENA, R_CONF1, R_TOUT_CONF): self._update()
