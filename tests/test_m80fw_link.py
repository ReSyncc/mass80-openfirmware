"""Custom firmware (firmware/) in the emulator: M80 Link protocol over the emulated UART1.

One firmware instance is shared by the tests in this module and they run in file order: the first test sees the
untouched boot state (no time, no stats, no host)."""
import calendar, random
import pytest
import json, os
from m80fw_util import (ROOT, requires_fw, boot, hello, assert_healthy, LinkError, Mass80, FW, m80link,
                        CONTROL, SYSTEM, FILES, PLUGINS, HELLO, PING, TIME_SET, INFO, REBOOT, SET, GET, STATS,
                        FW_VERSION)

pytestmark = requires_fw

# 2026-11-12 09:41:05 UTC, shown at UTC+1 -> 10:41
T0_MS = calendar.timegm((2026, 11, 12, 9, 41, 5)) * 1000

@pytest.fixture(scope='module')
def kb():
    return boot()

def test_boot_state_before_any_host(kb):
    assert_healthy(kb)
    text = '\n'.join(kb.lines)
    assert 'Project name:     m80fw' in text
    assert 'm80link: transport uart open' in text
    assert 'm80fw: ready' in text
    kb.run_ms(300)
    assert kb.link_get('dbg.clock') == '--:--'
    ui = kb.link_get('dbg.ui')
    assert ui['link'] == 'NO COMPUTER' and ui['screen'] == 'home' and ui['date'] == 'TIME NOT SET'   # (Home's chip)
    assert kb.link_get('dbg.stats')['gen'] == 0

def test_hello_round_trip(kb):
    rsp = hello(kb)
    assert rsp['proto'] == 1
    assert rsp['fw'] == 'm80fw' and rsp['fw_ver'] == FW_VERSION
    assert 'stats' in rsp['caps']
    assert isinstance(rsp['device_id'], bytes) and 6 <= len(rsp['device_id']) <= 16
    assert rsp['max_frame'] == 4096
    kb.run_ms(400)                                   # UI refresh period is 250 ms
    assert kb.link_get('dbg.ui')['link'] == 'COMPUTER'   # Home's chip: a HELLO without host_name
    assert kb.link_get('dbg.link')['linked'] is True

@pytest.mark.parametrize('payload', ['hi', None, b'\x00' * 100, {'a': [1, 2, {'b': None}]}, 12345, -7, True])
def test_ping_echo(kb, payload):
    f = kb.link_call(CONTROL, PING, payload)
    assert f['kind'] == m80link.RSP
    assert f['payload'] == payload

def test_ping_echo_is_byte_exact(kb):
    raw = bytes.fromhex('a26161016162820203')         # deliberately non-canonical key order
    f = kb.link_call(CONTROL, PING, raw_payload=raw)
    assert f['raw'] == raw

def test_info(kb):
    info = kb.link_request(CONTROL, INFO)
    for k in ('uptime_ms', 'heap_free', 'psram_free', 'sd_total', 'sd_free', 'brightness'):
        assert isinstance(info[k], int), k
    assert 0 < info['uptime_ms'] < 60_000
    assert info['psram_free'] > 16 * 1024 * 1024       # 32 MB HEX PSRAM detected
    assert info['sd_total'] > 0                        # build/sdcard.img mounted

def test_time_set_changes_rendered_clock(kb):
    before = kb.image()
    assert kb.link_request(CONTROL, TIME_SET, {'unix_ms': T0_MS, 'tz_min': 60}) == {}
    kb.run_ms(600)
    assert kb.link_get('dbg.clock') == '10:41'
    ui = kb.link_get('dbg.ui')
    assert ui['date'] == 'THURSDAY 12 NOVEMBER'
    t = kb.link_get('dbg.time')
    assert t['valid'] is True and abs(t['unix_ms'] - (T0_MS + 600)) < 1500
    after = kb.image()
    assert before.tobytes() != after.tobytes()
    # the clock area itself changed
    box = (120, 150, 360, 260)
    assert before.crop(box).tobytes() != after.crop(box).tobytes()

def test_time_set_posix_tz_and_validation(kb):
    kb.link_request(CONTROL, TIME_SET, {'unix_ms': T0_MS, 'tz_min': 0, 'tz': 'CET-1CEST,M3.5.0,M10.5.0/3'})
    kb.run_ms(400)
    assert kb.link_get('dbg.clock') == '10:41'           # November: CET = UTC+1
    kb.link_request(CONTROL, TIME_SET, {'unix_ms': T0_MS, 'tz_min': -480, 'tz': 'America/Los_Angeles'})
    kb.run_ms(400)
    assert kb.link_get('dbg.clock') == '01:41'           # IANA name ignored -> fixed offset from tz_min
    with pytest.raises(LinkError) as e:
        kb.link_request(CONTROL, TIME_SET, {'tz_min': 0})
    assert e.value.code == 2
    with pytest.raises(LinkError) as e:
        kb.link_request(CONTROL, TIME_SET, {'unix_ms': T0_MS, 'tz_min': 100000})
    assert e.value.code == 2
    kb.link_request(CONTROL, TIME_SET, {'unix_ms': T0_MS, 'tz_min': 60, 'future_key': [1, 2]})  # unknown keys ignored
    kb.run_ms(400)
    assert kb.link_get('dbg.clock') == '10:41'

GOLDEN_STATS = {'cpu': 123, 'cpu_mhz': 3200, 'cpu_temp': 455, 'gpu': 0, 'mem_used': 8123, 'mem_total': 32768,
                'net_up': 1024, 'net_down': 1048576}

def test_stats_event_updates_model_and_ui(kb):
    vec = m80link.vector('stats_evt')
    kb.link_send(bytes.fromhex(vec['wire_hex']))         # the golden STATS EVT, byte for byte
    kb.run_ms(400)
    st = kb.link_get('dbg.stats')
    assert st['gen'] >= 1
    assert st['raw'] == GOLDEN_STATS
    ui = kb.link_get('dbg.ui')
    assert ui['cpu'] == '12.3%' and ui['gpu'] == '0.0%'
    assert ui['cpu_mhz'] == '3.20 GHz' and ui['cpu_temp'] == '45.5°C'
    assert ui['mem'] == '7.9 / 32.0 GB'
    assert ui['net_up'] == '1.0 KB/s' and ui['net_down'] == '1.0 MB/s'
    assert ui['gpu_temp'] == '--'
    assert ui['stats_status'] == 'Live from host'

def test_stats_replace_and_partial(kb):
    gen = kb.link_get('dbg.stats')['gen']
    kb.link_event(SYSTEM, STATS, {'cpu': 999, 'gpu_temp': 615, 'unknown_metric': 'x'})
    kb.run_ms(400)
    st = kb.link_get('dbg.stats')
    assert st['gen'] == gen + 1
    assert st['raw'] == {'cpu': 999, 'gpu_temp': 615}     # latest STATS replaces the previous one
    ui = kb.link_get('dbg.ui')
    assert ui['cpu'] == '99.9%' and ui['gpu_temp'] == '61.5°C' and ui['mem'] == '--'
    # STATS sent as a REQ is acknowledged; a non-map payload is rejected
    assert kb.link_request(SYSTEM, STATS, GOLDEN_STATS) == {}
    with pytest.raises(LinkError) as e:
        kb.link_request(SYSTEM, STATS, [1, 2, 3])
    assert e.value.code == 2

def test_brightness_set_get_and_ledc_duty(kb):
    assert kb.link_get('brightness') == 80               # default
    # the duty is min(user level, power limit) (brightness arbiter): ON, so the limit is 100 and the duty the level
    assert (kb.link_get('dbg.power')['state'], kb.link_get('dbg.power')['limit']) == ('on', 100)
    assert kb.m.ledc.duty(0) == round(8191 * 80 / 100)
    assert kb.m.ledc.resolution_bits(0) == 13
    assert kb.link_set('brightness', 37) == {}
    assert kb.link_get('brightness') == 37
    assert kb.m.ledc.duty(0) == round(8191 * 37 / 100)
    assert kb.link_request(CONTROL, INFO)['brightness'] == 37
    for bad in (101, -1, 'x', 2.5):
        with pytest.raises(LinkError) as e:
            kb.link_set('brightness', bad)
        assert e.value.code == 2, bad
    assert kb.link_get('brightness') == 37

def test_brightness_persists_across_reboot(kb):
    """Boot a second machine from the first one's flash (NVS) contents."""
    kb.link_set('brightness', 37)
    flash = bytes(kb.m.flash.data)
    kb2 = boot(flash_data=flash)
    assert_healthy(kb2)
    assert kb2.link_get('brightness') == 37
    assert kb2.m.ledc.duty(0) == round(8191 * 37 / 100)

def test_errors(kb):
    with pytest.raises(LinkError) as e:
        kb.link_request(CONTROL, 999)
    assert e.value.code == 1 and e.value.msg == 'unknown method'
    with pytest.raises(LinkError) as e:
        kb.link_request(42, 1)                          # nobody handles channel 42
    assert e.value.code == 1
    with pytest.raises(LinkError) as e:                 # plugins: still the services stub
        kb.link_request(PLUGINS, 2, {'path': '/'})
    assert e.value.code == 8
    assert 'entries' in kb.link_request(FILES, 2, {'path': '/'})   # files is implemented (test_m80fw_files*.py)
    with pytest.raises(LinkError) as e:
        kb.link_get('no.such.key')
    assert e.value.code == 4
    with pytest.raises(LinkError) as e:
        kb.link_request(CONTROL, GET, raw_payload=b'\xa1\x63ke')     # truncated CBOR
    assert e.value.code == 2
    with pytest.raises(LinkError) as e:                          # "normal" / "safe" / "bootloader" only
        kb.link_request(CONTROL, REBOOT, {'mode': 'turbo'})       # (safe and bootloader: test_m80fw_safemode.py)
    assert e.value.code == 2
    with pytest.raises(LinkError) as e:
        kb.link_request(CONTROL, 16, {'plugin': 'x'})   # OPEN: no plugins yet
    assert e.value.code == 8

def test_err_frame_matches_golden_vector(kb):
    """A device ERR for an unknown method is byte-identical to the golden vector err_unknown_method."""
    kb.link_poll(); kb.link_rx.clear()
    kb.link_send(m80link.encode(CONTROL, m80link.REQ, 9, 999))
    raw = b''
    for _ in range(50):
        kb.run_ms(5)
        raw += kb.m.uart1.host_read()
        if raw.endswith(b'\x00'): break
    vec = '02010303091fe703a2636d73676e756e6b6e6f776e206d6574686f6464636f6465012a9b00'
    assert raw.hex() == vec

def test_garbage_does_not_break_the_link(kb):
    rng = random.Random(1234)                           # deterministic
    dropped0 = kb.link_get('dbg.link')['dropped']
    junk = bytes(rng.getrandbits(8) for _ in range(3000))
    kb.link_send(junk)
    kb.link_send(bytes([0x55]) * 6000 + b'\x00')        # oversize frame
    good = m80link.encode(CONTROL, m80link.REQ, 77, PING, 'x')
    kb.link_send(good[:6] + b'\x00')                    # truncated frame
    bad_crc = bytearray(good); bad_crc[-3] ^= 0x40
    kb.link_send(bytes(bad_crc))                        # bad CRC
    wrong_ver = m80link.cobs_encode(b'\x02' + m80link.cobs_decode(good[:-1])[1:]) + b'\x00'
    kb.link_send(wrong_ver)                             # version 2 frame (CRC now wrong too)
    kb.link_send(b'\x00\x00\x00')                       # idle delimiters
    kb.run_ms(300)
    kb.link_poll(); kb.link_rx.clear()                  # random junk may legitimately contain frames
    assert kb.link_request(CONTROL, PING, 'still alive') == 'still alive'
    assert kb.link_get('dbg.link')['dropped'] > dropped0
    assert_healthy(kb)

def test_frames_split_across_writes(kb):
    """A frame trickling in byte by byte (with time in between) is reassembled."""
    seq = kb.next_seq()
    w = m80link.encode(CONTROL, m80link.REQ, seq, PING, {'k': 'v' * 300})
    for i in range(0, len(w), 7):
        kb.link_send(w[i:i + 7]); kb.run_ms(1)
    for _ in range(100):
        kb.run_ms(5); kb.link_poll()
        hit = [f for f in kb.link_rx if f['seq'] == seq]
        if hit: break
    assert hit and hit[0]['payload'] == {'k': 'v' * 300}
    kb.link_rx.remove(hit[0])

def test_max_size_frame_and_negotiated_limit(kb):
    big = b'\xab' * 4000                                # payload close to the 4096-byte frame limit
    f = kb.link_call(CONTROL, PING, big, timeout_ms=5000)
    assert f['payload'] == big
    hello(kb, max_frame=512)                            # host can only take 512-byte frames
    f = kb.link_call(CONTROL, PING, big, timeout_ms=5000)
    assert f['kind'] == m80link.ERR and f['payload']['code'] == 7
    hello(kb)                                           # back to 4096

def test_link_indicator_times_out(kb):
    """Linked (Home's chip: the computer's name, the ok dot) needs a frame from the host at least every 15 s (the host
    streams STATS every 1 s)."""
    hello(kb)
    kb.link_set('dbg.screen', 'home')
    kb.run_ms(600)
    assert kb.link_get('dbg.ui')['link'] == 'COMPUTER'
    def green_dot(img):                                 # the chip's dot (token `ok`, graphite #39db84) in Home's top row
        return any(g > 180 and r < 120 and b < 170 for r, g, b in img.crop((16, 12, 464, 44)).getdata())
    kb.run_ms(600)
    assert green_dot(kb.image())
    kb.run_ms(16_000)                                   # host silent: no frames at all (any GET would count)
    assert not green_dot(kb.image())
    kb.run_ms(10)
    assert kb.link_get('dbg.ui')['link'] in ('NO COMPUTER', 'COMPUTER')
    kb.run_ms(400)
    assert kb.link_get('dbg.ui')['link'] == 'COMPUTER'      # any frame revives it (HELLO was already done)
    assert green_dot(kb.image()) or kb.run_ms(300) and green_dot(kb.image())

# ---------------------------------------------------------------------------------------------- v1 clarifications

def _vector(name):
    return m80link.vector(name)

def test_boot_id_in_hello_and_info(kb):
    rsp = hello(kb)
    info = kb.link_request(CONTROL, INFO)
    assert isinstance(rsp['boot_id'], int) and rsp['boot_id'] == info['boot_id']
    # NVS boot counter in the low 16 bits; the emulator's RNG reads 0, so a fresh flash is boot #1
    assert rsp['boot_id'] & 0xFFFF == 1
    assert kb.link_get('dbg.link')['boot_count'] == 1
    assert hello(kb)['boot_id'] == rsp['boot_id']           # stable for the whole boot

def test_boot_id_changes_across_reboots_and_is_deterministic(kb):
    first = kb.link_request(CONTROL, INFO)['boot_id']
    kb2 = boot(flash_data=bytes(kb.m.flash.data))           # "restart": same NVS, new machine
    assert_healthy(kb2)
    second = hello(kb2)['boot_id']
    assert second != first and second & 0xFFFF == 2
    kb3 = boot(flash_data=bytes(kb.m.flash.data))           # same starting flash -> same boot id
    assert hello(kb3)['boot_id'] == second

def test_hello_session_identity_exposed_via_get(kb):
    vec = _vector('hello_req_session')
    assert kb.link_get('link.host_id') is None               # earlier HELLOs carried none
    f = kb.link_call(CONTROL, HELLO, raw_payload=bytes.fromhex(vec['payload_hex']))
    assert f['kind'] == m80link.RSP
    assert kb.link_get('link.host_id') == bytes(range(0xA0, 0xB0))
    assert kb.link_get('link.host_name') == 'studio-mac'
    hello(kb)                                                # a HELLO without identity clears it
    assert kb.link_get('link.host_id') is None and kb.link_get('link.host_name') == ''
    # wrong-length host_id is ignored, not an error
    kb.link_request(CONTROL, HELLO, {'proto': 1, 'host': 'x', 'host_ver': '0', 'max_frame': 4096,
                                     'host_id': b'short', 'host_name': 'n' * 300})
    assert kb.link_get('link.host_id') is None and kb.link_get('link.host_name') == 'n' * 63

def test_retried_request_is_answered_from_cache_until_hello(kb):
    hello(kb)
    replayed0 = kb.link_get('dbg.link')['replayed']
    seq = kb.next_seq()
    # GET dbg.time: a reply that changes with time and fits the cache (M80_LINK_DEDUPE_MAX_PAYLOAD; INFO, which outgrew
    # the old 256-byte limit with the clock contract's "clock" entry, has its own test below)
    get = {'key': 'dbg.time'}
    a = kb.link_call(CONTROL, GET, get, seq=seq)
    kb.run_ms(300)
    b = kb.link_call(CONTROL, GET, get, seq=seq)             # a retry: same seq, same payload
    assert a['raw'] == b['raw']                              # identical bytes, the time included
    assert kb.link_get('dbg.link')['replayed'] == replayed0 + 1
    hello(kb)                                                # new host session: the cache is cleared
    c = kb.link_call(CONTROL, GET, get, seq=seq)
    assert c['payload']['value']['unix_ms'] > a['payload']['value']['unix_ms']

def test_retried_info_is_answered_from_cache_until_hello(kb):
    """INFO, with the clock contract's "clock" entry larger than the 256 bytes the cache used to keep, is remembered
    again (M80_LINK_DEDUPE_MAX_PAYLOAD 384)."""
    hello(kb)
    kb.link_request(CONTROL, TIME_SET, {'unix_ms': T0_MS, 'tz_min': 60})   # "clock" synced: set_ms is a number
    replayed0 = kb.link_get('dbg.link')['replayed']
    seq = kb.next_seq()
    a = kb.link_call(CONTROL, INFO, seq=seq)
    assert a['kind'] == m80link.RSP and len(a['raw']) > 256 and a['payload']['clock']['state'] == 'synced'
    kb.run_ms(300)
    b = kb.link_call(CONTROL, INFO, seq=seq)                 # a retry: same seq, same (empty) payload
    assert a['raw'] == b['raw']                              # identical bytes, uptime included
    assert kb.link_get('dbg.link')['replayed'] == replayed0 + 1
    hello(kb)                                                # new host session: the cache is cleared
    c = kb.link_call(CONTROL, INFO, seq=seq)
    assert c['payload']['uptime_ms'] > a['payload']['uptime_ms']

def test_info_at_the_minimum_frame_size(kb):
    """A peer that negotiated max_frame 256 (the protocol's minimum) receives at most 247 bytes of payload: INFO larger
    than that is answered ERR 7 "reply exceeds max_frame" -- and a retry gets the same answer from the cache."""
    hello(kb)
    info = kb.link_call(CONTROL, INFO)
    size = len(info['raw'])
    print(f'\nINFO payload {size} bytes (clock {info["payload"]["clock"]["state"]})')
    hello(kb, max_frame=256)
    seq = kb.next_seq()
    f = kb.link_call(CONTROL, INFO, seq=seq)
    if size <= 247:
        assert f['kind'] == m80link.RSP
    else:
        assert f['kind'] == m80link.ERR and f['payload'] == {'code': 7, 'msg': 'reply exceeds max_frame'}
    assert kb.link_call(CONTROL, INFO, seq=seq)['raw'] == f['raw']
    hello(kb)

def test_unknown_channel_err_matches_golden_vector(kb):
    kb.link_poll(); kb.link_rx.clear()
    kb.link_send(m80link.encode(42, m80link.REQ, 5, 1))
    raw = b''
    for _ in range(50):
        kb.run_ms(5)
        raw += kb.m.uart1.host_read()
        if raw.endswith(b'\x00'): break
    assert raw.hex() == _vector('err_unknown_channel')['wire_hex']
    for chan in (4, 15, 16, 17, 254):                        # never-assigned reserved + unopened dynamic channels
        with pytest.raises(LinkError) as e:
            kb.link_request(chan, 1)
        assert (e.value.code, e.value.msg) == (1, 'unknown channel')

def test_max_frame_floor_is_256(kb):
    hello(kb, max_frame=100)                                 # below the floor: treated as 256
    assert kb.link_call(CONTROL, PING, b'\xab' * 200)['payload'] == b'\xab' * 200
    f = kb.link_call(CONTROL, PING, b'\xab' * 300)
    assert f['kind'] == m80link.ERR and f['payload']['code'] == 7
    hello(kb)

def test_time_set_posix_rules(kb):
    vec = _vector('time_set_posix_tz')                       # MST7MDT at 1794500000000 = 2026-11-12 16:13:20 UTC
    f = kb.link_call(CONTROL, TIME_SET, raw_payload=bytes.fromhex(vec['payload_hex']))
    assert f['kind'] == m80link.RSP
    kb.run_ms(400)
    assert kb.link_get('dbg.clock') == '09:13'               # November: MST = UTC-7
    assert kb.link_get('dbg.time')['tz'] == 'MST7MDT,M3.2.0,M11.1.0'
    kb.link_request(CONTROL, TIME_SET, {'unix_ms': T0_MS, 'tz_min': 0, 'tz': '<+0530>-5:30'})
    kb.run_ms(400)
    assert kb.link_get('dbg.clock') == '15:11'               # quoted POSIX names are rules too
    kb.link_request(CONTROL, TIME_SET, {'unix_ms': T0_MS, 'tz_min': 120, 'tz': 'not a rule'})
    kb.run_ms(400)
    assert kb.link_get('dbg.clock') == '11:41'               # unparsable -> fixed tz_min

def test_reboot_normal_replies_then_restarts(kb):
    """Run last: the reply, then one software restart of the chip (emulated in place) into a normal boot.
    A retried REBOOT (same seq) is answered from the cache; another REBOOT while pending schedules nothing."""
    resets0 = kb.reset_count
    seq = kb.next_seq()
    first = kb.link_call(CONTROL, REBOOT, {'mode': 'normal'}, seq=seq)
    assert first['kind'] == m80link.RSP and first['payload'] == {}
    retry = kb.link_call(CONTROL, REBOOT, {'mode': 'normal'}, seq=seq)
    assert retry['raw'] == first['raw']
    assert kb.link_request(CONTROL, REBOOT, {'mode': 'normal'}) == {}
    try:
        kb.wait_log(r'reboot requested by host', timeout_ms=1000)
    except TimeoutError:
        pytest.fail('no reboot log line')
    assert sum('reboot requested by host' in l for l in kb.lines) == 1
    r = kb.wait_reset(timeout_ms=2000)
    assert (r['kind'], r['reason'], r['download']) == ('cpu', 0x0C, False), r       # RESET_REASON_CPU0_SW
    assert kb.reset_count == resets0 + 1
    kb.wait_log(r'safemode: boot: reset sw, record kept, failed starts 0 -> none', timeout_ms=5000)
    kb.wait_log(r'main_task: Returned from app_main', timeout_ms=20_000)
    assert kb.reset_count == resets0 + 1, kb.resets                                 # exactly one restart
