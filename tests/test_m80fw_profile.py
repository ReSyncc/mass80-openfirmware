"""profile (channel 7, docs/contracts/profiles) on the custom firmware in the emulator: the real m80fw binary with SD
card images built for each test (tools/mksdcard.py, in temp dirs, deleted afterwards), driven over the emulated host
link with the test acting as the computer's service.

Covers the contract's emulator acceptance tests: every request vector of fixtures/vectors.json answered byte for byte
from a matching card, the ACTIVE EVTs, two computers alternating across restarts, neutral before any HELLO / after a
HELLO without host_id / without a card, a HELLO or a restart between BEGIN and COMMIT, FORGET, the profile staying
active after the link is lost, LIST order and cut. Power loss during a COMMIT: test_m80fw_profile_power.py.

The firmware's sections (theme, ...) are whatever components are linked in; dbg.profile's "sections" is checked
against the activated profile's files whatever they are."""
import hashlib, json, os, re
import cbor2
import pytest
from m80fw_util import ROOT, requires_fw, Mass80, FW, assert_healthy, LinkError, m80link, CONTROL
from test_m80fw_files import make_sd, discard_sd, fat_tree, upload

pytestmark = requires_fw

CHAN = 7
STATE, BEGIN, COMMIT, ACTIVE, FORGET, LIST = 1, 2, 3, 4, 5, 6
HELLO, TIME_SET, REBOOT = 1, 3, 5
FIX = os.path.join(ROOT, 'docs', 'contracts', 'profiles', 'fixtures')
THEME_FIX = os.path.join(ROOT, 'docs', 'contracts', 'theme', 'fixtures')
with open(os.path.join(FIX, 'vectors.json')) as _f:
    VEC = {v['name']: v for v in json.load(_f)}


def section(theme_id):
    with open(os.path.join(THEME_FIX, f'section_{theme_id}.json')) as f:
        return bytes.fromhex(json.load(f)['cbor_hex'])


GRAPHITE, PAPER = section('graphite'), section('paper')
WORK, STUDIO = bytes(range(16)), bytes(range(0xA0, 0xB0))
REV_OLD, REV_NEW, REV_STUDIO = (bytes.fromhex('f7d4aa004980f591'), bytes.fromhex('ba334df4ccf02199'),
                                bytes.fromhex('afeb709bae33cfc5'))
WORK_USED_MS, STUDIO_USED = 1794500000 * 1000, 1794413600   # fixtures/list_rsp.json


def sha(b): return hashlib.sha256(b).digest()


def hdir(host_id, suffix=''): return f'/hosts/{host_id.hex()}{suffix}'


def profile_files(host_id, rev, name, sections, last_used=0):
    """The files a COMMIT leaves for a profile: {card path: bytes}."""
    d = hdir(host_id)
    files = {f'{d}/{p}': b for p, b in sections.items()}
    files[f'{d}/manifest.cbor'] = cbor2.dumps({'v': 1, 'host_id': host_id, 'rev': rev, 'name': name,
                                               'files': {p: sha(b) for p, b in sections.items()}}, canonical=True)
    if last_used: files[f'{d}/last_used'] = cbor2.dumps(last_used)
    return files


STORY = {**profile_files(WORK, REV_OLD, 'Work Mac', {'theme.cbor': GRAPHITE}),
         **profile_files(STUDIO, REV_STUDIO, 'Studio Mac', {'theme.cbor': PAPER}, STUDIO_USED)}


def hello(kb, host_id=None, max_frame=4096):
    p = {'proto': 1, 'host': 'pytest', 'host_ver': '0.0.1', 'max_frame': max_frame}
    if host_id is not None: p.update(host_id=host_id, host_name='pytest computer')
    return kb.link_request(CONTROL, HELLO, p)


def actives(kb, run_ms=300):
    """The ACTIVE EVTs received so far (after running a little): their frames, consumed."""
    kb.run_ms(run_ms)
    kb.link_poll()
    out = [f for f in kb.link_rx if f['chan'] == CHAN and f['kind'] == m80link.EVT]
    kb.link_rx = [f for f in kb.link_rx if not (f['chan'] == CHAN and f['kind'] == m80link.EVT)]
    assert all(f['method'] == ACTIVE for f in out), out
    return out


def is_vector(f, name, seq_aside=False):
    v = VEC[name]
    want = (v['chan'], v['kind'], v['method'], v['payload_hex'])
    assert (f['chan'], f['kind'], f['method'], f['raw'].hex()) == want, (name, f)
    if not seq_aside:
        assert f['seq'] == v['seq'], name
        assert m80link.encode(f['chan'], f['kind'], f['seq'], f['method'], raw_payload=f['raw']).hex() == v['wire_hex']
    return True


def vreq(kb, name, seq=None, method=None, payload_of=None):
    """Send request vector `name` (or seq/method with the payload of `payload_of`); returns the reply frame."""
    if name:
        v = VEC[name]
        seq, method, raw = v['seq'], v['method'], bytes.fromhex(v['payload_hex'])
    else:
        raw = bytes.fromhex(VEC[payload_of]['payload_hex']) if payload_of else b''
    return kb.link_call(CHAN, method, seq=seq, raw_payload=raw, timeout_ms=10_000)


def rq(kb, method, payload=None):
    return kb.link_request(CHAN, method, payload, timeout_ms=10_000)


def err(kb, method, payload=None):
    with pytest.raises(LinkError) as e:
        rq(kb, method, payload)
    return e.value.code, e.value.msg


def dbg(kb): return kb.link_get('dbg.profile')


def check_sections(d, files=None):
    """dbg.profile's sections match the active profile's files (whatever sections the firmware registers)."""
    for s in d['sections']:
        if files is None:
            assert (s['status'], s['bytes']) == ('none', 0), s
        elif f"{s['name']}.cbor" in files:
            assert (s['status'], s['bytes']) == ('present', len(files[f"{s['name']}.cbor"])), s
        else:
            assert s['status'] == 'absent', s


def is_active(kb, host_id, rev=None, source=None):
    a = dbg(kb)['active']
    if host_id is None: return a['host_id'] is None and a['rev'] is None and a['source'] == 'neutral'
    return a['host_id'] == host_id and (rev is None or a['rev'] == rev) and (source is None or a['source'] == source)


def card_has(tree, host_id, files):
    """The profile directory holds exactly the manifest, last_used and these section files."""
    d = hdir(host_id).lower()
    names = {p.rsplit('/', 1)[1] for p in tree if p.startswith(d + '/') and p.count('/') == 3}
    if names - {'manifest.cbor', 'last_used'} != set(files): return False
    return all(tree[f'{d}/{p}'][0] == b for p, b in files.items())


def no_temporaries(tree):
    return not any(p.endswith(('.new', '.old')) or '/.incoming' in p for p in tree if p.startswith('/hosts/'))


@pytest.fixture
def card(tmp_path_factory):
    """card(files) -> (kb, img): a booted machine with a card holding `files` (None: no card at all)."""
    made = []

    def make(files=STORY):
        if files is None:
            kb = Mass80(FW, sdcard='').boot()
            made.append((kb, None))
            return kb, None
        img = make_sd(str(tmp_path_factory.mktemp('profile-sd')), files)
        kb = Mass80(FW, sdcard=img).boot()
        made.append((kb, img))
        return kb, img
    yield make
    for kb, img in made:
        if img: discard_sd(kb, img)

# ------------------------------------------------------------------------------------------------ tests


def test_capability_boot_check_and_neutral_before_any_hello(card):
    kb, img = card()
    line = next(l for l in kb.lines if 'channels registered:' in l)
    assert 'profile' in line
    assert any(re.search(r'profile: 2 cached profile\(s\) on the card', l) for l in kb.lines)
    d = dbg(kb)                                       # no HELLO yet: neutral, from the boot activation
    assert d['active'] == {'host_id': None, 'rev': None, 'source': 'neutral', 'name': ''}
    assert d['activations'] == 1 and d['cached'] == 2 and d['incoming'] is False
    check_sections(d)
    caps = hello(kb)['caps']
    assert 'profile' in caps and caps.index('power') < caps.index('profile')      # channel order
    with pytest.raises(LinkError) as e:
        kb.link_request(CHAN, 0x7FFF)
    assert (e.value.code, e.value.msg) == (1, 'unknown method')
    assert_healthy(kb)


def test_every_vector_from_a_matching_card(card):
    kb, img = card()
    hello(kb, WORK)
    [f] = actives(kb)
    is_vector(f, 'profile_active_cache', seq_aside=True)          # the handshake: its cached (old) profile
    d = dbg(kb)
    assert d['active']['name'] == 'Work Mac'
    check_sections(d, {'theme.cbor': GRAPHITE})
    is_vector(vreq(kb, 'profile_state_req'), 'profile_state_rsp')
    is_vector(vreq(kb, None, 78, COMMIT, 'profile_commit_req'), 'profile_commit_err_rev')   # no BEGIN yet
    is_vector(vreq(kb, 'profile_begin_req'), 'profile_begin_rsp')
    assert dbg(kb)['incoming'] is True
    is_vector(vreq(kb, None, 76, COMMIT, 'profile_commit_req'), 'profile_commit_err_missing')
    staged = hdir(WORK) + '/.incoming/theme.cbor'
    assert upload(kb, staged, GRAPHITE) == {}
    is_vector(vreq(kb, None, 77, COMMIT, 'profile_commit_req'), 'profile_commit_err_hash')
    assert upload(kb, staged, PAPER) == {}
    assert kb.link_request(CONTROL, TIME_SET, {'unix_ms': WORK_USED_MS, 'tz_min': 0}) == {}
    is_vector(vreq(kb, 'profile_commit_req'), 'profile_commit_rsp')
    [f] = actives(kb)
    is_vector(f, 'profile_active_sync', seq_aside=True)
    is_vector(vreq(kb, 'profile_list_req'), 'profile_list_rsp')   # last_used: the sync, then Studio's
    is_vector(vreq(kb, 'profile_forget_req'), 'profile_forget_rsp')
    is_vector(vreq(kb, None, 84, FORGET, 'profile_forget_req'), 'profile_forget_err')
    tree = fat_tree(img)
    assert card_has(tree, WORK, {'theme.cbor': PAPER}) and no_temporaries(tree)
    assert hdir(STUDIO).lower() not in tree
    assert tree[hdir(WORK).lower() + '/last_used'][0] == cbor2.dumps(WORK_USED_MS // 1000)
    # a computer without host_id
    hello(kb)
    [f] = actives(kb)
    is_vector(f, 'profile_active_neutral', seq_aside=True)
    assert is_active(kb, None)
    is_vector(vreq(kb, None, 72, STATE), 'profile_state_rsp_no_host')
    is_vector(vreq(kb, None, 74, BEGIN, 'profile_begin_req'), 'profile_begin_err_no_host')
    # Work Mac forgotten (from any session), then its handshake: nothing cached, neutral
    assert rq(kb, FORGET, {'host_id': WORK}) == {}
    hello(kb, WORK)
    [f] = actives(kb)
    is_vector(f, 'profile_active_neutral', seq_aside=True)
    is_vector(vreq(kb, None, 71, STATE), 'profile_state_rsp_not_cached')
    d = dbg(kb)
    assert d['cached'] == 0
    # every COMMIT, activation and card access above ran on the link task (6 KiB of stack): room to spare
    assert d['link_stack_free'] >= 1536, d['link_stack_free']
    tree = fat_tree(img)
    assert '/hosts' in tree and not [p for p in tree if p.startswith('/hosts/')]
    assert_healthy(kb)


def test_no_card_neutral_and_err_4_everywhere(card):
    kb, _ = card(None)
    assert any('profile: no SD card' in l for l in kb.lines)
    assert 'profile' in hello(kb, WORK)['caps']
    [f] = actives(kb)
    is_vector(f, 'profile_active_neutral', seq_aside=True)
    is_vector(vreq(kb, None, 86, STATE), 'profile_err_no_sd')
    for method, payload in [(STATE, None), (BEGIN, {'rev': REV_NEW, 'name': 'Work Mac'}),
                            (COMMIT, {'rev': REV_NEW, 'manifest': {}}), (FORGET, {'host_id': WORK}), (LIST, None),
                            (BEGIN, None), (FORGET, {'host_id': b'short'})]:   # even malformed ones
        assert err(kb, method, payload) == (4, 'no sd card'), (method, payload)
    assert err(kb, ACTIVE)[0] == 1
    d = dbg(kb)
    assert is_active(kb, None) and d['cached'] == 0 and d['incoming'] is False
    check_sections(d)
    assert_healthy(kb)


def test_two_computers_alternate_across_restarts(card):
    kb, img = card()
    for rnd in range(2):
        for host, rev, name, files in ((WORK, REV_OLD, 'Work Mac', {'theme.cbor': GRAPHITE}),
                                       (STUDIO, REV_STUDIO, 'Studio Mac', {'theme.cbor': PAPER})):
            assert is_active(kb, None)                                 # neutral after every restart
            hello(kb, host)
            [f] = actives(kb)
            assert f['payload'] == {'host_id': host, 'rev': rev, 'source': 'cache'}
            d = dbg(kb)
            assert d['active'] == {'host_id': host, 'rev': rev, 'source': 'cache', 'name': name}
            check_sections(d, files)
            assert rq(kb, STATE)['rev'] == rev
            if rnd == 0:
                kb.power_cycle().boot()
            else:                                                      # a reboot the computer asks for
                since = kb.reset_count
                assert kb.link_request(CONTROL, REBOOT, {'mode': 'normal'}) == {}
                kb.wait_reset(since=since)
                kb.boot()
    assert_healthy(kb)


def test_hello_or_restart_between_begin_and_commit(card):
    kb, img = card()
    hello(kb, WORK)
    actives(kb)
    for interruption in ('hello', 'restart'):
        assert rq(kb, BEGIN, {'rev': REV_NEW, 'name': 'Work Mac'}) == {}
        assert upload(kb, hdir(WORK) + '/.incoming/theme.cbor', PAPER) == {}
        assert dbg(kb)['incoming'] is True
        if interruption == 'restart':
            kb.power_cycle().boot()
            assert dbg(kb)['incoming'] is False                       # boot removed the staging
        hello(kb, WORK)
        [f] = actives(kb)
        assert f['payload'] == {'host_id': WORK, 'rev': REV_OLD, 'source': 'cache'}   # the previous profile
        assert dbg(kb)['incoming'] is False
        assert err(kb, COMMIT, {'rev': REV_NEW, 'manifest': {'theme.cbor': sha(PAPER)}}) == (2, 'rev')
        tree = fat_tree(img)
        assert card_has(tree, WORK, {'theme.cbor': GRAPHITE}) and no_temporaries(tree)
    assert_healthy(kb)


def test_forget_removes_the_files_and_neutralises_the_active_one(card):
    kb, img = card()
    hello(kb, WORK)
    actives(kb)
    assert rq(kb, FORGET, {'host_id': STUDIO}) == {}                 # another profile: nothing activates
    assert actives(kb) == [] and is_active(kb, WORK, REV_OLD, 'cache')
    assert hdir(STUDIO).lower() not in fat_tree(img)
    assert err(kb, FORGET, {'host_id': STUDIO}) == (4, 'not cached')
    assert rq(kb, FORGET, {'host_id': WORK}) == {}                   # the active one: neutral
    [f] = actives(kb)
    is_vector(f, 'profile_active_neutral', seq_aside=True)
    assert is_active(kb, None)
    tree = fat_tree(img)
    assert not [p for p in tree if p.startswith('/hosts/')]
    assert rq(kb, STATE) == {'host_id': WORK, 'rev': None}
    assert rq(kb, LIST) == {'profiles': [], 'more': False}
    d = dbg(kb)
    assert d['cached'] == 0 and d['store_changes'] == 2
    check_sections(d)
    assert_healthy(kb)


def test_profile_stays_active_after_the_link_is_lost(card):
    kb, img = card()
    hello(kb, WORK)
    actives(kb)
    before = dbg(kb)
    kb.run_ms(20_000)                                                 # no frame for 20 s: the link is lost
    kb.link_poll()
    assert not [f for f in kb.link_rx if f['chan'] == CHAN]           # nothing was announced
    after = dbg(kb)                                                   # (this GET is the first frame since)
    assert after['active'] == before['active'] and after['active']['host_id'] == WORK
    assert after['activations'] == before['activations']
    assert_healthy(kb)


def test_list_order_and_cut_to_the_frame(card):
    files = {}
    for i in range(16):
        host = bytes([0x50] * 15 + [i])
        name = f'Computer {i:02d} ' + '.' * 36                        # 48 bytes
        files.update(profile_files(host, bytes([i] * 8), name, {'theme.cbor': PAPER, 'deck.cbor': b'd' * i},
                                   0 if i == 15 else 1794400000 + (i // 2) * 60))
    kb, img = card(files)
    hello(kb, max_frame=4096)                                          # no host id: nothing is activated
    full = rq(kb, LIST)
    assert not full['more'] and len(full['profiles']) == 16
    order = [(p['last_used'], p['host_id']) for p in full['profiles']]
    assert order == sorted(order, key=lambda t: (-t[0], t[1]))         # most recent first, ties by host id
    assert full['profiles'][-1]['last_used'] == 0
    assert all(p['bytes'] == len(PAPER) + p['host_id'][15] for p in full['profiles'])
    assert all(len(p['name'].encode()) == 48 for p in full['profiles'])
    hello(kb, max_frame=1024)
    f = kb.link_call(CHAN, LIST, timeout_ms=10_000)
    cut = f['payload']
    assert len(f['raw']) <= 1024 - 9 and cut['more'] is True
    assert 0 < len(cut['profiles']) < 16 and cut['profiles'] == full['profiles'][:len(cut['profiles'])]
    one_more = cbor2.dumps({'profiles': full['profiles'][:len(cut['profiles']) + 1], 'more': True}, canonical=True)
    assert len(one_more) > 1024 - 9
    # a 17th computer's BEGIN evicts the least recently used one
    newcomer = bytes([0x60] * 16)
    hello(kb, newcomer)
    assert rq(kb, BEGIN, {'rev': REV_NEW, 'name': 'Newcomer'}) == {}
    lru = full['profiles'][-1]['host_id']
    assert hdir(lru).lower() not in fat_tree(img)
    assert dbg(kb)['cached'] == 15
    assert_healthy(kb)
