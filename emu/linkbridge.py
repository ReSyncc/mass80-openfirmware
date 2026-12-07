"""Host side of the emulated M80 Link: transport selection (UART1 or USB CDC) and a TCP bridge.

    link = AutoLink(m)                            # 'auto': whichever transport the firmware brings up
    bridge = LinkBridge(link, port=5580)          # listens on 127.0.0.1 only (m.uart1 works directly too)
    while running:
        m.run(until=...)                          # advance the emulator a little
        bridge.poll()                             # shuttle bytes both ways (non-blocking)

Both transports expose the same byte pipe: host_write(bytes) / host_read() -> bytes (UART1: emu/periph/uart.py,
USB CDC-ACM: emu/usbhost.py CdcAcm).  One client at a time; a new connection replaces the old one. Bytes arrive in
the guest when poll() is called, so runs with a live TCP peer are NOT deterministic (wall-clock timing leaks in) --
tests use the in-process host_write()/host_read() pipe instead.
"""
import socket, sys


class AutoLink:
    """M80 Link byte pipe that resolves to a transport.

    mode 'uart' -> UART1, 'usb' -> the USB host's CDC-ACM function, 'auto' -> USB as soon as a USB device
    controller has pulled D+ up, UART1 as soon as the firmware has installed its UART1 driver (RX interrupts
    enabled), whichever happens first; the choice then sticks.  Until then written bytes are held here."""
    def __init__(self, m, mode='auto'):
        if mode not in ('auto', 'uart', 'usb'): raise ValueError(f'unknown link transport {mode!r}')
        self.m, self.mode = m, mode
        self.chosen = None
        self.pending = bytearray()

    @property
    def name(self):
        t = self.resolve()
        return 'uart1' if t is self.m.uart1 else 'usb-cdc' if t is not None else f'{self.mode} (undecided)'

    def resolve(self):
        # a chip reset rebuilds UART1 (bytes the firmware sent before it are carried over, emu/soc.py chip_reset);
        # the USB host and its CDC pipe outlive resets
        if self.chosen is not None and self.chosen is not self.m.usbhost.cdc and self.chosen is not self.m.uart1:
            self.chosen = self.m.uart1
        if self.chosen is None:
            if self.mode == 'uart': self.chosen = self.m.uart1
            elif self.mode == 'usb': self.chosen = self.m.usbhost.cdc
            elif self.m.usbhost.dev is not None or self.m.usbhost.enumerations: self.chosen = self.m.usbhost.cdc
            elif self.m.uart1.reg.get(0x0C, 0): self.chosen = self.m.uart1        # UART INT_ENA: driver installed
            if self.chosen is not None and self.pending:
                self.chosen.host_write(bytes(self.pending)); self.pending.clear()
        return self.chosen

    def host_write(self, data):
        t = self.resolve()
        if t is None: self.pending += bytes(data)
        else: t.host_write(data)

    def host_read(self):
        t = self.resolve()
        return t.host_read() if t is not None else b''


class LinkBridge:
    def __init__(self, uart, port, host='127.0.0.1', log=True):
        self.uart = uart                      # any byte pipe: Uart, CdcAcm or AutoLink
        self.srv = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        self.srv.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        self.srv.bind((host, port))
        self.srv.listen(1)
        self.srv.setblocking(False)
        self.conn = None
        self.log = log
        self.port = self.srv.getsockname()[1]
        mode = getattr(uart, 'mode', None)
        what = f'transport {mode}' if mode else 'UART1' if hasattr(uart, 'rx_fifo') else 'USB CDC'
        if log: print(f'[link] M80 Link ({what}) bridged to tcp://{host}:{self.port}', file=sys.stderr, flush=True)
    def _say(self, msg):
        if self.log: print(f'[link] {msg}', file=sys.stderr, flush=True)
    def poll(self):
        try:
            c, addr = self.srv.accept()
            if self.conn: self.conn.close()
            c.setblocking(False); c.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
            self.conn = c
            self._say(f'client {addr[0]}:{addr[1]} connected')
        except BlockingIOError:
            pass
        if not self.conn:
            self.uart.host_read()             # nobody listening: discard, like an unplugged cable
            return
        try:
            while True:
                data = self.conn.recv(65536)
                if not data:
                    self._say('client disconnected'); self.conn.close(); self.conn = None; return
                self.uart.host_write(data)
        except BlockingIOError:
            pass
        except OSError as e:
            self._say(f'client error: {e}'); self.conn.close(); self.conn = None; return
        out = self.uart.host_read()
        if out:
            try:
                self.conn.setblocking(True); self.conn.sendall(out); self.conn.setblocking(False)
            except OSError as e:
                self._say(f'client error: {e}'); self.conn.close(); self.conn = None
    def close(self):
        if self.conn: self.conn.close()
        self.srv.close()
