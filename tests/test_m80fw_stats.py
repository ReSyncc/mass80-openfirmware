"""The stats layout on the custom firmware in the emulator (docs/contracts/gaps1/README.md "Rows 10 and 11", "Device:
reading the section"; "Acceptance tests", gaps1-stats-fw) -- the real profile component on SD images made for the
module, the test acting as the computer's service:

* the neutral profile: the default layout (cpu, gpu, mem, net at 1000 ms, source "default"), the built screen's
  order; after the handshake's activation exactly one SUBSCRIBE, gaps1_system_subscribe_default_req (seq aside), no
  "keys"; answered with gaps1_system_subscribe_rsp: dbg.stats_layout "subscribed" 1000;
* a cached host profile carrying fixtures/stats_section_example.json: memory, CPU, network, GPU temperature at 2000 ms
  (dbg.stats_layout, dbg.stats_screen), one SUBSCRIBE gaps1_system_subscribe_req (seq aside), one full repaint of the
  Stats page for the new layout and none for the same layout again;
* every case of fixtures/stats_section_cases.json as a cached profile's stats.cbor gives its layout and source; a
  stats.cbor over 256 bytes (TOO_LARGE) is the default;
* an ERR answer and no answer are not retried (until the next activation, which subscribes again: every activation
  while a session is live, the same layout included); nothing before a HELLO;
* a COMMIT's activation and a FORGET's subscribe with their layouts' cadence (BEGIN / upload / COMMIT through the
  files channel, as the service syncs).

The Stats screen's looks and goldens: test_m80fw_stats_screen.py."""
import hashlib, json, os
import cbor2
import pytest
from m80fw_util import ROOT, FW, requires_fw, Mass80, hold_lit, assert_healthy, LinkError, m80link, CONTROL, SYSTEM
from test_m80fw_files import make_sd, discard_sd, upload
from test_m80fw_theme_seam import Flushes, full_passes, assert_one_full_repaint

pytestmark = requires_fw

FIX = os.path.join(ROOT, 'docs', 'contracts', 'gaps1', 'fixtures')
SUBSCRIBE, PROFILE = 2, 7
BEGIN, COMMIT, FORGET = 2, 3, 5
DEFAULT = {'shown': ['cpu', 'gpu', 'mem', 'net'], 'interval_ms': 1000}


def fixture(name):
    with open(os.path.join(FIX, name), encoding='utf-8') as f:
        return json.load(f)


def vec(name): return m80link.vector(name)


def section(shown, interval_ms=None, **extra):
    d = {'v': 1, 'shown': shown}
    if interval_ms is not None:
        d['interval_ms'] = interval_ms
    d.update(extra)
    return cbor2.dumps(d, canonical=True)


EXAMPLE = bytes.fromhex(fixture('stats_section_example.json')['cbor_hex'])
CASES = fixture('stats_section_cases.json')


def sha(b): return hashlib.sha256(b).digest()


def profile_files(host_id, rev, name, sections):
    """The files a COMMIT leaves for a profile: {card path: bytes} (docs/contracts/profiles "Device storage")."""
    d = f'/hosts/{host_id.hex()}'
    files = {f'{d}/{p}': b for p, b in sections.items()}
    files[f'{d}/manifest.cbor'] = cbor2.dumps({'v': 1, 'host_id': host_id, 'rev': rev, 'name': name,
                                               'files': {p: sha(b) for p, b in sections.items()}}, canonical=True)
    return files


# computers with a cached profile on the module's card
STUDIO = bytes(range(0xA0, 0xB0))                 # the example layout
MORE = bytes(range(0xB0, 0xC0))                   # the reference's other choice (stats-more)
FEW = bytes(range(0xC0, 0xD0))                    # two stats at 5 s
PLAIN = bytes(range(0xD0, 0xE0))                  # a profile without stats.cbor
BIG = bytes(range(0xE0, 0xF0))                    # stats.cbor over its 256 bytes
CASE_IDS = {c['name']: bytes([0x10 + i]) * 16 for i, c in enumerate(CASES) if c['cbor_hex'] is not None}
MORE_SHOWN = ['cpu_temp', 'gpu_mem', 'gpu_temp', 'mem']
FEW_SHOWN = ['net', 'cpu']


def card_files():
    files = {}
    files.update(profile_files(STUDIO, bytes(8), 'Studio Mac', {'stats.cbor': EXAMPLE}))
    files.update(profile_files(MORE, bytes([2] * 8), 'Studio Mac', {'stats.cbor': section(MORE_SHOWN)}))
    files.update(profile_files(FEW, bytes([3] * 8), 'Few Mac', {'stats.cbor': section(FEW_SHOWN, 5000)}))
    files.update(profile_files(PLAIN, bytes([4] * 8), 'Plain Mac', {'other.cbor': b'\xa0'}))
    files.update(profile_files(BIG, bytes([5] * 8), 'Big Mac', {'stats.cbor': section(['gpu'], 2000, pad='x' * 240)}))
    for c in CASES:
        if c['cbor_hex'] is not None:
            files.update(profile_files(CASE_IDS[c['name']], bytes([9] * 8), 'Case ' + c['name'],
                                       {'stats.cbor': bytes.fromhex(c['cbor_hex'])}))
    assert len(section(['gpu'], 2000, pad='x' * 240)) > 256
    return files


def hello(kb, host_id=None, host_name='Studio Mac'):
    """A HELLO with the computer's name, and its host_id when given (none: the neutral profile)."""
    p = {'proto': 1, 'host': 'pytest', 'host_ver': '0.0.1', 'max_frame': 4096, 'host_name': host_name}
    if host_id is not None:
        p['host_id'] = host_id
    return kb.link_request(CONTROL, 1, p)


def subscribes(kb, run_ms=0):
    """The SUBSCRIBE requests the device sent so far (after running run_ms), consumed: their frames."""
    if run_ms:
        kb.run_ms(run_ms)
    kb.link_poll()
    got = [f for f in kb.link_rx if f['chan'] == SYSTEM and f['kind'] == m80link.REQ and f['method'] == SUBSCRIBE]
    kb.link_rx[:] = [f for f in kb.link_rx if f not in got]
    return got


def answer(kb, f, kind=m80link.RSP, payload=None):
    """Answer a device request as the service does: RSP {} (gaps1_system_subscribe_rsp's payload) or an ERR."""
    raw = bytes.fromhex(vec('gaps1_system_subscribe_rsp')['payload_hex']) if payload is None else \
        cbor2.dumps(payload, canonical=True)
    kb.link_send(m80link.encode(f['chan'], kind, f['seq'], f['method'], raw_payload=raw))
    kb.run_ms(200)


def is_vector(f, name):
    """The frame is the golden frame `name`, seq aside: channel, kind, method and payload bytes."""
    v = vec(name)
    assert (f['chan'], f['kind'], f['method']) == (v['chan'], v['kind'], v['method']), (f, v)
    assert f['raw'] == bytes.fromhex(v['payload_hex']), (f['raw'].hex(), v['payload_hex'])


def layout(kb): return kb.link_get('dbg.stats_layout')


def screen(kb): return kb.link_get('dbg.stats_screen')


def show(kb, name, settle_ms=600):
    kb.link_set('dbg.screen', name)
    kb.run_ms(settle_ms)
    assert kb.link_get('dbg.screen') == name


@pytest.fixture(scope='module')
def card(tmp_path_factory):
    img = make_sd(str(tmp_path_factory.mktemp('stats-sd')), card_files())
    kb = None
    try:
        kb = Mass80(FW, sdcard=img).boot()
        yield kb, img
    finally:
        discard_sd(kb, img)


# ------------------------------------------------------------------------------------------------ the neutral profile
def test_neutral_default_and_one_subscribe(card):
    kb, _ = card
    kb.run_ms(500)
    assert layout(kb) == dict(DEFAULT, source='default', subscribed=None)
    assert subscribes(kb, 1000) == []                       # no session: nothing
    hello(kb)                                               # no host_id: the neutral profile
    hold_lit(kb)
    [f] = subscribes(kb, 400)
    is_vector(f, 'gaps1_system_subscribe_default_req')
    assert layout(kb)['subscribed'] is None                 # not answered yet
    answer(kb, f)
    assert layout(kb) == dict(DEFAULT, source='default', subscribed=1000)
    assert subscribes(kb, 3000) == []                       # once
    assert [c['id'] for c in screen(kb)['cards']] == DEFAULT['shown']     # the built screen's order
    assert_healthy(kb)


# ------------------------------------------------------------------------------------------------ a host profile
def test_example_layout_from_the_cache(card):
    """The handshake activates the cached profile with the example section: the layout, its order on the screen, one
    SUBSCRIBE {"interval_ms": 2000} and one full repaint of the Stats page (shown, nothing else moving: no samples)."""
    kb, _ = card
    show(kb, 'stats')
    kb.run_ms(600)
    with Flushes(kb) as fl:
        hello(kb, STUDIO)
        [f] = subscribes(kb, 600)
    is_vector(f, 'gaps1_system_subscribe_req')
    assert_one_full_repaint(fl.rects, 'the example layout')
    assert layout(kb) == {'shown': ['mem', 'cpu', 'net', 'gpu_temp'], 'interval_ms': 2000, 'source': 'section',
                          'subscribed': None}
    s = screen(kb)
    assert [c['id'] for c in s['cards']] == ['mem', 'cpu', 'net', 'gpu_temp']
    assert [c['label'] for c in s['cards']] == ['MEMORY', 'CPU', 'NETWORK', 'GPU TEMP']
    assert s['chip'] == 'STUDIO MAC'                        # the profile's name
    answer(kb, f)
    assert layout(kb)['subscribed'] == 2000
    # the same computer again: an activation with the same layout -- a SUBSCRIBE (every activation), no repaint
    relayouts = screen(kb)['relayouts']
    with Flushes(kb) as fl:
        hello(kb, STUDIO)
        [f] = subscribes(kb, 600)
    is_vector(f, 'gaps1_system_subscribe_req')
    assert fl.rects == [] and screen(kb)['relayouts'] == relayouts
    assert layout(kb)['subscribed'] is None                 # a new session: nothing answered in it yet
    answer(kb, f)
    assert layout(kb)['subscribed'] == 2000
    show(kb, 'home')
    assert_healthy(kb)


def test_every_section_case_from_a_profile(card):
    """fixtures/stats_section_cases.json: each file as a cached profile's stats.cbor gives its layout and source
    ("absent": a profile without stats.cbor); a stats.cbor over 256 bytes is the default."""
    kb, _ = card
    for c in CASES:
        hello(kb, CASE_IDS[c['name']] if c['cbor_hex'] is not None else PLAIN)
        kb.run_ms(600)                                      # (the activation tick, then the screen's refresh)
        got = layout(kb)
        assert {k: got[k] for k in ('shown', 'interval_ms', 'source')} == dict(c['layout'], source=c['source']), \
            (c['name'], got)
        assert [x['id'] for x in screen(kb)['cards']] == c['layout']['shown'], c['name']
    hello(kb, BIG)
    kb.run_ms(300)
    assert layout(kb) == dict(DEFAULT, source='default', subscribed=None)
    assert kb.link_get('dbg.profile')['active']['name'] == 'Big Mac'      # (the profile itself is active)
    subscribes(kb)
    assert_healthy(kb)


def test_err_and_no_answer_are_not_retried(card):
    kb, _ = card
    subscribes(kb, 300)
    hello(kb, FEW)
    [f] = subscribes(kb, 400)
    assert f['payload'] == {'interval_ms': 5000}
    answer(kb, f, m80link.ERR, {'code': 2, 'msg': 'interval_ms'})
    assert layout(kb)['subscribed'] is None
    assert subscribes(kb, 4000) == []                       # not retried
    assert [c['id'] for c in screen(kb)['cards']] == FEW_SHOWN
    hello(kb, FEW)                                          # the next activation asks again
    [f] = subscribes(kb, 400)
    assert f['payload'] == {'interval_ms': 5000}
    assert subscribes(kb, 4000) == []                       # no answer (the request times out): not retried either
    assert layout(kb)['subscribed'] is None
    answer(kb, f)                                           # an answer after the timeout counts for nothing
    assert layout(kb)['subscribed'] is None
    assert any('SUBSCRIBE 5000 ms not answered' in l for l in kb.lines)
    assert_healthy(kb)


def test_commit_and_forget_subscribe_with_their_layout(card):
    """A sync of the session host's profile (BEGIN, upload stats.cbor, COMMIT) activates it: its layout and one
    SUBSCRIBE at its cadence; FORGET of the active profile: neutral, one SUBSCRIBE at 1000."""
    kb, _ = card
    hello(kb, STUDIO)
    kb.run_ms(300)
    subscribes(kb)
    new = section(['gpu', 'cpu'], 5000)
    rev = bytes([7] * 8)
    assert kb.link_request(PROFILE, BEGIN, {'rev': rev, 'name': 'Studio Mac'}) == {}
    assert upload(kb, f'/hosts/{STUDIO.hex()}/.incoming/stats.cbor', new) == {}
    assert kb.link_request(PROFILE, COMMIT, {'rev': rev, 'manifest': {'stats.cbor': sha(new)}},
                           timeout_ms=10_000) == {}
    [f] = subscribes(kb, 400)
    assert f['payload'] == {'interval_ms': 5000}
    assert layout(kb) == {'shown': ['gpu', 'cpu'], 'interval_ms': 5000, 'source': 'section', 'subscribed': None}
    answer(kb, f)
    assert layout(kb)['subscribed'] == 5000
    assert kb.link_request(PROFILE, FORGET, {'host_id': STUDIO}, timeout_ms=10_000) == {}
    [f] = subscribes(kb, 400)
    is_vector(f, 'gaps1_system_subscribe_default_req')
    assert layout(kb) == dict(DEFAULT, source='default', subscribed=5000)  # (this session's last answer)
    answer(kb, f)
    assert layout(kb)['subscribed'] == 1000
    assert subscribes(kb, 2000) == []
    assert_healthy(kb)
