"""Virtual USB host for the emulated ESP32-P4 USB device controllers (emu/periph/usb_otg.py).

    host = m.usbhost                     # created by emu.soc.build(); a ticker driven by virtual time
    m.run(...)                           # firmware pulls D+ up -> host debounces, resets and enumerates it
    host.state                           # 'detached' | 'attached' | 'configured' | 'failed' | 'unplugged'
    host.desc                            # parsed descriptors: device, configuration, interfaces, endpoints, strings
    host.cdc.host_write(b'...')          # CDC-ACM data interface as a byte pipe (same API as emu/periph/uart.py)
    host.cdc.host_read() -> bytes
    host.reset() / suspend() / resume() / unplug() / plug()   # bus events, take effect while the machine runs
    host.control(bmRequestType, bRequest, wValue, wIndex, length_or_data) -> ControlRequest (done/result/error)

What the host does, like a real one: waits for the pull-up, 100 ms attach debounce, 10 ms bus reset, GET_DESCRIPTOR
(device, 64 bytes at address 0), SET_ADDRESS (a new address per enumeration), GET_DESCRIPTOR device / configuration
(9 bytes, then wTotalLength) / string 0 + every string the descriptors reference / device qualifier and the
Microsoft OS string 0xEE (both may STALL, as on a full-speed TinyUSB device), SET_CONFIGURATION, then for a
CDC-ACM function SET_LINE_CODING (115200 8N1) and SET_CONTROL_LINE_STATE (DTR | RTS).  After that it runs the
data pipes: bulk IN (reads into `cdc.rx` unless the reader is paused or `cdc.rx_limit` is reached -- that is the
back-pressure knob), bulk OUT (sends `cdc.tx` in max-packet chunks, ACK-paced), and the interrupt IN
notification endpoint.  Data toggles are tracked on both sides; a mismatch is counted (`toggle_errors` here,
`stats['toggle_err']` on the device) and the duplicate is discarded.

Timing, all in *virtual* time (the machine's time_ns), so runs are deterministic: transactions are issued from
`tick()` between CPU quanta, at most one per 50 us of virtual time (~19 full-speed bulk packets per 1 ms frame).
A NAKed transaction is not polled: the device model calls back whenever the firmware touches an endpoint or
device control register and only then is the transaction retried -- a NAK has no guest-visible effect, so this
equals continuous polling.  The stages of one control transfer follow each other at once (as a host controller
does), but consecutive control transfers are at least 1 ms apart (host software latency; TinyUSB's dwc2 driver would
otherwise see a SETUP before the previous transfer's status-stage completion, as it services OEPINT before IEPINT).
Bus reset 10 ms, reset recovery 10 ms, SET_ADDRESS recovery 2 ms, suspend after 3 ms of idle bus, resume
signalling 20 ms, control-transfer timeout 5 s.  SOFs are only delivered to a device that unmasks the SOF interrupt.

Board wiring: the connector is on FSLS PHY 0 ([inferred], see emu/periph/usb_otg.py).  A full-speed core routed to
the other PHY is attached anyway, with a warning in `phy_warning` / `events`; `require_phy=0` makes the host strict.

USB-Serial-JTAG (emu/periph/usj.py): the chip's fixed-function device shares the FSLS PHY mux with USB_OTG11. At
power-on it is on the connector (PHY 0); the stock firmware and m80fw's hw profile move it away when they route
the connector to the OTG core. `usj_present` says whether it is on the bus now (`devices()` lists what the host
sees: the USJ as 303a:1001 and/or the enumerated OTG device), `usj_rx` / `usj_lines()` are its console output as
a terminal on the host would have received it. Its enumeration is not modelled, only its presence.

The line and the hub port (docs/contracts/safemode "USB in safe mode"; a hypothesis built on ONE hardware observation,
the unit on its first flash): exactly one function at a time pulls D+ up on the connector (`line_owner()`: the USJ if
routed and padded, else an OTG core that is connected and routed there). The host's port notices a disconnect only
when the line is seen without a pull-up -- here: at a tick between CPU quanta, i.e. a gap of at least one quantum
(200 us at 100 MIPS; the spec's TDDIS is 2.5 us) -- and only then enumerates whatever pulls up next. A hand-over from
one function to the other within a quantum (flash-1's "mux back + USJ pad on", three register writes) is no
disconnect: the port stays enabled for the device it enumerated, which no longer answers (its transactions time out,
the session fails), and the USJ on the line is never enumerated (`usj_present` stays False) although it receives the
SOFs of the enabled port -- what the unit did after `reboot --mode safe`. `usj_present` is True only for a USJ the host
has actually reset and enumerated since it last connected (`USJ attach debounce + bus reset`, which also sets the USJ's
BUS_RESET interrupt bit); at power-on (and after a power cycle) the USJ counts as enumerated at once, as the host does
during the ROM and bootloader, which the emulator does not run.
`usj_needs_full_reset` (default False) encodes the alternative hypothesis layer (b) guards against: after the link port
has used the connector, the USJ does not answer again until the chip has been through an RTC-domain or power reset.

The USJ's pad (hardware, 0.1.1 on the unit; emu/periph/usj.py): USB_PAD_ENABLE = 0 does not take its D+ pull-up off.
A USJ on the line with its pad off is a connected device that does not answer: the host's enumeration of it fails,
and the host tries again USJ_ENUM_RETRY_NS later, up to USJ_ENUM_TRIES times while it stays connected (then it gives
up until the next connect). An enumerated USJ whose pad goes off and on again is simply silent meanwhile: no
disconnect, no new bus reset (the Flash mode button of 0.1.1 on the unit). The retry period is fitted to two hardware
observations of 0.1.1 (layer (a): the USJ, pad off, pulled up at the release before the restart, attached ~2.6 s
later; the first host reset came 1.69 s after the attach on a normal start, the console appeared 4.1 s after
`reboot --mode safe`): one attempt after the debounce, then every 2 s. Other host schedules would fit as well.

Chip resets (emu/soc.py): the host outlives them. A CPU or core reset leaves the USB peripherals running (the same
controller objects go on, the host keeps its view); an RTC-domain reset rebuilds them and is a disconnect (on the
unit the console vanished at layer (b)'s RTC reset and was back 0.68 s later): the fresh USJ, pad on, connects and is
enumerated; a power cycle is a disconnect. Counters, events, received data and the USJ console are kept.

Not modelled: hubs, more than one device, low speed, isochronous transfers, split transactions, bInterval
scheduling of interrupt endpoints (the notification endpoint is serviced as soon as the device arms it), CRC/bit
errors, and VBUS (ESP-IDF forces the session-valid signals in device mode, so an unplug is seen by the firmware as
a suspend, exactly as on the real chip).
"""
import struct, sys

GET_STATUS, CLEAR_FEATURE, SET_FEATURE, SET_ADDRESS, GET_DESCRIPTOR = 0, 1, 3, 5, 6
GET_CONFIGURATION, SET_CONFIGURATION = 8, 9
DT_DEVICE, DT_CONFIG, DT_STRING, DT_INTERFACE, DT_ENDPOINT, DT_QUALIFIER, DT_IAD = 1, 2, 3, 4, 5, 6, 11
CDC_SET_LINE_CODING, CDC_GET_LINE_CODING, CDC_SET_CONTROL_LINE_STATE = 0x20, 0x21, 0x22
XFER_TYPES = ('control', 'isochronous', 'bulk', 'interrupt')

MS = 1_000_000
SLEEP, EVENT, SLOT = 'sleep', 'event', 'slot'


class UsbError(Exception): pass
class Stall(UsbError): pass
class Timeout(UsbError): pass


class ControlRequest:
    """A control transfer queued with UsbHost.control(); filled in when the transfer finishes."""
    def __init__(self, setup, data):
        self.setup, self.data = setup, data
        self.done = False; self.result = None; self.error = None


class _Task:
    __slots__ = ('name', 'gen', 'kind', 'until', 'seen', 'started')
    def __init__(self, name, gen):
        self.name, self.gen = name, gen
        self.kind, self.until, self.seen, self.started = SLOT, None, -1, False


def parse_config(raw):
    """Configuration descriptor blob -> dict with interfaces (endpoints, class-specific descriptors) and IADs."""
    cfg = {'raw': raw, 'interfaces': [], 'iads': []}
    i = 0; itf = None
    while i + 2 <= len(raw):
        ln, dt = raw[i], raw[i + 1]
        if ln < 2: break
        d = raw[i:i + ln]
        if dt == DT_CONFIG:
            _, _, total, nitf, val, istr, attr, power = struct.unpack_from('<BBHBBBBB', d)
            cfg.update(wTotalLength=total, bNumInterfaces=nitf, bConfigurationValue=val, iConfiguration=istr,
                       bmAttributes=attr, bMaxPower=power)
        elif dt == DT_IAD:
            cfg['iads'].append(dict(zip(('bFirstInterface', 'bInterfaceCount', 'bFunctionClass', 'bFunctionSubClass',
                                         'bFunctionProtocol', 'iFunction'), d[2:8])))
        elif dt == DT_INTERFACE:
            itf = dict(zip(('bInterfaceNumber', 'bAlternateSetting', 'bNumEndpoints', 'bInterfaceClass',
                            'bInterfaceSubClass', 'bInterfaceProtocol', 'iInterface'), d[2:9]))
            itf['endpoints'] = []; itf['functional'] = []
            cfg['interfaces'].append(itf)
        elif dt == DT_ENDPOINT and itf is not None:
            addr, attr, mps, ival = struct.unpack_from('<BBHB', d, 2)
            itf['endpoints'].append({'bEndpointAddress': addr, 'bmAttributes': attr, 'type': XFER_TYPES[attr & 3],
                                     'wMaxPacketSize': mps & 0x7FF, 'bInterval': ival})
        elif itf is not None:
            itf['functional'].append(bytes(d))
        i += ln
    return cfg


def parse_device(d):
    keys = ('bLength', 'bDescriptorType', 'bcdUSB', 'bDeviceClass', 'bDeviceSubClass', 'bDeviceProtocol',
            'bMaxPacketSize0', 'idVendor', 'idProduct', 'bcdDevice', 'iManufacturer', 'iProduct', 'iSerialNumber',
            'bNumConfigurations')
    return dict(zip(keys, struct.unpack_from('<BBHBBBBHHHBBBB', d)))


class CdcAcm:
    """Host side of a CDC-ACM function: the data interface as a byte pipe.

    host_write()/host_read() match emu/periph/uart.py, so the harness and the TCP bridge work unchanged.
    Bytes written before the function is configured wait in `tx` and go out once it is."""
    def __init__(self, host):
        self.host = host
        self.tx = bytearray()               # host -> device, not yet acknowledged by the device
        self.rx = bytearray()               # device -> host, not yet collected by host_read()
        self.reading = True                 # False: no IN tokens (the host application is not reading)
        self.rx_limit = None                # stop issuing IN tokens while len(rx) >= rx_limit
        self.zlp_out = False                # terminate OUT transfers that are a multiple of wMaxPacketSize with a ZLP
        self.dtr = self.rts = True          # line state asserted when the function is configured
        self.line_coding = (115200, 0, 0, 8)
        self.notifications = []             # raw packets from the notification endpoint
        self.in_packets = self.out_packets = self.zlps = 0
        self.out_naks = 0                   # bulk OUT transactions the device NAKed (it had no buffer: flow control)
        self.in_sizes = []                  # sizes of the last bulk IN packets (bounded), for ZLP checks
        self.bytes_in = self.bytes_out = 0
        self.comm_itf = self.data_itf = None
        self.ep_in = self.ep_out = self.ep_notif = None
        self.mps_in = self.mps_out = 64

    @property
    def configured(self): return self.host.state == 'configured' and self.ep_in is not None

    def host_write(self, data):
        self.tx += bytes(data); self.host.poke()

    def host_read(self):
        out = bytes(self.rx); self.rx.clear()
        if out and self.rx_limit is not None: self.host.poke()
        return out

    def pause(self): self.reading = False
    def resume(self): self.reading = True; self.host.poke()

    def set_control_line_state(self, dtr=True, rts=True):
        """Queue SET_CONTROL_LINE_STATE; returns the ControlRequest."""
        self.dtr, self.rts = dtr, rts
        return self.host.control(0x21, CDC_SET_CONTROL_LINE_STATE, (1 if dtr else 0) | (2 if rts else 0),
                                 self.comm_itf or 0)


class UsbHost:
    XACT_NS = 50_000
    MAX_SLOTS = 20
    ATTACH_DEBOUNCE_NS = 100 * MS
    RESET_NS = 10 * MS
    RESET_RECOVERY_NS = 10 * MS
    SET_ADDRESS_RECOVERY_NS = 2 * MS
    SUSPEND_IDLE_NS = 3 * MS
    RESUME_NS = 20 * MS
    CONTROL_TIMEOUT_NS = 5000 * MS
    CONTROL_GAP_NS = 1 * MS                 # host software latency between two control transfers
    DISCONNECT_NOTICE_NS = 0                # a line seen without pull-up at a tick is a disconnect (module docstring)
    USJ_ENUM_RETRY_NS = 2000 * MS           # a USJ that did not answer its enumeration: tried again this much later
    USJ_ENUM_TRIES = 5                      # ... this many attempts per connect

    def __init__(self, m, controllers, board_phy=0, require_phy=None, verbose=False):
        self.m = m
        self.ctrls = list(controllers)
        for c in self.ctrls: c.listener = self.poke
        self.board_phy = board_phy          # FSLS PHY the board's connector is wired to ([inferred], see usb_otg.py)
        self.require_phy = require_phy      # None: attach whatever the OTG11 routing is; 0/1: only that PHY
        self.verbose = verbose
        self.ev = 0                         # bumped by the device model (firmware writes) and by host API calls
        self.ev_handled = -1
        self.tasks = []
        self.slots = self.MAX_SLOTS; self.slot_t = 0
        self.dev = None                     # controller currently on the bus
        self.state = 'detached'
        self.plugged = True
        self.bus = 'idle'                   # 'idle' | 'reset' | 'active' | 'suspending' | 'suspended' | 'resuming'
        self.addr = 0
        self.next_addr = 1
        self.speed = None
        self.mps0 = 64
        self.toggles = {}
        self.toggle_errors = 0
        self.desc = None
        self.enumerations = 0
        self.phy_warning = None
        self.error = None
        self.events = []                    # (virtual ms, text): what the host did / saw
        self.ctl_queue = []
        self.ctl_ready_ns = 0
        self.next_sof = None
        self.sofs = 0
        self.cdc = CdcAcm(self)
        self.usj = None                     # chip-side USB-Serial-JTAG model (emu/periph/usj.py), rebound on reset
        self.usj_rx = bytearray()           # its console output, as received by the host
        self.usj_was_present = None
        self.usj_attaches = 0
        # the hub port (see the module docstring)
        self.port_connected = False         # the port sees a device (a pull-up) since its last noticed disconnect
        self.port_dev = None                # what the host enumerated there: the USJ model or an OTG controller
        self.port_enabled = False           # a bus reset has completed: SOFs go to whatever is on the line
        self.line_free_since = None         # ns: the line has had no pull-up since then (None: pulled up)
        self.last_owner = None
        self.stale_logged = None
        self.usj_enumerated = False
        self.usj_sof_epoch = 0
        self.usj_frame_frozen = 0
        self.usj_needs_full_reset = False   # alternative hypothesis (layer b): see the module docstring
        self.usj_enum_failures = 0          # enumerations of a USJ that did not answer (pad off)
        self.usj_dirty = False              # the link port has used the connector since the last full reset
        self.disconnects = 0

    # ------------------------------------------------------------------------------------- USB-Serial-JTAG
    @property
    def usj_present(self):
        """The chip's USB-Serial-JTAG device (303a:1001) is on the bus for the host: on the connector (cable plugged,
        routed, pulled up) and enumerated by the host since its port last saw a connect."""
        return (self.plugged and self.usj is not None and self.usj.on_bus(self.board_phy) and self.port_connected
                and self.port_dev is self.usj and self.usj_enumerated and self.usj.answers())

    def line_owner(self):
        """What pulls D+ up on the connector now: the USJ model, an OTG controller, or None."""
        if not self.plugged: return None
        usj = self.usj if self.usj is not None and self.usj.on_bus(self.board_phy) else None
        for c in self.ctrls:
            if not c.bus_attached(): continue
            phy = c.fs_phy()
            if phy is None or phy == self.board_phy:
                if usj is None: return c
                continue
            # (a misrouted core is reported even while a USJ -- pad off, still pulled up -- holds the line)
            msg = (f'{c.name} is routed to FSLS PHY {phy} but the connector is on PHY {self.board_phy} '
                   '(the stock firmware swaps the PHYs via LP_SYS.USB_CTRL before starting TinyUSB)')
            if self.require_phy is not None:
                if self.phy_warning != msg: self.phy_warning = msg; self._log('not attaching: ' + msg)
                continue
            if self.phy_warning != msg: self.phy_warning = msg; self._log('warning: ' + msg)
            if usj is None: return c
        return usj

    def _dev_on_line(self): return self.dev is not None and self.line_owner() is self.dev

    def usj_sof_active(self):
        """An enabled port sends SOFs to whatever is on the line -- also to a USJ it never enumerated."""
        return self.port_connected and self.port_enabled and self.line_owner() is self.usj and self.usj.answers()

    def usj_frame(self):
        if self.usj_sof_active():
            self.usj_frame_frozen = (self.m.time_ns - self.usj_sof_epoch) // MS
        return self.usj_frame_frozen

    def esptool_reset(self):
        """The flashing tool's reset into the ROM downloader (esptool's USB-JTAG sequence: RTS reset with DTR set,
        through the USJ). Only possible while the host has the USJ enumerated; returns whether it was issued."""
        if not self.usj_present:
            self._log('flashing tool: no USB-Serial-JTAG on the bus, cannot reset the chip into the downloader')
            return False
        self._log('flashing tool: USB-Serial-JTAG reset into the ROM downloader (DTR + RTS)')
        self.m.request_download_reset()
        return True

    def power_on(self):
        """The chip has just been powered: a USJ on the line was enumerated during the ROM (not run here)."""
        self.port_connected = self.port_enabled = False; self.port_dev = None; self.usj_enumerated = False
        self.usj_dirty = False
        o = self.line_owner()
        self.line_free_since = None if o is not None else self.m.time_ns
        self.last_owner = o
        if o is self.usj and o is not None:
            self.port_connected = self.port_enabled = True; self.port_dev = o; self.usj_enumerated = True
            self.usj_sof_epoch = self.m.time_ns
            o.bus_reset()
        self.poke()

    def usj_receive(self, data): self.usj_rx += data

    def usj_lines(self):
        """Console lines received over the USB-Serial-JTAG so far."""
        return bytes(self.usj_rx).decode('utf-8', 'replace').replace('\r', '').split('\n')

    def devices(self):
        """What a host would list on this port now: the USJ and/or the OTG device once enumerated."""
        out = []
        if self.usj_present:
            from emu.periph.usj import VID, PID, PRODUCT
            out.append({'kind': 'usb-serial-jtag', 'vid': VID, 'pid': PID, 'product': PRODUCT})
        if self.dev is not None and self.state == 'configured' and self.desc and self._dev_on_line():
            d = self.desc['device']; s = self.desc.get('strings', {})
            out.append({'kind': 'otg', 'vid': d['idVendor'], 'pid': d['idProduct'], 'product': s.get(d['iProduct']),
                        'cdc': self.cdc.ep_in is not None})
        return out

    def _watch_usj(self):
        p = self.usj_present
        if p != self.usj_was_present:
            if self.usj_was_present is not None or p:
                self._log('USB-Serial-JTAG (303a:1001) ' + ('attached' if p else 'detached'))
            if p: self.usj_attaches += 1
            self.usj_was_present = p
        if p and self.usj.fifo: self.usj.drain()

    def chip_reset(self, controllers, usj, kind='power'):
        """The chip behind the connector was reset (kind as in emu/soc.py chip_reset). A CPU or core reset keeps the
        USB peripherals: same objects, the host's view goes on. An RTC-domain reset rebuilds them: the line goes to
        the fresh USJ at once (no disconnect seen; whatever the host enumerated is gone but its port stays enabled).
        A power cycle is a disconnect, then a power-on."""
        same = list(controllers) == self.ctrls and usj is self.usj
        if kind in ('cpu', 'system') and same:
            self._log(f'chip reset ({kind}): the USB peripherals keep running')
            self.poke()
            return
        if kind == 'power':
            self._cancel_tasks()
            if self.dev is not None: self._log(f'chip reset: {self.dev.name} gone')
            self._port_disconnect('power off')
        else:
            self._log(f'chip reset ({kind}): USB peripherals rebuilt')
            self.usj_dirty = False
            self._cancel_tasks()
            self._port_disconnect(f'{kind} reset')      # the unit: the console went and came back 0.68 s later
            self.line_free_since = self.m.time_ns
        self.ctrls = list(controllers)
        for c in self.ctrls: c.listener = self.poke
        self.usj = usj
        if usj is not None: usj.host = self
        if kind == 'power':
            self.state = 'detached' if self.plugged else 'unplugged'; self.bus = 'idle'
            self.cdc.ep_in = None; self.cdc.tx.clear(); self.next_sof = None; self.speed = None
            self.power_on()
        self.poke()

    # ------------------------------------------------------------------------------------- public API
    def poke(self): self.ev += 1

    def control(self, bmRequestType, bRequest, wValue=0, wIndex=0, length_or_data=0):
        """Queue a control transfer (runs after enumeration, in order). length_or_data: wLength for IN requests,
        the data stage bytes for OUT requests."""
        data = length_or_data if isinstance(length_or_data, (bytes, bytearray)) else b''
        length = length_or_data if isinstance(length_or_data, int) else len(data)
        req = ControlRequest((bmRequestType, bRequest, wValue, wIndex, length), bytes(data))
        self.ctl_queue.append(req); self.poke()
        return req

    def reset(self):
        """Bus reset (e.g. the host driver recovering): the device is reset and enumerated again."""
        if self.dev is None: return
        self._cancel_tasks()
        self.state = 'attached'; self.cdc.ep_in = None
        self._log('bus reset requested')
        self._spawn('session', self._session(debounce=False))

    def suspend(self):
        """Stop SOFs: the device sees an idle bus and, 3 ms later, a suspend."""
        if self.dev is None or self.bus not in ('active',): return
        self.bus = 'suspending'
        self._log('suspend: bus idle')
        self._spawn('suspend', self._suspend_seq())

    def resume(self):
        """Host-initiated resume: K state for 20 ms, then SOFs again."""
        if self.dev is None or self.bus not in ('suspended', 'suspending'): return
        self._spawn('resume', self._resume_seq())

    def unplug(self):
        """Pull the cable: tasks stop, no SOFs (the firmware only sees the idle bus -> suspend)."""
        self.plugged = False
        self.port_connected = self.port_enabled = False; self.port_dev = None; self.usj_enumerated = False
        for t in [t for t in self.tasks if t.name == 'usj']:          # a USJ enumeration (or its retries) stops
            t.gen.close(); self.tasks.remove(t)
        if self.dev is not None:
            dev = self.dev
            self._cancel_tasks()
            self._log('cable unplugged')
            self._spawn('unplugged', self._idle_suspend(dev))
        self.state = 'unplugged'; self.dev = None; self.bus = 'idle'; self.cdc.ep_in = None
        self.poke()

    def plug(self):
        if self.plugged: return
        self.plugged = True; self.state = 'detached'
        self._cancel_tasks()
        self._log('cable plugged in')
        self.poke()

    # ------------------------------------------------------------------------------------- ticker
    def tick(self):
        now = self.m.time_ns
        if self.ev != self.ev_handled or self.line_free_since is not None:
            self.ev_handled = self.ev
            self._watch_device(now)
            self._watch_usj()
        if self.tasks:
            if self.slots < self.MAX_SLOTS:
                n = (now - self.slot_t) // self.XACT_NS
                if n > 0:
                    self.slots = min(self.MAX_SLOTS, self.slots + n); self.slot_t += n * self.XACT_NS
            else:
                self.slot_t = now
            self._run_tasks(now)
        if self.dev is not None and self.bus == 'active' and self.dev.wants_sof() and self._dev_on_line():
            if self.next_sof is not None and now >= self.next_sof:
                self.dev.bus_sof(); self.sofs += 1
            if self.next_sof is None or now >= self.next_sof:
                self.next_sof = now - now % MS + MS
        else:
            self.next_sof = None

    def next_event_ns(self):
        now = self.m.time_ns
        if self.ev != self.ev_handled: return now
        best = self.next_sof
        for t in self.tasks:
            if t.kind == SLEEP: c = t.until
            elif t.kind == EVENT: c = now if self.ev != t.seen else t.until
            elif self.bus != 'active': c = None
            else: c = now if self.slots > 0 else self.slot_t + self.XACT_NS
            if c is not None and (best is None or c < best): best = c
        return best

    def _watch_device(self, now):
        """React to the line: a disconnect (no pull-up at a tick), a connect, a hand-over without a disconnect;
        remote wakeup."""
        if not self.plugged: return
        o = self.line_owner()
        if o is None:
            if self.line_free_since is None: self.line_free_since = now
            if self.port_connected and now - self.line_free_since >= self.DISCONNECT_NOTICE_NS:
                self._port_disconnect('pull-up removed')
            self.last_owner = None
            return
        self.line_free_since = None
        if not self.port_connected:
            self._port_connect(o)
        elif o is not self.port_dev:
            if self.stale_logged is not o:
                self.stale_logged = o
                self._log(f'{self._name(o)} now pulls D+ up without a disconnect: the port stays enabled for '
                          f'{self._name(self.port_dev)}, which no longer answers ({self._name(o)} is not enumerated)')
        elif self.dev is not None and self.bus == 'suspended' and self.dev.remote_wakeup_signalled():
            self._log('remote wakeup from the device')
            self._spawn('resume', self._resume_seq())
        self.last_owner = o

    def _name(self, d):
        if d is None: return 'nothing'
        if d is self.usj: return 'USB-Serial-JTAG'
        return getattr(d, 'name', 'an old USB-Serial-JTAG')

    def _port_connect(self, o):
        self.port_connected = True; self.port_enabled = False; self.port_dev = o; self.stale_logged = None
        if o is self.usj:
            self.usj_enumerated = False
            self._log('USB-Serial-JTAG pulls D+ up: connect')
            self._spawn('usj', self._usj_session())
            return
        self.usj_dirty = True                      # the link port has had the connector
        self.dev = o; self.state = 'attached'; self.bus = 'idle'
        self._log(f'device attached on {o.name} ({o.max_speed().upper()} capable)')
        self._spawn('session', self._session(debounce=True))

    def _port_disconnect(self, why):
        if not self.port_connected: return
        self.disconnects += 1
        d = self.port_dev
        self.port_connected = self.port_enabled = False; self.port_dev = None; self.stale_logged = None
        self.usj_enumerated = False
        self._cancel_tasks()
        if self.dev is not None:
            self._log(f'device detached ({why} on {self.dev.name})')
            self.dev = None; self.state = 'detached'; self.bus = 'idle'; self.cdc.ep_in = None
        elif d is not None:
            self._log(f'device detached ({why}: {self._name(d)})')
        self.poke()

    def _usj_session(self):
        """Enumerate the USJ: attach debounce, bus reset (the USJ sees it: INT_RAW BUS_RESET), then it is present
        (its enumeration traffic is not modelled). A USJ that does not answer (pad off) fails it; the host tries again
        USJ_ENUM_RETRY_NS later, USJ_ENUM_TRIES times in all."""
        yield (SLEEP, self.m.time_ns + self.ATTACH_DEBOUNCE_NS)
        if self.usj_needs_full_reset and self.usj_dirty:
            self._log('USB-Serial-JTAG does not answer (alternative hypothesis: it needs a full chip reset after '
                      'the link port used the connector)')
            return
        usj = self.usj
        for attempt in range(1, self.USJ_ENUM_TRIES + 1):
            if not (self.plugged and self.port_connected and self.port_dev is usj and self.usj is usj): return
            if self.usj.answers(): break
            self.usj_enum_failures += 1
            if attempt == self.USJ_ENUM_TRIES:
                self._log(f'USB-Serial-JTAG does not answer (pads off): enumeration failed {attempt} times, giving up')
                return
            self._log(f'USB-Serial-JTAG does not answer (pads off): enumeration failed, trying again in '
                      f'{self.USJ_ENUM_RETRY_NS // MS} ms')
            yield (SLEEP, self.m.time_ns + self.USJ_ENUM_RETRY_NS)
        self.usj.bus_reset()
        yield (SLEEP, self.m.time_ns + self.RESET_NS)
        self.port_enabled = True
        self.usj_sof_epoch = self.m.time_ns
        self.usj_enumerated = True
        self._log('USB-Serial-JTAG enumerated (303a:1001)')
        self.poke()

    # ------------------------------------------------------------------------------------- scheduler
    def _spawn(self, name, gen):
        self.tasks.append(_Task(name, gen)); self.poke()

    def _cancel_tasks(self):
        for t in self.tasks: t.gen.close()
        self.tasks = []

    def _ready(self, t, now):
        if not t.started: return 'start'                         # runs the generator up to its first yield
        if t.kind == SLEEP: return 'ok' if now >= t.until else None
        if t.kind == EVENT:
            if self.ev != t.seen: return 'event'
            return 'timeout' if t.until is not None and now >= t.until else None
        if self.slots > 0 and self.bus == 'active': return 'ok'
        return None

    def _run_tasks(self, now):
        for _ in range(10_000):
            progress = False
            for t in list(self.tasks):
                send = self._ready(t, now)
                if send is None: continue
                if t.started and t.kind == SLOT: self.slots -= 1
                progress = True
                try:
                    y = t.gen.send(None if not t.started else send)
                    t.started = True
                except StopIteration:
                    if t in self.tasks: self.tasks.remove(t)
                    continue
                except UsbError as e:
                    if t in self.tasks: self.tasks.remove(t)
                    self._task_failed(t, e)
                    continue
                t.kind = y[0]; t.until = y[1] if len(y) > 1 else None; t.seen = self.ev
            if not progress: break

    def _task_failed(self, t, e):
        self._log(f'{t.name} failed: {type(e).__name__}: {e}')
        if t.name == 'session':
            self.state = 'failed'; self.error = f'{type(e).__name__}: {e}'
        else:
            self.error = f'{t.name}: {type(e).__name__}: {e}'

    def _log(self, msg):
        self.events.append((round(self.m.time_ns / MS, 3), msg))
        if self.verbose: print(f'[usbhost {self.m.time_ns / MS:10.3f} ms] {msg}', file=sys.stderr, flush=True)

    # ------------------------------------------------------------------------------------- transactions
    def _xact_setup(self, pkt):
        for _ in range(3):
            yield (SLOT,)
            if self._dev_on_line() and self.dev.bus_setup(self.addr, pkt) == 'ACK': return
        raise Timeout(f'SETUP {pkt.hex()} to address {self.addr}: no handshake')

    def _xact_in(self, ep, deadline, may_issue=None):
        """One IN transaction (retried on NAK). Returns the data, or None if may_issue() turned false meanwhile."""
        errors = 0
        while True:
            if may_issue is not None and not may_issue(): return None
            yield (SLOT,)
            if may_issue is not None and not may_issue(): return None
            r = self.dev.bus_in(self.addr, ep) if self._dev_on_line() else None
            if r is None:
                errors += 1
                if errors >= 3: raise Timeout(f'IN ep{ep} address {self.addr}: no response')
                continue
            if r == 'NAK':
                if (yield (EVENT, deadline)) == 'timeout': raise Timeout(f'IN ep{ep}: NAKed until timeout')
                continue
            if r == 'STALL': raise Stall(f'IN ep{ep} stalled')
            _, data, pid = r
            if pid != self.toggles.get((ep, 1), 0):
                self.toggle_errors += 1; self._log(f'IN ep{ep}: data toggle mismatch, packet discarded')
                continue
            self.toggles[(ep, 1)] = pid ^ 1
            return data

    def _xact_out(self, ep, data, deadline):
        errors = 0
        while True:
            yield (SLOT,)
            pid = self.toggles.get((ep, 0), 0)
            r = self.dev.bus_out(self.addr, ep, data, pid) if self._dev_on_line() else None
            if r is None:
                errors += 1
                if errors >= 3: raise Timeout(f'OUT ep{ep} address {self.addr}: no response')
                continue
            if r == 'NAK':
                if ep and ep == self.cdc.ep_out: self.cdc.out_naks += 1
                if (yield (EVENT, deadline)) == 'timeout': raise Timeout(f'OUT ep{ep}: NAKed until timeout')
                continue
            if r == 'STALL': raise Stall(f'OUT ep{ep} stalled')
            self.toggles[(ep, 0)] = pid ^ 1
            return

    def _control(self, rt, req, value, index, length=0, data=b''):
        # Host software never submits the next control transfer in the same instant the previous one finished:
        # keep at least one frame between them (a device's ISR may legitimately see SETUP before the previous
        # status-stage completion otherwise -- TinyUSB's dwc2 driver services OEPINT before IEPINT).
        if self.m.time_ns < self.ctl_ready_ns: yield (SLEEP, self.ctl_ready_ns)
        try:
            return (yield from self._control_xfer(rt, req, value, index, length, data))
        finally:
            self.ctl_ready_ns = self.m.time_ns + self.CONTROL_GAP_NS

    def _control_xfer(self, rt, req, value, index, length, data):
        deadline = self.m.time_ns + self.CONTROL_TIMEOUT_NS
        wlen = length if rt & 0x80 else len(data)
        yield from self._xact_setup(struct.pack('<BBHHH', rt, req, value, index, wlen))
        self.toggles[(0, 0)] = self.toggles[(0, 1)] = 1
        if rt & 0x80:
            buf = bytearray()
            while len(buf) < length:
                pkt = yield from self._xact_in(0, deadline)
                buf += pkt
                if len(pkt) < self.mps0: break
            yield from self._xact_out(0, b'', deadline)         # status stage
            return bytes(buf[:length])
        for i in range(0, len(data), self.mps0):
            yield from self._xact_out(0, data[i:i + self.mps0], deadline)
        st = yield from self._xact_in(0, deadline)                # status stage
        if st: raise UsbError(f'status stage returned {len(st)} bytes')
        return b''

    def _get_descriptor(self, dtype, index, length, lang=0):
        return (yield from self._control(0x80, GET_DESCRIPTOR, (dtype << 8) | index, lang, length))

    # ------------------------------------------------------------------------------------- bus sequences
    def _bus_reset(self):
        self.bus = 'reset'
        self.dev.bus_reset_begin()
        self.addr = 0; self.toggles = {}
        yield (SLEEP, self.m.time_ns + self.RESET_NS)
        self.speed = 'hs' if self.dev.max_speed() == 'hs' else 'fs'
        self.dev.bus_reset_end(self.speed)
        self.bus = 'active'
        self.port_enabled = True
        self.next_sof = None
        yield (SLEEP, self.m.time_ns + self.RESET_RECOVERY_NS)

    def _suspend_seq(self):
        yield (SLEEP, self.m.time_ns + self.SUSPEND_IDLE_NS)
        if self.bus == 'suspending' and self.dev is not None:
            self.dev.bus_suspend(); self.bus = 'suspended'
            self._log('device suspended')

    def _idle_suspend(self, dev):
        yield (SLEEP, self.m.time_ns + self.SUSPEND_IDLE_NS)
        dev.bus_suspend()

    def _resume_seq(self):
        if self.dev is None: return
        self.bus = 'resuming'
        self.dev.bus_resume()
        self._log('resume signalling')
        yield (SLEEP, self.m.time_ns + self.RESUME_NS)
        if self.bus == 'resuming':
            self.bus = 'active'; self._log('bus active again'); self.poke()

    def _session(self, debounce):
        if debounce:
            self.bus = 'idle'
            yield (SLEEP, self.m.time_ns + self.ATTACH_DEBOUNCE_NS)
        self.state = 'attached'; self.desc = None; self.cdc.ep_in = None
        yield from self._bus_reset()
        self._log(f'bus reset done, {self.speed.upper()}')
        yield from self._enumerate()
        yield from self._start_functions()
        while True:                                               # control requests queued by the user
            if not self.ctl_queue:
                yield (EVENT, None); continue
            req = self.ctl_queue.pop(0)
            rt, rq, val, idx, ln = req.setup
            try:
                req.result = yield from self._control(rt, rq, val, idx, ln, req.data)
            except UsbError as e:
                req.error = e
            req.done = True

    def _enumerate(self):
        self.mps0 = 64                                            # unknown yet: read up to 64 bytes (Linux style)
        dd = yield from self._get_descriptor(DT_DEVICE, 0, 64)
        if len(dd) < 8: raise UsbError(f'short device descriptor ({len(dd)} bytes)')
        self.mps0 = dd[7]
        addr = self.next_addr; self.next_addr = self.next_addr % 127 + 1
        yield from self._control(0x00, SET_ADDRESS, addr, 0)
        self.addr = addr
        yield (SLEEP, self.m.time_ns + self.SET_ADDRESS_RECOVERY_NS)
        dev = parse_device((yield from self._get_descriptor(DT_DEVICE, 0, 18)))
        cfg9 = yield from self._get_descriptor(DT_CONFIG, 0, 9)
        total = struct.unpack_from('<H', cfg9, 2)[0]
        cfg = parse_config((yield from self._get_descriptor(DT_CONFIG, 0, total)))
        strings, probes = {}, {}
        langs = yield from self._get_descriptor(DT_STRING, 0, 255)
        lang = struct.unpack_from('<H', langs, 2)[0] if len(langs) >= 4 else 0x0409
        idx = [dev['iManufacturer'], dev['iProduct'], dev['iSerialNumber'], cfg.get('iConfiguration', 0)]
        idx += [i['iInterface'] for i in cfg['interfaces']] + [a['iFunction'] for a in cfg['iads']]
        for i in idx:
            if i and i not in strings:
                s = yield from self._get_descriptor(DT_STRING, i, 255, lang)
                strings[i] = s[2:s[0]].decode('utf-16-le', 'replace') if s else ''
        for name, dt, i in (('device_qualifier', DT_QUALIFIER, 0), ('ms_os_string', DT_STRING, 0xEE)):
            try:
                probes[name] = (yield from self._get_descriptor(dt, i, 255 if dt == DT_STRING else 10))
            except Stall:
                probes[name] = 'STALL'
        yield from self._control(0x00, SET_CONFIGURATION, cfg['bConfigurationValue'], 0)
        self.toggles = {k: v for k, v in self.toggles.items() if k[0] == 0}
        self.desc = {'device': dev, 'config': cfg, 'strings': strings, 'langid': lang, 'probes': probes,
                     'address': addr, 'speed': self.speed}
        self.enumerations += 1
        self.state = 'configured'
        self._log(f'configured: {dev["idVendor"]:04x}:{dev["idProduct"]:04x} "{strings.get(dev["iProduct"], "")}" '
                  f'address {addr}, {len(cfg["interfaces"])} interfaces')

    def _start_functions(self):
        """Bind the first CDC-ACM function: line coding + DTR, then start its data pipes."""
        itfs = self.desc['config']['interfaces']
        comm = next((i for i in itfs if i['bInterfaceClass'] == 0x02 and i['bInterfaceSubClass'] == 0x02), None)
        data = next((i for i in itfs if i['bInterfaceClass'] == 0x0A), None)
        if comm is None or data is None:
            self._log('no CDC-ACM function'); return
        c = self.cdc
        c.comm_itf, c.data_itf = comm['bInterfaceNumber'], data['bInterfaceNumber']
        for e in data['endpoints']:
            if e['type'] != 'bulk': continue
            if e['bEndpointAddress'] & 0x80: c.ep_in, c.mps_in = e['bEndpointAddress'] & 0xF, e['wMaxPacketSize']
            else: c.ep_out, c.mps_out = e['bEndpointAddress'] & 0xF, e['wMaxPacketSize']
        c.ep_notif = next((e['bEndpointAddress'] & 0xF for e in comm['endpoints'] if e['type'] == 'interrupt'), None)
        yield from self._control(0x21, CDC_SET_LINE_CODING, 0, c.comm_itf, 0, struct.pack('<IBBB', *c.line_coding))
        line_state = (1 if c.dtr else 0) | (2 if c.rts else 0)
        yield from self._control(0x21, CDC_SET_CONTROL_LINE_STATE, line_state, c.comm_itf)
        self._log(f'CDC-ACM bound: comm itf {c.comm_itf}, data itf {c.data_itf}, bulk IN ep{c.ep_in} / '
                  f'OUT ep{c.ep_out} ({c.mps_in} bytes), notify ep{c.ep_notif}; DTR={int(c.dtr)}')
        self._spawn('bulk-in', self._bulk_in())
        self._spawn('bulk-out', self._bulk_out())
        if c.ep_notif is not None: self._spawn('notify', self._notify_in())

    # ------------------------------------------------------------------------------------- data pipes
    def _bulk_in(self):
        c = self.cdc
        def may_issue(): return c.reading and (c.rx_limit is None or len(c.rx) < c.rx_limit)
        while True:
            if not may_issue():
                yield (EVENT, None); continue
            pkt = yield from self._xact_in(c.ep_in, None, may_issue)
            if pkt is None: continue
            c.in_packets += 1; c.bytes_in += len(pkt)
            if not pkt: c.zlps += 1
            c.in_sizes.append(len(pkt)); del c.in_sizes[:-256]
            c.rx += pkt

    def _bulk_out(self):
        c = self.cdc
        while True:
            if not c.tx:
                yield (EVENT, None); continue
            chunk = bytes(c.tx[:c.mps_out])
            yield from self._xact_out(c.ep_out, chunk, None)
            del c.tx[:len(chunk)]
            c.out_packets += 1; c.bytes_out += len(chunk)
            if c.zlp_out and len(chunk) == c.mps_out and not c.tx:
                yield from self._xact_out(c.ep_out, b'', None)

    def _notify_in(self):
        c = self.cdc
        while True:
            pkt = yield from self._xact_in(c.ep_notif, None)
            c.notifications.append(bytes(pkt)); del c.notifications[:-64]
