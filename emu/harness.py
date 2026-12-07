"""Scriptable, headless test harness around the emulator.

    from emu.harness import Mass80
    kb = Mass80().boot()
    kb.tap(240, 240); kb.run_ms(500)
    kb.screenshot('out.png')

Host link (M80 Link protocol, firmware/ builds only) over whichever transport the firmware brings up -- UART1
(firmware/build, emulator profile) or USB CDC-ACM through the virtual USB host (firmware/build-hw); force one with
Mass80(fw, link='uart'|'usb'):

    kb = Mass80('firmware/build/m80fw.bin').boot()
    kb.link_request(0, 1, {'proto': 1, 'host': 'test'})      # control.HELLO -> response payload
    kb.link_event(1, 1, {'cpu': 123})                         # system.STATS EVT (no reply)
    kb.link.name                                              # 'uart1' or 'usb-cdc'; kb.usb is the USB host

Chip resets (emu/soc.py chip_reset) happen in place while the machine runs -- esp_restart(), watchdog stage resets,
and with Mass80(fw, faults='firmware') panics (abort() and friends run the firmware's own panic handler, which
restarts the chip; the default 'stop' ends the run with a fault, as before). kb.m stays the same object:

    kb.reset_count / kb.resets                                # how many / which ({'ms','kind','reason','why','download'})
    kb.power_cycle()                                          # power off and on: RAM, LP RAM and LP registers cleared
    kb.m.download_mode_requested                              # a core reset entered ROM download mode (FORCE_DOWNLOAD_BOOT
                                                              # or the flashing tool's reset; a CPU reset never does)
    kb.esptool_reset()                                        # the flashing tool's USB-Serial-JTAG reset into the ROM
                                                              # downloader (needs the USJ enumerated: kb.usb.usj_present)
    kb.set_touch_ready(300)                                   # the FT5x06's start-up time after its reset (None: never)
    kb.set_panel('none')                                      # M-Panel removed (all contacts high, 0xFF); board state,
    kb.set_touch_controller(False); kb.set_display(False)     # survives resets, like the touch finger and the SD card
    kb.nvs_set_u8('safemode', 'panel_seen', 0xDF)             # as if an earlier boot had stored it (before/between boots)
    kb.inject('before_display', 'abort', count=3)             # m80fw test build only (firmware/build.sh test)
"""
import os, re, struct, sys, zlib
from emu import soc
from emu.linkbridge import AutoLink
from emu.periph.pogo import PANELS

sys.path.insert(0, os.path.join(soc.ROOT, 'tools'))
import m80link  # noqa: E402  (reference protocol implementation)

class LinkError(Exception):
    """The firmware answered a request with an ERR frame."""
    def __init__(self, code, msg, frame):
        super().__init__(f'ERR {code}: {msg}')
        self.code, self.msg, self.frame = code, msg, frame

class Mass80:
    def __init__(self, fw=soc.DEFAULT_FW, sdcard=None, echo=False, flash_data=None, link='auto', faults='stop',
                 flash_image=None, chip_rev=None, insn_ns=None):
        """flash_image: boot a whole flash image (path or bytes, e.g. a real unit's dump) instead of `fw`, with its own
        partition table and NVS; chip_rev: (major, minor) the eFuses report (soc.REAL_UNIT_CHIP_REV); insn_ns: virtual
        ns per instruction (default 10 = 100 MIPS). See soc.build."""
        if faults not in ('stop', 'firmware'): raise ValueError(f'faults must be stop|firmware, not {faults!r}')
        self.lines = []
        def sink(line):
            self.lines.append(line)
            if echo: print(line, flush=True)
        self.m = soc.build(fw, uart_sink=sink, sdcard=sdcard, flash_data=flash_data, flash_image=flash_image,
                           chip_rev=chip_rev, insn_ns=insn_ns)
        self.m.forward_faults = faults == 'firmware'
        self._log_pos = 0
        self._seq = 0x100
        self._deframer = m80link.Deframer()
        self.link_rx = []          # frames received from the firmware and not consumed by link_call()
        self.link = AutoLink(self.m, link)   # host side of the M80 Link byte pipe (UART1 or USB CDC)
    @property
    def usb(self):
        """The virtual USB host on the connector (outlives chip resets)."""
        return self.m.usbhost
    # ---- chip resets and board state ----------------------------------------------------------
    @property
    def reset_count(self): return self.m.reset_count
    @property
    def resets(self): return self.m.resets
    def power_cycle(self):
        """Power off and on: everything but the board (flash, SD card, touch, M-Panel, USB host) starts over."""
        self.m.reset_request = None
        soc.chip_reset(self.m, 'power', soc.RST_POWERON, 'power cycle')
        self._deframer = m80link.Deframer()
        return self
    def esptool_reset(self):
        """What `esptool --before default_reset` does over the USB-Serial-JTAG: reset the chip into the ROM downloader.
        Returns False (and does nothing) when the host has no USJ enumerated -- the flashing tool cannot reach the
        chip. Takes effect at the next quantum (run the machine)."""
        return self.usb.esptool_reset()
    def wait_reset(self, timeout_ms=60_000, wall=600, since=None):
        """Run until the next chip reset after `since` resets (default: from now) has happened; returns its record.
        Pass since=kb.reset_count taken *before* an action that may already restart the chip while it runs (a tap)."""
        n = self.m.reset_count if since is None else since
        target = self.m.time_ns + int(timeout_ms * 1e6)
        r = self.m.run(until=lambda: self.m.reset_count > n or self.m.time_ns >= target, wall=wall) if self.m.reset_count <= n else None
        if r: raise RuntimeError(f'firmware fault: {r}\n' + '\n'.join(self.lines[-25:]))
        if self.m.reset_count <= n: raise TimeoutError(f'no chip reset within {timeout_ms} ms\n' + '\n'.join(self.lines[-15:]))
        return self.m.resets[n]
    def set_panel(self, panel):
        """The M-Panel on the pogo contacts (board state: survives chip resets and power cycles). By the vendor 0.13.4
        rule (re/FINDINGS.md 10.2 (a)): 'dark' (0xDF, contact 5 grounded -- the default board), 'snowMonster' (0xEF),
        'none' (0xFF: no panel, every contact high), or a raw contact value (int, bit n = contact n). True / False
        are 'dark' / 'none'."""
        if panel is True: panel = 'dark'
        elif panel is False: panel = 'none'
        v = PANELS[panel] if isinstance(panel, str) else int(panel)
        if not 0 <= v <= 0xFF: raise ValueError(f'contact value {v:#x} out of range')
        self.m.pogo.set_value(v); return self
    def nvs_set_u8(self, namespace, key, value):
        """Store a u8 in the board's NVS partition the way ESP-IDF's NVS would (a new entry in the active page, any
        older entry of that key marked erased) -- as if an earlier boot had written it. Only between boots (before
        the first one, or with the chip in reset): a running firmware keeps its own view of NVS in RAM."""
        nvs_set_u8(self.m.flash.data, NVS_OFFSET, NVS_SIZE, namespace, key, value); return self
    def nvs_get_u8(self, namespace, key):
        """The live u8 namespace/key in the board's NVS partition, or None."""
        return nvs_get_u8(bytes(self.m.flash.data[NVS_OFFSET:NVS_OFFSET + NVS_SIZE]), namespace, key)
    def set_touch_controller(self, present):
        """FT5x06 answering on I2C (True) or absent / NACKing (False); takes effect immediately and across resets."""
        b = self.m.board; b.touch_attached = bool(present)
        for bus in self.m.i2c:
            if present: bus.attach(0x38, b.touch)
            else: bus.slaves.pop(0x38, None)
        return self
    def set_touch_power_on(self, starts=True):
        """Whether the FT5x06 starts by itself at power-on (RSTN pulled up on the board, the default) or is held in
        reset until GPIO22 first drives it high (emu/periph/i2c.py). Takes effect at the next power-on (power_cycle()),
        board state."""
        self.m.board.touch.starts_at_power_on = bool(starts)
        return self
    def set_touch_ready(self, ms=None, id_blank=False):
        """The FT5x06's start-up time after its reset (emu/periph/i2c.py: no valid report before it; None = it never
        starts) and whether its identification registers stay blank. Board state: survives chip resets."""
        self.m.board.touch.ready_ms = ms
        self.m.board.touch.id_blank = id_blank
        return self
    def set_display(self, connected):
        """LCD on the DSI link (True) or not answering (False: DSI reads never complete, the bring-up hangs)."""
        self.m.board.panel_connected = bool(connected); self.m.panel.connected = bool(connected); return self
    INJECT_STAGES = {'before_display': 1, 'sd_mount': 2, 'after_usb': 3, 'link_task': 4, 'ui_task': 5, 'safe_mode': 6}
    INJECT_ACTIONS = {'abort': 1, 'hang': 2, 'hang_irq_off': 3}
    def inject(self, stage, action='abort', count=1):
        """Arm the m80fw test build's debug hook (components/safemode, CONFIG_M80_SAFEMODE_DEBUG): at `stage` the
        firmware aborts or hangs, `count` times (the request lives in RTC memory, so it survives the resets it
        causes; a power cycle clears it). Needs faults='firmware' for 'abort'."""
        addr = self.m.sym_by_name.get('safemode_dbg')
        if addr is None: raise RuntimeError('no safemode_dbg symbol: not an m80fw test build (firmware/build.sh test)')
        import struct
        self.m.write(addr, struct.pack('<4I', 0x44424721, self.INJECT_STAGES[stage], self.INJECT_ACTIONS[action], count))
        return self
    # ---- time ---------------------------------------------------------------------------
    @property
    def ms(self): return self.m.time_ns / 1e6
    def run_ms(self, ms, wall=None):
        """Advance virtual time by ms milliseconds."""
        target = self.m.time_ns + int(ms * 1e6)
        # a positive request always advances: `while kb.ms < end: kb.run_ms(end - kb.ms)` can be left a float
        # rounding error short of `end` (e.g. 1.8e-12 ms), which would otherwise loop forever without moving time
        if ms > 0 and target <= self.m.time_ns: target = self.m.time_ns + 1
        r = self.m.run(until=lambda: self.m.time_ns >= target, wall=wall)
        if r: raise RuntimeError(f'firmware fault: {r}\n' + '\n'.join(self.lines[-25:]))
        return self
    def wait_log(self, pattern, timeout_ms=30_000, wall=300):
        """Run until a UART line matching pattern appears (searching from the last match onwards)."""
        rx = re.compile(pattern)
        def found():
            for i in range(self._log_pos, len(self.lines)):
                if rx.search(self.lines[i]): self._log_pos = i + 1; return True
            return False
        target = self.m.time_ns + int(timeout_ms * 1e6)
        r = self.m.run(until=lambda: found() or self.m.time_ns >= target, wall=wall)
        if r: raise RuntimeError(f'firmware fault: {r}\n' + '\n'.join(self.lines[-25:]))
        if not found() and not any(rx.search(l) for l in self.lines[self._log_pos:]):
            if self.m.time_ns >= target or True:
                last = '\n'.join(self.lines[-15:])
                if not any(rx.search(l) for l in self.lines): raise TimeoutError(f'no log line matching {pattern!r}\n{last}')
        return self
    def boot(self, wall=600):
        """Run from reset until app_main has returned (UI created)."""
        return self.wait_log(r'main_task: Returned from app_main', timeout_ms=120_000, wall=wall)
    # ---- inputs -------------------------------------------------------------------------
    def touch_down(self, x, y): self.m.touch.press(x, y); return self
    def touch_up(self): self.m.touch.release(); return self
    def tap(self, x, y, hold_ms=80):
        self.touch_down(x, y).run_ms(hold_ms); return self.touch_up().run_ms(60)
    def swipe(self, x0, y0, x1, y1, ms=250, steps=12):
        for i in range(steps + 1):
            t = i / steps
            self.touch_down(x0 + (x1 - x0) * t, y0 + (y1 - y0) * t).run_ms(ms / steps)
        return self.touch_up().run_ms(60)
    def set_gpio(self, pin, level): self.m.gpio.set_input(pin, level); return self
    # ---- host link (UART1 or USB CDC) ----------------------------------------------------
    def link_send(self, frame_bytes):
        """Put raw bytes on the link (a pre-encoded frame, garbage, ...)."""
        self.link.host_write(frame_bytes); return self
    def link_poll(self):
        """Collect and decode whatever the firmware has sent; returns the new frames."""
        frames = self._deframer.feed(self.link.host_read())
        self.link_rx += frames
        return frames
    def next_seq(self):
        self._seq = (self._seq + 1) & 0xFFFF
        return self._seq
    def link_call(self, chan, method, payload=None, kind=m80link.REQ, timeout_ms=3000, raw_payload=None, seq=None):
        """Send a REQ and run until the matching RSP/ERR arrives. Returns the decoded frame dict."""
        seq = self.next_seq() if seq is None else seq
        self.link_send(m80link.encode(chan, kind, seq, method, payload, raw_payload=raw_payload))
        def match():
            self.link_poll()
            for i, f in enumerate(self.link_rx):
                if f['chan'] == chan and f['seq'] == seq and f['kind'] in (m80link.RSP, m80link.ERR):
                    return self.link_rx.pop(i)
            return None
        got = []
        target = self.m.time_ns + int(timeout_ms * 1e6)
        def until():
            f = match()
            if f is not None: got.append(f); return True
            return self.m.time_ns >= target
        r = self.m.run(until=until)
        if r: raise RuntimeError(f'firmware fault: {r}\n' + '\n'.join(self.lines[-25:]))
        if not got: raise TimeoutError(f'no reply to chan={chan} method={method} seq={seq} within {timeout_ms} ms')
        return got[0]
    def link_request(self, chan, method, payload=None, timeout_ms=3000, raw_payload=None):
        """Request/response round trip; returns the response payload or raises LinkError on ERR."""
        f = self.link_call(chan, method, payload, timeout_ms=timeout_ms, raw_payload=raw_payload)
        if f['kind'] == m80link.ERR:
            p = f['payload'] or {}
            raise LinkError(p.get('code'), p.get('msg'), f)
        return f['payload']
    def link_event(self, chan, method, payload=None):
        """Send an EVT (fire and forget)."""
        return self.link_send(m80link.encode(chan, m80link.EVT, self.next_seq(), method, payload))
    def link_get(self, key, **kw):
        """control.GET convenience: returns the value."""
        return self.link_request(m80link.CH_CONTROL, 7, {'key': key}, **kw)['value']
    def link_set(self, key, value, **kw):
        return self.link_request(m80link.CH_CONTROL, 6, {'key': key, 'value': value}, **kw)
    # ---- outputs ------------------------------------------------------------------------
    def image(self): return self.m.panel.image()
    def screenshot(self, path):
        img = self.image()
        if img is None: raise RuntimeError('no frame presented yet')
        img.save(path); return path
    def log_since(self, n=0): return self.lines[n:]


# ---- ESP-IDF NVS (v2 page format, nvs_flash/src/nvs_page.hpp, nvs_types.hpp), for nvs_set_u8 / nvs_get_u8 ---------------
# 4096-byte pages: header (state u32, seq u32, version u8 = 0xFE, 19 reserved bytes, CRC-32 of bytes 4..28), entry
# state table (2 bits per entry: 3 empty, 2 written, 0 erased), 126 entries of 32 bytes: ns u8, type u8, span u8,
# chunk u8, CRC-32 (of the other 28 bytes), key[16], data[8]. Namespace names are u8 entries in namespace 0 whose value
# is the namespace index. CRCs are esp_rom_crc32_le(0xffffffff, ...) = zlib.crc32(..., 0xFFFFFFFF).
NVS_OFFSET, NVS_SIZE = 0x9000, 0x6000          # the vendor partition table's nvs partition (emu/flash.py)
NVS_PAGE, NVS_ENTRIES = 4096, 126
NVS_ACTIVE, NVS_FULL, NVS_FREEING, NVS_EMPTY_PAGE = 0xFFFFFFFE, 0xFFFFFFFC, 0xFFFFFFF8, 0xFFFFFFFF
NVS_U8 = 0x01


def _nvs_crc(b): return zlib.crc32(bytes(b), 0xFFFFFFFF)


def _nvs_state(page, i): return (page[32 + i // 4] >> ((i % 4) * 2)) & 3


def _nvs_live(part):
    """(page offset, seq, index, entry bytes) of every written entry with a good CRC in a page NVS would read."""
    for po in range(0, len(part), NVS_PAGE):
        page = part[po:po + NVS_PAGE]
        state, seq = struct.unpack_from('<II', page, 0)
        if state not in (NVS_ACTIVE, NVS_FULL, NVS_FREEING) or struct.unpack_from('<I', page, 28)[0] != _nvs_crc(page[4:28]):
            continue
        i = 0
        while i < NVS_ENTRIES:
            if _nvs_state(page, i) != 2: i += 1; continue
            e = bytes(page[64 + 32 * i:96 + 32 * i])
            if struct.unpack_from('<I', e, 4)[0] != _nvs_crc(e[0:4] + e[8:32]): i += 1; continue
            yield po, seq, i, e
            span = e[2]
            i += span if 1 <= span <= NVS_ENTRIES - i else 1


def _nvs_key(e): return e[8:24].split(b'\0')[0].decode('ascii', 'replace')


def _nvs_ns_index(part, namespace):
    hits = [(seq, i, e[24]) for _, seq, i, e in _nvs_live(part) if e[0] == 0 and e[1] == NVS_U8 and _nvs_key(e) == namespace]
    return max(hits)[2] if hits else None


def nvs_get_u8(part, namespace, key):
    """The live u8 namespace/key of an NVS partition image (the newest entry), or None."""
    ns = _nvs_ns_index(part, namespace)
    if ns is None: return None
    hits = [(seq, i, e[24]) for _, seq, i, e in _nvs_live(part) if e[0] == ns and e[1] == NVS_U8 and _nvs_key(e) == key]
    return max(hits)[2] if hits else None


def nvs_set_u8(flash, base, size, namespace, key, value):
    """Write namespace/key = value (u8) into the NVS partition at flash[base:base+size] in place, as NVS would: in the
    active page (activating the first empty page if there is none), after a new namespace entry if needed, and with
    every older entry of the key marked erased. Flash semantics: bits are only ever cleared."""
    def part(): return bytes(flash[base:base + size])
    def program(off, data):
        for k, b in enumerate(data): flash[base + off + k] &= b
    def mark(po, i, state):
        program(po + 32 + i // 4, bytes([0xFF & ~((~state & 3) << ((i % 4) * 2))]))
    pages = [(po,) + struct.unpack_from('<II', flash, base + po) for po in range(0, size, NVS_PAGE)]
    active = next((po for po, st, _ in pages if st == NVS_ACTIVE), None)
    if active is None:
        active = next(po for po, st, _ in pages if st == NVS_EMPTY_PAGE)
        seq = max([s for _, st, s in pages if st != NVS_EMPTY_PAGE] or [-1]) + 1
        hdr = bytearray(struct.pack('<II', NVS_ACTIVE, seq) + bytes([0xFE]) + b'\xFF' * 19 + b'\0\0\0\0')
        struct.pack_into('<I', hdr, 28, _nvs_crc(hdr[4:28]))
        program(active, hdr)

    def append(ns_index, k, v):
        page = flash[base + active:base + active + NVS_PAGE]
        used = [i for i in range(NVS_ENTRIES) if _nvs_state(page, i) != 3]
        i = used[-1] + 1 if used else 0
        if i >= NVS_ENTRIES: raise RuntimeError('NVS test helper: the active page is full')
        e = bytearray(bytes([ns_index, NVS_U8, 1, 0xFF]) + b'\0' * 4 + k.encode().ljust(16, b'\0') + bytes([v]) + b'\xFF' * 7)
        struct.pack_into('<I', e, 4, _nvs_crc(e[0:4] + e[8:32]))
        program(active + 64 + 32 * i, e)
        mark(active, i, 2)

    ns = _nvs_ns_index(part(), namespace)
    if ns is None:
        taken = {e[24] for _, _, _, e in _nvs_live(part()) if e[0] == 0 and e[1] == NVS_U8}
        ns = next(n for n in range(1, 255) if n not in taken)
        append(0, namespace, ns)
    for po, _, i, e in list(_nvs_live(part())):
        if e[0] == ns and e[1] == NVS_U8 and _nvs_key(e) == key: mark(po, i, 0)
    append(ns, key, value & 0xFF)
