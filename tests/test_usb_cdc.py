"""USB-specific behaviour of the M80 Link CDC transport (m80fw hw build): packetisation, zero-length packets,
flow control in both directions, garbage, suspend/resume, bus reset, unplug, DTR, TCP bridge, determinism."""
import random, socket, time
import pytest
from m80fw_util import assert_healthy, hello, m80link, CONTROL, SYSTEM, PING, TIME_SET, STATS
from usb_util import requires_hw_fw, boot_usb, usbd_state, usb_stats, wait_until, wait_configured, ping
from emu.linkbridge import LinkBridge

pytestmark = requires_hw_fw


@pytest.fixture(scope='module')
def kb():
    k = boot_usb()
    hello(k)
    # the profile feature answers every HELLO with an ACTIVE EVT in the link task's next tick: let it go out before the
    # tests count packets (the ZLP test measures one transfer exactly)
    k.run_ms(300)
    k.link_poll()
    k.link_rx.clear()
    return k


def _response_len(payload, seq):
    return len(m80link.encode(CONTROL, m80link.RSP, seq, PING, payload))


def test_large_frames_span_many_packets(kb):
    c = kb.usb.cdc
    for size in (63, 64, 65, 1000, 4000):
        out0, in0 = c.out_packets, c.in_packets
        payload = bytes(range(256)) * (size // 256) + bytes(size % 256)
        assert ping(kb, payload) == payload
        assert c.out_packets - out0 >= size // 64 and c.in_packets - in0 >= size // 64
    assert kb.usb.toggle_errors == 0 and kb.m.usb_fs.stats['toggle_err'] == 0


def test_zero_length_packet_terminates_transfers_of_exact_multiples(kb):
    """A device->host transfer that is an exact multiple of wMaxPacketSize must end with a ZLP (TinyUSB's CDC class
    sends one when its FIFO drains right after a full packet); the host then sees the frame without delay."""
    c = kb.usb.cdc
    for want_multiple in (True, False):
        seq = kb._seq + 1
        size = next(n for n in range(100, 400) if (_response_len(b'\x5a' * n, seq) % 64 == 0) == want_multiple)
        kb.link_poll(); kb.link_rx.clear()
        z0, n0 = c.zlps, c.in_packets
        f = kb.link_call(CONTROL, PING, b'\x5a' * size)
        assert f['seq'] == seq and f['payload'] == b'\x5a' * size
        kb.run_ms(5)
        sizes = c.in_sizes[-(c.in_packets - n0):]
        if want_multiple:
            assert c.zlps == z0 + 1 and sizes[-1] == 0 and all(s == 64 for s in sizes[:-1]), sizes
        else:
            assert c.zlps == z0 and 0 < sizes[-1] < 64, sizes


def test_host_zero_length_packets_are_harmless(kb):
    """Host-side ZLPs after OUT transfers that are a multiple of 64 bytes (some host stacks send them)."""
    c = kb.usb.cdc
    c.zlp_out = True
    try:
        for n in range(200, 600):
            if len(m80link.encode(CONTROL, m80link.REQ, kb._seq + 1, PING, b'\x11' * n)) % 64 == 0: break
        assert ping(kb, b'\x11' * n) == b'\x11' * n
        assert ping(kb, 'after zlp') == 'after zlp'
    finally:
        c.zlp_out = False


def test_device_waits_while_host_is_not_reading(kb):
    """Host application stops reading: no IN tokens, the device's TX path backs up. Replies are queued whole while the
    8 KB TX FIFO has room; the next one waits CONFIG_M80_LINK_USB_TX_TIMEOUT_MS and is dropped whole (counted).
    Once the host reads again it gets every queued reply intact and the link carries on."""
    c = kb.usb.cdc
    s0, hdrop0 = usb_stats(kb), kb._deframer.dropped
    kb.link_poll(); kb.link_rx.clear()
    c.pause()
    try:
        for i in range(6):
            kb.link_send(m80link.encode(CONTROL, m80link.REQ, 0x7000 + i, PING, b'\xcc' * 1500))
        kb.run_ms(1500)
        assert c.rx == b'' and kb.link.host_read() == b''
        assert_healthy(kb)
    finally:
        c.resume()
    kb.run_ms(500)                                          # the queued replies drain
    s1 = usb_stats(kb)
    got = [f['seq'] for f in kb.link_poll() if 0x7000 <= f['seq'] < 0x7006]
    assert got == [0x7000 + i for i in range(5)]           # whole frames, in order (5 x ~1.5 KB fill the FIFO)...
    assert s1['tx_drop_full'] - s0['tx_drop_full'] >= 1     # ...and the 6th was dropped whole
    assert kb._deframer.dropped == hdrop0                   # nothing truncated
    kb.link_rx.clear()
    assert ping(kb, 'reading again') == 'reading again'
    assert kb.link_get('dbg.link')['linked'] is True


def test_rx_limit_paces_the_device(kb):
    """A host with a small read buffer (cdc.rx_limit) still receives every byte, just later."""
    c = kb.usb.cdc
    c.rx_limit = 128
    try:
        f = kb.link_call(CONTROL, PING, b'\x42' * 3000, timeout_ms=8000)
        assert f['payload'] == b'\x42' * 3000
    finally:
        c.rx_limit = None


def test_paced_garbage_then_link_recovers(kb):
    """Junk, an oversize frame, truncated / bad-CRC / wrong-version frames, delivered in 1 KB pieces (the same junk
    in one burst: test_usb_link.py::test_garbage_burst_does_not_break_the_link): everything is dropped and counted,
    the next request is answered."""
    rng = random.Random(1234)
    dropped0 = kb.link_get('dbg.link')['dropped']
    good = m80link.encode(CONTROL, m80link.REQ, 77, PING, 'x')
    bad_crc = bytearray(good); bad_crc[-3] ^= 0x40
    wrong_ver = m80link.cobs_encode(b'\x02' + m80link.cobs_decode(good[:-1])[1:]) + b'\x00'
    stream = bytes(rng.getrandbits(8) for _ in range(3000)) + bytes([0x55]) * 6000 + b'\x00' + good[:6] + b'\x00' \
        + bytes(bad_crc) + wrong_ver + b'\x00\x00\x00'
    for i in range(0, len(stream), 1024):
        kb.link_send(stream[i:i + 1024]); kb.run_ms(30)
    kb.run_ms(300)
    kb.link_poll(); kb.link_rx.clear()
    assert ping(kb, 'still alive') == 'still alive'
    assert kb.link_get('dbg.link')['dropped'] > dropped0
    assert not any('rx overflow' in l for l in kb.lines)
    assert_healthy(kb)


def test_burst_larger_than_rx_buffer_is_lossless():
    """USB itself is flow controlled (the device NAKs while it has no buffer), so a burst must not lose frames."""
    k = boot_usb()
    hello(k)
    frames = [m80link.encode(CONTROL, m80link.REQ, 0x6000 + i, PING, bytes([i]) * 900) for i in range(12)]
    naks0 = k.usb.cdc.out_naks
    k.link_send(b''.join(frames))                                # ~11 KB in one go
    got = {}
    end = k.m.time_ns + 5_000_000_000
    while len(got) < len(frames) and k.m.time_ns < end:
        k.run_ms(20)
        for f in k.link_poll():
            if f['kind'] != m80link.EVT: got[f['seq']] = f       # (EVTs of the HELLO, e.g. profile ACTIVE, aside)
    assert sorted(got) == [0x6000 + i for i in range(12)]
    assert all(got[0x6000 + i]['payload'] == bytes([i]) * 900 for i in range(12))
    assert k.usb.cdc.out_naks > naks0                            # the full RX FIFO held the host off
    assert not any('rx overflow' in l for l in k.lines)


def test_suspend_and_resume_reach_tinyusb(kb):
    assert usbd_state(kb)['suspended'] is False
    kb.usb.suspend()
    wait_until(kb, lambda: usbd_state(kb)['suspended'], 50, 'TinyUSB suspended flag')
    assert kb.m.usb_fs.suspended and kb.m.usb_fs.read(0x808, 4) & 1          # DSTS.SUSPSTS
    kb.link_send(m80link.encode(CONTROL, m80link.REQ, 0x5151, PING, 'queued while suspended'))
    kb.run_ms(100)
    assert kb.usb.cdc.tx and not kb.link_poll()                  # nothing moves on a suspended bus
    kb.usb.resume()
    wait_until(kb, lambda: not usbd_state(kb)['suspended'], 50, 'TinyUSB resumed')
    wait_until(kb, lambda: any(f['seq'] == 0x5151 for f in kb.link_poll() + kb.link_rx), 1000, 'queued PING reply')
    kb.link_rx.clear()
    assert ping(kb, 'awake') == 'awake'
    assert usbd_state(kb)['cfg_num'] == 1
    assert_healthy(kb)


def test_bus_reset_mid_session_reenumerates_and_link_recovers(kb):
    n0, addr0 = kb.usb.enumerations, kb.usb.desc['address']
    kb.link_send(m80link.encode(CONTROL, m80link.REQ, 0x5252, PING, b'\x77' * 3000))
    kb.run_ms(3)                                                 # part of the frame is on its way...
    assert kb.usb.cdc.tx
    kb.usb.reset()                                               # ...when the host resets the bus
    wait_configured(kb)
    assert kb.usb.enumerations == n0 + 1 and kb.usb.desc['address'] == addr0 % 127 + 1
    st = usbd_state(kb)
    assert st['cfg_num'] == 1 and not st['suspended']
    kb.wait_log(r'm80\.usb: host opened port', timeout_ms=200)
    kb.run_ms(500)
    kb.link_send(b'\x00')                                        # resynchronise after a possibly torn frame
    kb.link_poll(); kb.link_rx.clear()
    assert hello(kb)['proto'] == 1
    assert ping(kb, 'after reset') == 'after reset'
    assert_healthy(kb)


def test_unplug_and_replug(kb):
    kb.usb.unplug()
    wait_until(kb, lambda: usbd_state(kb)['suspended'], 50, 'idle bus seen as suspend')   # VBUS is not sensed
    kb.link_send(m80link.encode(CONTROL, m80link.REQ, 0x5353, PING, 'nobody home'))
    kb.run_ms(200)
    assert kb.usb.state == 'unplugged'
    n0 = kb.usb.enumerations
    kb.usb.plug()
    wait_configured(kb)
    assert kb.usb.enumerations == n0 + 1
    kb.run_ms(300)
    kb.link_send(b'\x00'); kb.link_poll(); kb.link_rx.clear()
    assert ping(kb, 'replugged') == 'replugged'


def test_dtr_low_mutes_the_device(kb):
    """m80fw only sends while the host has the port open (DTR): with DTR low replies are discarded on the device
    (whole, counted, without blocking); raising DTR again starts a new session."""
    s0 = usb_stats(kb)
    req = kb.usb.cdc.set_control_line_state(dtr=False)
    wait_until(kb, lambda: req.done, 100, 'SET_CONTROL_LINE_STATE')
    kb.wait_log(r'm80\.usb: host closed port \(DTR=0\)', timeout_ms=200)
    kb.link_poll(); kb.link_rx.clear()
    with pytest.raises(TimeoutError):
        kb.link_call(CONTROL, PING, 'muted', timeout_ms=300)
    s1 = usb_stats(kb)
    assert s1['tx_drop_closed'] - s0['tx_drop_closed'] >= 1 and s1['tx_drop_full'] == s0['tx_drop_full']
    req = kb.usb.cdc.set_control_line_state(dtr=True)
    wait_until(kb, lambda: req.done, 100, 'SET_CONTROL_LINE_STATE')
    kb.wait_log(r'm80\.usb: host opened port \(DTR=1\)', timeout_ms=200)
    assert ping(kb, 'open again') == 'open again'
    assert usb_stats(kb)['sessions'] == s0['sessions'] + 1


def test_tcp_bridge_over_usb(kb):
    """emu/linkbridge.py with the transport chosen automatically (USB here): a TCP client gets HELLO and PING."""
    bridge = LinkBridge(kb.link, port=0, log=False)
    cli = socket.create_connection(('127.0.0.1', bridge.port), timeout=5)
    cli.setblocking(False)
    try:
        df = m80link.Deframer()
        def exchange(method, payload, seq):
            cli.sendall(m80link.encode(CONTROL, m80link.REQ, seq, method, payload))
            t_end = time.time() + 30
            while time.time() < t_end:
                kb.run_ms(5); bridge.poll()
                try: data = cli.recv(65536)
                except BlockingIOError: continue
                for f in df.feed(data):
                    if f['seq'] == seq: return f
            raise TimeoutError('no reply over TCP')
        f = exchange(1, {'proto': 1, 'host': 'tcp-usb', 'host_ver': '0', 'max_frame': 4096}, 0x4401)
        assert f['kind'] == m80link.RSP and f['payload']['fw'] == 'm80fw'
        assert exchange(PING, {'x': b'\x00\x01' * 200}, 0x4402)['payload'] == {'x': b'\x00\x01' * 200}
    finally:
        cli.close(); bridge.close()


def _scripted_run():
    k = boot_usb()
    hello(k)
    k.link_request(CONTROL, TIME_SET, {'unix_ms': 1_794_500_000_000, 'tz_min': -480})
    k.link_event(SYSTEM, STATS, {'cpu': 500, 'mem_used': 1, 'mem_total': 2})
    ping(k, b'\x33' * 2500)
    k.usb.suspend(); k.run_ms(20); k.usb.resume(); k.run_ms(40)
    k.usb.reset(); wait_configured(k)
    k.run_ms(300)
    return k


def test_deterministic():
    a, b = _scripted_run(), _scripted_run()
    assert a.m.insn_count == b.m.insn_count and a.m.time_ns == b.m.time_ns
    assert a.lines == b.lines
    assert a.usb.events == b.usb.events
    assert a.m.usb_fs.stats == b.m.usb_fs.stats
    counters = lambda k: (k.usb.cdc.in_packets, k.usb.cdc.out_packets, k.usb.cdc.zlps, k.usb.toggle_errors)
    assert counters(a) == counters(b)
    assert a.image().tobytes() == b.image().tobytes()
