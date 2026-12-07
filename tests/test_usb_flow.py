"""Flow control of m80fw's USB CDC transport (hw build) under stress, through the virtual USB host: bursts far above every
buffer (CDC RX FIFO 2 KB, TX FIFO 8 KB, link read chunk 512 B, a maximum frame 4 KB), a host that stops reading and
resumes, interleaved traffic with a slow host, and frames torn by a bus reset (firmware/components/m80link/
m80_usb_flow.h; the same logic is unit-tested against a simulated TinyUSB in test_host/test_usb_flow.c).

Every test leaves the link idle and usable for the next one (one firmware instance, file order)."""
import pytest
from m80fw_util import assert_healthy, hello, m80link, CONTROL, PING
from usb_util import requires_hw_fw, boot_usb, usb_stats, wait_until, wait_configured, ping, fw_config

pytestmark = requires_hw_fw


@pytest.fixture(scope='module')
def kb():
    k = boot_usb()
    hello(k)
    return k


def _requests(base, sizes, fill=lambda i: i):
    """{seq: payload} plus the concatenated wire bytes of the PING requests."""
    payloads = {base + i: bytes([fill(i) & 0xFF]) * n for i, n in enumerate(sizes)}
    return payloads, b''.join(m80link.encode(CONTROL, m80link.REQ, s, PING, p) for s, p in payloads.items())


def _collect(kb, seqs, timeout_ms, step_ms=10):
    """Run until every seq in seqs was answered (or the timeout); returns the replies in arrival order."""
    got = []
    end = kb.m.time_ns + timeout_ms * 1_000_000
    while len(got) < len(seqs) and kb.m.time_ns < end:
        kb.run_ms(step_ms)
        got += [f for f in kb.link_poll() if f['seq'] in seqs]
    kb.link_rx[:] = [f for f in kb.link_rx if f['seq'] not in seqs]
    return got


def test_burst_far_above_every_buffer_is_lossless(kb):
    """~48 KB of requests in one host write: the device NAKs while its RX FIFO is full (USB flow control holds the
    host off), so every request arrives, and every reply is queued whole while the host keeps reading."""
    dropped0, hdrop0 = kb.link_get('dbg.link')['dropped'], kb._deframer.dropped
    s0, naks0 = usb_stats(kb), kb.usb.cdc.out_naks
    payloads, wire = _requests(0x6100, [1500] * 32)
    assert len(wire) > 5 * fw_config('TINYUSB_CDC_TX_BUFSIZE') and len(wire) > 20 * fw_config('TINYUSB_CDC_RX_BUFSIZE')
    kb.link_send(wire)
    got = _collect(kb, payloads, 20_000)
    assert [f['seq'] for f in got] == list(payloads)                     # all answered, in order
    assert all(f['kind'] == m80link.RSP and f['payload'] == payloads[f['seq']] for f in got)
    s1 = usb_stats(kb)
    assert s1['rx_bytes'] - s0['rx_bytes'] == len(wire)                  # every byte reached the link
    assert s1['tx_drop_full'] == s0['tx_drop_full'] and s1['tx_frames'] - s0['tx_frames'] >= 32
    assert kb.usb.cdc.out_naks > naks0                                   # flow control engaged
    assert kb.link_get('dbg.link')['dropped'] == dropped0 and kb._deframer.dropped == hdrop0
    assert_healthy(kb)


def test_host_stops_reading_then_resumes(kb):
    """The host keeps writing (~36 KB of requests) but stops reading. The device queues replies whole until its TX
    FIFO is full, waits once (CONFIG_M80_LINK_USB_TX_TIMEOUT_MS) for the host, then drops the rest whole without
    waiting again -- so the link task keeps taking requests (RX never stalls behind TX: no deadlock) and the CPU
    idles rather than spins. When the host reads again it gets the queued replies intact, then the link carries on."""
    c = kb.usb.cdc
    timeout = int(fw_config('M80_LINK_USB_TX_TIMEOUT_MS'))
    kb.link_poll(); kb.link_rx.clear()
    s0, hdrop0 = usb_stats(kb), kb._deframer.dropped
    payloads, wire = _requests(0x6200, [1500] * 24, fill=lambda i: 0x80 | i)
    c.pause()
    try:
        t0 = kb.m.time_ns
        kb.link_send(wire)
        wait_until(kb, lambda: usb_stats(kb)['rx_bytes'] - s0['rx_bytes'] >= len(wire), 10_000, 'requests consumed')
        took_ms = (kb.m.time_ns - t0) / 1e6
        wait_until(kb, lambda: sum(v for k, v in usb_stats(kb).items() if k in ('tx_frames', 'tx_drop_full'))
                   - s0['tx_frames'] - s0['tx_drop_full'] >= 24, 2000, 'every reply queued or dropped')
        s1 = usb_stats(kb)
        queued, dropped = s1['tx_frames'] - s0['tx_frames'], s1['tx_drop_full'] - s0['tx_drop_full']
        assert queued + dropped == 24 and 4 <= queued <= 6
        assert took_ms < timeout + 1500, f'{took_ms:.0f} ms: more than one TX timeout spent'   # not 19 x timeout
        assert c.rx == b''
        i0 = kb.m.insn_count; kb.run_ms(1000); stalled = kb.m.insn_count - i0      # stalled and quiet...
    finally:
        c.resume()
    got = _collect(kb, payloads, 3000)
    assert [f['seq'] for f in got] == list(payloads)[:queued]            # the queued ones, whole and in order
    assert all(f['payload'] == payloads[f['seq']] for f in got)
    assert kb._deframer.dropped == hdrop0                                # no truncated frame anywhere
    i0 = kb.m.insn_count; kb.run_ms(1000); idle = kb.m.insn_count - i0   # ...costs no more than plain idle
    assert stalled < 1.5 * idle, (stalled, idle)
    assert ping(kb, 'after the stall') == 'after the stall'
    assert_healthy(kb)


def test_interleaved_traffic_with_a_slow_bursty_reader(kb):
    """Requests written in chunks while the host reads through a 256-byte buffer and pauses for 250 ms at a time
    (well under the TX timeout): both directions back up and recover over and over; nothing is dropped."""
    c = kb.usb.cdc
    kb.link_poll(); kb.link_rx.clear()
    s0, hdrop0 = usb_stats(kb), kb._deframer.dropped
    sizes = [(i * 397) % 1800 + 20 for i in range(40)]
    payloads, _ = _requests(0x6300, sizes, fill=lambda i: 3 * i + 1)
    seqs = list(payloads)
    c.rx_limit = 256
    got = []
    try:
        for n, i in enumerate(range(0, len(seqs), 4)):
            kb.link_send(b''.join(m80link.encode(CONTROL, m80link.REQ, s, PING, payloads[s]) for s in seqs[i:i + 4]))
            if n % 3 == 2:
                c.pause(); kb.run_ms(250); c.resume()
            for _ in range(10):
                kb.run_ms(5)
                got += [f for f in kb.link_poll() if f['seq'] in payloads]
        got += _collect(kb, {s: 1 for s in seqs if s not in {f['seq'] for f in got}}, 15_000, step_ms=2)
    finally:
        c.rx_limit = None
    assert sorted(f['seq'] for f in got) == seqs
    assert all(f['payload'] == payloads[f['seq']] for f in got)
    s1 = usb_stats(kb)
    assert s1['tx_drop_full'] == s0['tx_drop_full'] and s1['tx_waits'] > s0['tx_waits']    # waited, never dropped
    assert kb._deframer.dropped == hdrop0
    assert_healthy(kb)


def test_frame_torn_by_bus_reset_does_not_swallow_the_next_one(kb):
    """Half of a request is in the device when the host resets the bus. The new session starts with a delimiter on
    both sides, so the first request after re-enumeration is answered without the host resynchronising by hand."""
    s0, dropped0 = usb_stats(kb), kb.link_get('dbg.link')['dropped']
    kb.link_poll(); kb.link_rx.clear()
    big = m80link.encode(CONTROL, m80link.REQ, 0x6400, PING, b'\x11' * 3000)
    kb.link_send(big[:1500])
    kb.run_ms(20)
    assert not kb.usb.cdc.tx                                             # the device has taken all of it
    kb.usb.reset()
    wait_configured(kb)
    kb.wait_log(r'm80\.usb: host opened port', timeout_ms=200)
    kb.usb.cdc.tx.clear()                                                # host side: nothing stale to send
    assert ping(kb, 'first after reset') == 'first after reset'          # no b'\x00' from the host needed
    s1 = usb_stats(kb)
    assert s1['sessions'] - s0['sessions'] == 2                          # (re)configured + DTR rising edge
    assert s1['rx_resyncs'] - s0['rx_resyncs'] >= 1
    assert kb.link_get('dbg.link')['dropped'] == dropped0 + 1            # the torn half, counted
    assert_healthy(kb)


def test_new_session_starts_with_a_delimiter_on_the_wire(kb):
    """After the host re-opens the port (DTR low -> high) the device's first frame is preceded by a 0x00, so a frame
    the host was in the middle of receiving when it closed cannot merge with it; later frames are not."""
    c = kb.usb.cdc
    for dtr in (False, True):
        req = c.set_control_line_state(dtr=dtr)
        wait_until(kb, lambda: req.done, 100, 'SET_CONTROL_LINE_STATE')
    kb.run_ms(20)
    kb.link_poll(); kb.link_rx.clear()

    def raw_reply(seq):
        kb.link_send(m80link.encode(CONTROL, m80link.REQ, seq, PING, 'raw'))
        raw = b''
        for _ in range(200):
            kb.run_ms(2)
            raw += kb.link.host_read()
            if len(raw) > 1 and raw.endswith(b'\x00'): break
        return raw
    first, second = raw_reply(0x6500), raw_reply(0x6501)
    want = m80link.encode(CONTROL, m80link.RSP, 0x6500, PING, 'raw')
    assert first == b'\x00' + want
    assert second == m80link.encode(CONTROL, m80link.RSP, 0x6501, PING, 'raw')
