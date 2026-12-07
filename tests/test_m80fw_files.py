"""files (channel 2) on the custom firmware in the emulator: the real m80fw binary with an SD card image built for
this module (tools/mksdcard.py, in a temp dir, deleted afterwards; build/sdcard.img is never touched), driven over
the emulated host link.

Every result is checked through the protocol and, where the card changes, by reading the FAT image back on the host
(pyfatfs, on a copy: the emulator keeps the image open). One machine for the module; tests run in file order and
leave the card as the next one expects. The SD-full / SD-absent cards and the multi-megabyte transfer are in
test_m80fw_files_media.py."""
import calendar, hashlib, os, random, shutil, subprocess, sys, time
import pytest
from m80fw_util import ROOT, requires_fw, Mass80, FW, hello, hold_lit, assert_healthy, LinkError, m80link, FILES, CONTROL

pytestmark = requires_fw

STAT, LIST, WRITE_BEGIN, WRITE_CHUNK, WRITE_END, READ, DELETE, MKDIR = range(1, 9)
RENAME = 9                                  # docs/contracts/gaps1 "Row 24": test_m80fw_files_rename.py
TIME_SET, INFO, PING = 3, 4, 2
T0_MS = calendar.timegm((2026, 11, 12, 9, 41, 6)) * 1000      # even second: FAT stores 2 s steps
LIST_PAGE = 64

# ------------------------------------------------------------------------------------------------ helpers (shared)

def make_sd(dirpath, files=None, size_mb=40):
    """An SD image made by tools/mksdcard.py from {path: bytes, or None for a directory}."""
    src = os.path.join(dirpath, 'src')
    os.makedirs(src)
    for p, data in (files or {}).items():
        full = os.path.join(src, *p.strip('/').split('/'))
        if data is None:
            os.makedirs(full, exist_ok=True)
        else:
            os.makedirs(os.path.dirname(full), exist_ok=True)
            with open(full, 'wb') as f: f.write(data)
    img = os.path.join(dirpath, 'sd.img')
    subprocess.run([sys.executable, '-W', 'ignore', os.path.join(ROOT, 'tools', 'mksdcard.py'), src, img, str(size_mb)],
                   check=True, capture_output=True)
    return img

def discard_sd(kb, img):
    """Delete a card made by make_sd, with its source tree, once its machine (None if it never booted) is done with
    it: the images are tens of MB and pytest keeps its last three temp roots."""
    if kb is not None and kb.m.sdcard is not None:
        kb.m.sdcard.f.close()
    shutil.rmtree(os.path.dirname(img), ignore_errors=True)

class FatTree:
    """The card as pyfatfs sees it: path -> None (directory) or (bytes, or size if not read, mtime). Lookups are
    case-insensitive like FAT itself (pyfatfs ignores the NT lower-case flags with which FatFs stores short
    lower-case names such as "lower.txt", so it shows those upper-case); .names are the paths as pyfatfs lists them."""
    def __init__(self):
        self.d, self.names = {}, []
    def add(self, path, v):
        self.d[path.lower()] = v
        self.names.append(path)
    def __getitem__(self, path): return self.d[path.lower()]
    def __contains__(self, path): return path.lower() in self.d
    def __iter__(self): return iter(self.d)          # lower-case paths
    def stored_name(self, path):
        """The last component of path as stored on the card."""
        return next(n for n in self.names if n.lower() == path.lower()).rsplit('/', 1)[1]

def fat_mtime(info):
    """The FAT timestamp as the firmware reports it while its TZ is UTC: the stored fields taken as UTC (pyfatfs takes
    them as the computer's local time)."""
    return calendar.timegm(time.localtime(info.raw['details']['modified']))

def fat_tree(img, read=True):
    """The image read back with pyfatfs, read-only (the emulator writes every block through to the file as the
    firmware writes it, and FatFs has flushed its own caches once a request has been answered)."""
    import warnings
    warnings.simplefilter('ignore')
    from pyfatfs.PyFatFS import PyFatFS
    out = FatTree()
    with PyFatFS(img, read_only=True) as fs:
        for path, info in fs.walk.info(namespaces=['details']):
            if info.is_dir:
                out.add(path, None)
            else:
                out.add(path, (fs.readbytes(path) if read else info.size, fat_mtime(info)))
    return out

def rq(kb, method, payload=None, timeout_ms=10_000, **kw):
    return kb.link_request(FILES, method, payload, timeout_ms=timeout_ms, **kw)

def err(kb, method, payload=None, raw_payload=None, timeout_ms=10_000):
    """The ERR a request must produce: (code, msg, payload)."""
    with pytest.raises(LinkError) as e:
        kb.link_request(FILES, method, payload, raw_payload=raw_payload, timeout_ms=timeout_ms)
    return e.value.code, e.value.msg, e.value.frame['payload']

def begin(kb, path, data, sha=None):
    return rq(kb, WRITE_BEGIN, {'path': path, 'size': len(data), 'sha256': sha or hashlib.sha256(data).digest()})

def send_chunks(kb, b, data, start=0, stop=None):
    off, stop = start, len(data) if stop is None else stop
    while off < stop:
        piece = data[off:min(off + b['chunk'], stop)]
        r = rq(kb, WRITE_CHUNK, {'xfer': b['xfer'], 'off': off, 'data': piece})
        assert r == {'next': off + len(piece)}
        off = r['next']
    return off

def upload(kb, path, data, sha=None):
    b = begin(kb, path, data, sha)
    send_chunks(kb, b, data)
    return rq(kb, WRITE_END, {'xfer': b['xfer']})

def read_all(kb, path, step=1 << 20):
    out, off = bytearray(), 0
    while True:
        r = rq(kb, READ, {'path': path, 'off': off, 'len': step})
        out += r['data']
        off += len(r['data'])
        if r['eof']: return bytes(out)
        assert r['data'], 'READ returned nothing before eof'

def list_all(kb, path):
    """Every page of a LIST: (entries, pages)."""
    entries, pages, after = [], [], None
    while True:
        r = rq(kb, LIST, {'path': path} if after is None else {'path': path, 'after': after})
        pages.append(r)
        entries += r['entries']
        if not r['more']: return entries, pages
        assert r['entries']
        after = r['entries'][-1]['name']

def xfer_state(kb):
    return kb.link_get('dbg.files')['xfer']

def no_upload_leftovers(tree):
    """Nothing staged left on the card (the staging directory is removed when no upload needs it)."""
    return not any(p == '/m80tmp' or p.startswith('/m80tmp/') for p in tree)

# ------------------------------------------------------------------------------------------------ the card

MANY = {f'/many/entry {i:03d} – ok.bin': bytes([i % 251]) * i for i in range(0, 120)}
MANY.update({f'/many/ITEM{i:03d}.DAT': b'x' * (i + 1) for i in range(15)})     # plain 8.3 names (no LFN entry)
INITIAL = {
    '/hello.txt': b'hello from the computer\n',
    '/docs/readme.md': b'# readme\n' * 50,
    '/docs/café €/notes.txt': b'unicode directory name written by the computer',
    '/tree/a/b/c/deep.bin': os.urandom(3000),
    '/tree/a/b/one.txt': b'1', '/tree/a/two.txt': b'22', '/tree/top.txt': b'333',
    '/tree/a/b/c/d/e/f/g': None, '/empty': None,
    **MANY,
}

@pytest.fixture(scope='module')
def card(tmp_path_factory):
    img = make_sd(str(tmp_path_factory.mktemp('files-sd')), INITIAL)
    kb = None
    try:
        kb = Mass80(FW, sdcard=img).boot()
        caps = hello(kb)['caps']
        hold_lit(kb)          # this machine lives for minutes of virtual time: no dimming, sleep or pixel shift midway
        assert kb.link_request(CONTROL, TIME_SET, {'unix_ms': T0_MS, 'tz_min': 0}) == {}
        yield kb, img, caps
    finally:
        discard_sd(kb, img)

# ------------------------------------------------------------------------------------------------ tests

def test_channel_replaces_stub_and_advertises_files(card):
    kb, img, caps = card
    line = next(l for l in kb.lines if 'channels registered:' in l)
    assert 'files' in line and 'files (stub)' not in line
    # caps are a set (their order is the link order of the registrations); other features add their own
    assert 'files' in caps and len(caps) == len(set(caps)), caps
    assert any('SD card is FatFs drive 0:' in l for l in kb.lines)
    st = kb.link_get('dbg.files')
    assert st['xfer'] is None and st['busy'] == 0
    assert err(kb, 0x7FFF, {'path': '/'})[:2] == (1, 'unknown method')
    assert_healthy(kb)

def test_stat_list_read_what_the_computer_wrote(card):
    kb, img, _ = card
    tree = fat_tree(img)
    assert rq(kb, STAT, {'path': '/'}) == {'size': 0, 'dir': True, 'mtime': 0}
    st = rq(kb, STAT, {'path': '/hello.txt'})
    assert st['size'] == len(INITIAL['/hello.txt']) and st['dir'] is False
    assert st['mtime'] == tree['/hello.txt'][1]
    assert rq(kb, STAT, {'path': '/HELLO.TXT'})['size'] == st['size']   # FAT names are case-insensitive
    assert rq(kb, STAT, {'path': '/docs'})['dir'] is True
    entries, _ = list_all(kb, '/')
    assert sorted(e['name'] for e in entries) == ['docs', 'empty', 'hello.txt', 'many', 'tree']
    assert [e['name'] for e in entries] == sorted(e['name'] for e in entries)
    hello_ent = next(e for e in entries if e['name'] == 'hello.txt')
    assert hello_ent == {'name': 'hello.txt', 'size': st['size'], 'dir': False, 'mtime': st['mtime']}
    assert next(e for e in entries if e['name'] == 'docs')['dir'] is True
    assert [e['name'] for e in list_all(kb, '/docs')[0]] == ['café €', 'readme.md']
    assert read_all(kb, '/docs/café €/notes.txt') == INITIAL['/docs/café €/notes.txt']
    assert read_all(kb, '/docs/readme.md', step=100) == INITIAL['/docs/readme.md']
    assert read_all(kb, '/tree/a/b/c/deep.bin') == INITIAL['/tree/a/b/c/deep.bin']

def test_round_trip_is_byte_identical(card):
    kb, img, _ = card
    assert rq(kb, MKDIR, {'path': '/rt'}) == {}
    rnd = random.Random(2)
    sizes = [0, 1, 511, 512, 513, 3583, 3584, 3585, 7168, 20000, 65537]
    blobs = {f'/rt/size-{n}.bin': bytes(rnd.getrandbits(8) for _ in range(n)) for n in sizes}
    for path, data in blobs.items():
        assert upload(kb, path, data) == {}
        assert rq(kb, STAT, {'path': path})['size'] == len(data)
        assert read_all(kb, path) == data
        assert read_all(kb, path, step=1000) == data
    assert xfer_state(kb) is None
    tree = fat_tree(img)
    for path, data in blobs.items():
        content, mtime = tree[path]
        assert content == data, path
        assert T0_MS // 1000 - 2 <= mtime <= T0_MS // 1000 + 600      # stamped with the host's time
    assert no_upload_leftovers(tree)
    listed = {e['name']: e for e in list_all(kb, '/rt')[0]}
    assert {n: e['size'] for n, e in listed.items()} == {p[4:]: len(d) for p, d in blobs.items()}

def test_names_reach_the_card_unchanged(card):
    kb, img, _ = card
    names = ['/rt/Ünïcödé ✓.txt', '/rt/' + 'L' * 200 + '.txt', '/rt/Mixed.Case.Name.tar.gz',
             '/rt/ leading space', '/rt/lower.txt', '/rt/UPPER.TXT', '/rt/a+b,c;d=e[f]', '/rt/\U0001F600.png',
             '/rt/.dotfile']
    for i, p in enumerate(names):
        assert upload(kb, p, p.encode() * (i + 1)) == {}
    listed = {e['name'] for e in list_all(kb, '/rt')[0]}
    tree = fat_tree(img)
    for i, p in enumerate(names):
        assert p[4:] in listed, p                                     # exactly as sent
        assert tree[p][0] == p.encode() * (i + 1), p
        if p != '/rt/lower.txt': assert tree.stored_name(p) == p.rsplit('/', 1)[1], p   # the computer sees it too
    # replacing an existing file (also through another spelling of the same FAT name)
    assert upload(kb, '/rt/lower.txt', b'v2') == {}
    assert upload(kb, '/RT/LOWER.TXT', b'version three') == {}
    assert read_all(kb, '/rt/lower.txt') == b'version three'
    assert fat_tree(img)['/rt/lower.txt'][0] == b'version three'

def test_mkdir_creates_parents(card):
    kb, img, _ = card
    assert rq(kb, MKDIR, {'path': '/m/a/b/c'}) == {}
    assert rq(kb, MKDIR, {'path': '/m/a/b/c'}) == {}                  # exists: fine
    assert rq(kb, MKDIR, {'path': '/M/A'}) == {}
    assert rq(kb, MKDIR, {'path': '/'}) == {}
    assert err(kb, MKDIR, {'path': '/hello.txt'})[0] == 2
    assert err(kb, MKDIR, {'path': '/hello.txt/x'})[0] == 2
    tree = fat_tree(img, read=False)
    assert tree['/m'] is None and tree['/m/a'] is None and tree['/m/a/b'] is None and tree['/m/a/b/c'] is None
    assert upload(kb, '/m/a/b/c/f.txt', b'deep') == {}
    assert fat_tree(img)['/m/a/b/c/f.txt'][0] == b'deep'

def test_hash_mismatch_leaves_nothing(card):
    kb, img, _ = card
    data = os.urandom(9000)
    bad = bytearray(hashlib.sha256(data).digest()); bad[5] ^= 1
    b = begin(kb, '/mismatch.bin', data, bytes(bad))
    send_chunks(kb, b, data)
    assert err(kb, WRITE_END, {'xfer': b['xfer']})[:2] == (7, 'hash mismatch')
    assert err(kb, STAT, {'path': '/mismatch.bin'})[0] == 4
    old = read_all(kb, '/hello.txt')                                  # a failed replace keeps the old file
    b = begin(kb, '/hello.txt', data, bytes(bad))
    send_chunks(kb, b, data)
    assert err(kb, WRITE_END, {'xfer': b['xfer']})[0] == 7
    assert read_all(kb, '/hello.txt') == old
    tree = fat_tree(img)
    assert '/mismatch.bin' not in tree and tree['/hello.txt'][0] == old and no_upload_leftovers(tree)
    assert xfer_state(kb) is None

def test_cancel_by_early_write_end(card):
    kb, img, _ = card
    data = os.urandom(12000)
    b = begin(kb, '/cancelled.bin', data)
    send_chunks(kb, b, data, stop=5000)
    assert err(kb, WRITE_END, {'xfer': b['xfer']})[:2] == (7, 'hash mismatch')
    assert err(kb, WRITE_CHUNK, {'xfer': b['xfer'], 'off': 5000, 'data': b''})[0] == 4
    tree = fat_tree(img, read=False)
    assert '/cancelled.bin' not in tree and no_upload_leftovers(tree)

def test_wrong_offset_recovery_and_resume_probe(card):
    kb, img, _ = card
    data = os.urandom(20000)
    b = begin(kb, '/resume.bin', data)
    x, c = b['xfer'], b['chunk']
    assert c == 3584
    send_chunks(kb, b, data, stop=c)
    code, msg, p = err(kb, WRITE_CHUNK, {'xfer': x, 'off': 0, 'data': data[:c]})      # stale: a lost reply
    assert code == 2 and p['next'] == c and 'off' in msg
    code, _, p = err(kb, WRITE_CHUNK, {'xfer': x, 'off': 2 * c, 'data': data[2 * c:3 * c]})   # a gap
    assert code == 2 and p['next'] == c
    assert rq(kb, WRITE_CHUNK, {'xfer': x, 'off': c, 'data': b''}) == {'next': c}  # probe: still there, at c
    code, _, p = err(kb, WRITE_CHUNK, {'xfer': x, 'off': 100, 'data': b''})        # probe at a wrong offset
    assert code == 2 and p['next'] == c
    code, _, p = err(kb, WRITE_CHUNK, {'xfer': x + 1, 'off': c, 'data': b''})      # unknown transfer
    assert code == 4 and 'next' not in p
    code, _, p = err(kb, WRITE_CHUNK, {'xfer': x, 'off': c, 'data': data[c:2 * c + 1]})   # more than chunk
    assert code == 2 and 'next' not in p
    send_chunks(kb, b, data, start=c)                                  # resume from next
    assert rq(kb, WRITE_END, {'xfer': x}) == {}
    assert read_all(kb, '/resume.bin') == data
    assert fat_tree(img)['/resume.bin'][0] == data

def test_retried_request_is_not_applied_twice(card):
    kb, img, _ = card
    data = os.urandom(7000)
    b = begin(kb, '/retry.bin', data)
    st0 = kb.link_get('dbg.files')
    seq = kb.next_seq()
    payload = {'xfer': b['xfer'], 'off': 0, 'data': data[:3584]}
    first = kb.link_call(FILES, WRITE_CHUNK, payload, seq=seq, timeout_ms=10_000)
    again = kb.link_call(FILES, WRITE_CHUNK, payload, seq=seq, timeout_ms=10_000)   # host timed out and retried
    assert first['kind'] == again['kind'] == m80link.RSP and first['raw'] == again['raw']
    assert kb.link_get('dbg.files')['replayed'] == st0['replayed'] + 1
    assert xfer_state(kb)['written'] == 3584
    # a retry arriving while the request is still queued or running is not run twice either
    seq = kb.next_seq()
    frame = m80link.encode(FILES, m80link.REQ, seq, WRITE_CHUNK, {'xfer': b['xfer'], 'off': 3584, 'data': data[3584:]})
    kb.link_poll(); kb.link_rx.clear()
    kb.link_send(frame + frame)
    kb.run_ms(1500)
    kb.link_poll()
    replies = [f for f in kb.link_rx if f['chan'] == FILES and f['seq'] == seq]
    kb.link_rx.clear()
    assert 1 <= len(replies) <= 2 and all(f['raw'] == replies[0]['raw'] for f in replies)
    assert replies[0]['payload'] == {'next': 7000}
    st1 = kb.link_get('dbg.files')
    assert (st1['retries_waiting'] - st0['retries_waiting']) + (st1['replayed'] - st0['replayed'] - 1) == 1
    assert rq(kb, WRITE_END, {'xfer': b['xfer']}) == {}
    assert read_all(kb, '/retry.bin') == data

def test_one_upload_at_a_time(card):
    kb, img, _ = card
    a, other = os.urandom(5000), os.urandom(10)
    b = begin(kb, '/busy-a.bin', a)
    for _ in range(3):                                   # reliably busy, also for the same path
        assert err(kb, WRITE_BEGIN, {'path': '/busy-b.bin', 'size': 10, 'sha256': hashlib.sha256(other).digest()})[0] == 3
        assert err(kb, WRITE_BEGIN, {'path': '/busy-a.bin', 'size': 5000, 'sha256': hashlib.sha256(a).digest()})[0] == 3
    assert kb.link_get('dbg.files')['xfer']['id'] == b['xfer']
    send_chunks(kb, b, a)
    assert rq(kb, WRITE_END, {'xfer': b['xfer']}) == {}
    assert upload(kb, '/busy-b.bin', other) == {}         # free again
    tree = fat_tree(img)
    assert tree['/busy-a.bin'][0] == a and tree['/busy-b.bin'][0] == other

def test_interrupted_upload_discarded_on_hello(card):
    kb, img, _ = card
    data = os.urandom(10000)
    b = begin(kb, '/interrupted.bin', data)
    send_chunks(kb, b, data, stop=7168)
    assert xfer_state(kb) == {'id': b['xfer'], 'written': 7168, 'size': 10000}
    hello(kb)                                            # a new host session
    assert err(kb, STAT, {'path': '/interrupted.bin'})[0] == 4
    assert xfer_state(kb) is None
    assert err(kb, WRITE_CHUNK, {'xfer': b['xfer'], 'off': 7168, 'data': data[7168:]})[0] == 4
    assert err(kb, WRITE_END, {'xfer': b['xfer']})[0] == 4
    tree = fat_tree(img, read=False)
    assert '/interrupted.bin' not in tree and no_upload_leftovers(tree)
    assert any('discarded (new host session)' in l for l in kb.lines)
    kb.link_request(CONTROL, TIME_SET, {'unix_ms': T0_MS + int(kb.ms), 'tz_min': 0})

def test_interrupted_upload_discarded_after_60_s_idle(card):
    kb, img, _ = card
    data = os.urandom(10000)
    b = begin(kb, '/idle.bin', data)
    send_chunks(kb, b, data, stop=3584)
    kb.run_ms(30_000)
    assert rq(kb, WRITE_CHUNK, {'xfer': b['xfer'], 'off': 3584, 'data': b''}) == {'next': 3584}   # activity
    kb.run_ms(58_000)
    assert xfer_state(kb) is not None                    # 58 s after the last chunk: kept
    kb.run_ms(3_000)
    assert xfer_state(kb) is None                        # > 60 s: discarded
    assert err(kb, WRITE_CHUNK, {'xfer': b['xfer'], 'off': 3584, 'data': data[3584:7168]})[0] == 4
    assert err(kb, STAT, {'path': '/idle.bin'})[0] == 4
    tree = fat_tree(img, read=False)
    assert '/idle.bin' not in tree and no_upload_leftovers(tree)
    assert upload(kb, '/idle.bin', data) == {}           # nothing blocks a new upload

def test_list_paging_over_100_entries(card):
    kb, img, _ = card
    assert rq(kb, MKDIR, {'path': '/many/zz made by the device'}) == {}
    assert upload(kb, '/many/aa uploaded.txt', b'up') == {}
    tree = fat_tree(img, read=False)
    want = {p[len('/many/'):]: tree[p] for p in tree.names if p.startswith('/many/') and p.count('/') == 2}
    assert len(want) == len(MANY) + 2 > 100
    entries, pages = list_all(kb, '/many')
    names = [e['name'] for e in entries]
    assert names == sorted(want, key=lambda n: n.encode())           # every entry once, bytewise order
    assert len(pages) == -(-len(want) // LIST_PAGE) and all(len(p['entries']) <= LIST_PAGE for p in pages)
    assert all(p['more'] for p in pages[:-1]) and not pages[-1]['more']
    for e in entries:
        v = want[e['name']]
        if v is None:
            assert e['dir'] is True and e['size'] == 0
        else:
            assert e['dir'] is False and e['size'] == v[0] and e['mtime'] == v[1]
    # a name between existing ones continues right after it
    r = rq(kb, LIST, {'path': '/many', 'after': names[70] + ' '})
    assert r['entries'][0]['name'] == names[71]
    # a small negotiated frame: smaller pages, the same entries
    hello(kb, max_frame=256)
    kb.link_poll(); kb.link_rx.clear()
    small, small_pages = list_all(kb, '/many')
    assert [e['name'] for e in small] == names and len(small_pages) > len(pages)
    hello(kb)
    kb.link_request(CONTROL, TIME_SET, {'unix_ms': T0_MS + int(kb.ms), 'tz_min': 0})

def test_link_answers_while_the_card_is_busy(card):
    """SD work runs on the files worker: a PING sent right after a slow recursive DELETE is answered first."""
    kb, img, _ = card
    kb.link_poll(); kb.link_rx.clear()
    s_del, s_ping = kb.next_seq(), kb.next_seq()
    kb.link_send(m80link.encode(FILES, m80link.REQ, s_del, DELETE, {'path': '/many', 'recursive': True}) +
                 m80link.encode(CONTROL, m80link.REQ, s_ping, PING, 'still here'))
    order = []
    for _ in range(4000):
        kb.run_ms(5)
        for f in kb.link_poll():
            if f['seq'] in (s_del, s_ping) and f['kind'] in (m80link.RSP, m80link.ERR): order.append(f)
        if len(order) == 2: break
    kb.link_rx.clear()
    assert [f['seq'] for f in order] == [s_ping, s_del], 'PING waited for the SD card'
    assert order[1]['kind'] == m80link.RSP and order[1]['payload'] == {}
    tree = fat_tree(img, read=False)
    assert not any(p == '/many' or p.startswith('/many/') for p in tree)

PATH_RULES = [
    ('rel/x', 'start with'), ('', 'start with'), ('/a/../b', '..'), ('/..', '..'), ('/a//b', 'component'),
    ('/a/', 'component'), ('/./a', 'component'), ('/a\x00b', 'control'), ('/a\tb', 'control'),
    ('/a\x7fb', 'control'), ('/a\u0085b', 'control'), ('/a\\b', 'FAT'), ('/a:b', 'FAT'), ('/a*b', 'FAT'),
    ('/a?b', 'FAT'), ('/a<b', 'FAT'), ('/a>b', 'FAT'), ('/a|b', 'FAT'), ('/a"b', 'FAT'), ('/a.', 'drop'),
    ('/a ', 'drop'), ('/dir./x', 'drop'), ('/' + 'x' * 255, 'longer'),
]

@pytest.mark.parametrize('path,why', PATH_RULES)
def test_path_rules(card, path, why):
    kb, img, _ = card
    sha = hashlib.sha256(b'').digest()
    for method, extra in ((STAT, {}), (LIST, {}), (READ, {'off': 0, 'len': 1}), (DELETE, {}), (MKDIR, {}),
                          (WRITE_BEGIN, {'size': 0, 'sha256': sha})):
        code, msg, _ = err(kb, method, {'path': path, **extra})
        assert code == 2 and why in msg and 'path' in msg, (method, msg)

def test_path_rules_utf8_reserved_and_limits(card):
    kb, img, _ = card
    for bad in (b'/a\xff', b'/a\xc3', b'/\xc0\xaf', b'/\xed\xa0\x80', b'/\xf4\x90\x80\x80'):   # malformed UTF-8
        raw = b'\xa1\x64path' + bytes([0x60 + len(bad)]) + bad
        code, msg, _ = err(kb, MKDIR, raw_payload=raw)
        assert code == 2 and 'UTF-8' in msg
    for p in ('/m80tmp', '/M80TMP', '/m80tmp/xfer1.part'):
        assert err(kb, STAT, {'path': p})[0] == 5
        assert err(kb, MKDIR, {'path': p})[0] == 5
        assert err(kb, DELETE, {'path': p, 'recursive': True})[0] == 5
    assert err(kb, WRITE_BEGIN, {'path': '/', 'size': 0, 'sha256': bytes(32)})[0] == 2
    assert err(kb, READ, {'path': '/', 'off': 0, 'len': 1})[0] == 2
    assert err(kb, DELETE, {'path': '/', 'recursive': True})[0] == 5
    assert err(kb, WRITE_BEGIN, {'path': '/x', 'size': 1, 'sha256': bytes(31)})[0] == 2
    assert err(kb, STAT, {'nopath': '/'})[0] == 2
    assert err(kb, STAT, [1, 2])[0] == 2
    longest = '/' + 'n' * 254                            # 255 bytes: the limit
    assert rq(kb, MKDIR, {'path': longest}) == {}
    assert rq(kb, STAT, {'path': longest})['dir'] is True
    tree = fat_tree(img, read=False)
    assert longest in tree
    # nothing was created under a mangled name
    assert not any(p in tree for p in ('/a', '/dir', '/ab', '/a b'))

def test_path_rules_contract_table(card):
    """docs/contracts/files/fixtures/paths.json (the table m80-proto's validate_path and the C host tests check) is
    what the real firmware does: accepted paths reach the filesystem (found or ERR 4), refused ones are ERR 2, the
    staging directory ERR 5."""
    import json
    kb, img, _ = card
    with open(os.path.join(ROOT, 'docs', 'contracts', 'files', 'fixtures', 'paths.json'), encoding='utf-8') as f:
        cases = json.load(f)['cases']
    for c in cases:
        b = bytes.fromhex(c['path_hex']) if 'path_hex' in c else c['path'].encode()
        head = bytes([0x60 + len(b)]) if len(b) < 24 else bytes([0x78, len(b)]) if len(b) < 256 else bytes([0x79]) + len(b).to_bytes(2, 'big')
        raw = b'\xa1\x64path' + head + b           # {"path": text}, raw so that non-UTF-8 bytes can be sent too
        try:
            kb.link_request(FILES, STAT, raw_payload=raw, timeout_ms=10_000)
            code = 0
        except LinkError as e:
            code = e.code
        want = (0, 4) if c['ok'] else (5,) if c['rule'] == 'reserved' else (2,)
        assert code in want, (c, code)

def test_read_edges(card):
    kb, img, _ = card
    data = read_all(kb, '/rt/size-20000.bin')
    r = rq(kb, READ, {'path': '/rt/size-20000.bin', 'off': 19990, 'len': 100})
    assert r == {'data': data[19990:], 'eof': True}
    assert rq(kb, READ, {'path': '/rt/size-20000.bin', 'off': 50000, 'len': 100}) == {'data': b'', 'eof': True}
    assert rq(kb, READ, {'path': '/rt/size-20000.bin', 'off': 5, 'len': 0}) == {'data': b'', 'eof': False}
    r = rq(kb, READ, {'path': '/rt/size-20000.bin', 'off': 0, 'len': 1 << 30})
    assert len(r['data']) == 4096 - 9 - 14 and r['data'] == data[:len(r['data'])]   # one frame's worth
    assert err(kb, READ, {'path': '/rt', 'off': 0, 'len': 1})[0] == 2
    assert err(kb, READ, {'path': '/rt/nope', 'off': 0, 'len': 1})[0] == 4
    assert err(kb, READ, {'path': '/rt/size-1.bin', 'off': 0})[0] == 2
    hello(kb, max_frame=256)
    assert read_all(kb, '/rt/size-20000.bin') == data       # replies sized to the negotiated frame
    r = rq(kb, READ, {'path': '/rt/size-20000.bin', 'off': 0, 'len': 1000})
    assert 0 < len(r['data']) <= 256 - 9 - 14
    hello(kb)
    kb.link_request(CONTROL, TIME_SET, {'unix_ms': T0_MS + int(kb.ms), 'tz_min': 0})

def test_delete(card):
    kb, img, _ = card
    code, msg, _ = err(kb, DELETE, {'path': '/tree'})
    assert code == 5 and 'not empty' in msg
    assert err(kb, DELETE, {'path': '/tree', 'recursive': False})[0] == 5
    assert rq(kb, DELETE, {'path': '/tree', 'recursive': True}) == {}
    assert err(kb, STAT, {'path': '/tree'})[0] == 4
    assert rq(kb, DELETE, {'path': '/empty'}) == {}
    assert rq(kb, DELETE, {'path': '/docs/readme.md'}) == {}
    assert err(kb, DELETE, {'path': '/docs/readme.md'})[0] == 4
    assert err(kb, DELETE, {'path': '/nope/x'})[0] == 4
    assert rq(kb, DELETE, {'path': '/rt/lower.txt', 'recursive': True}) == {}    # recursive on a file: fine
    tree = fat_tree(img, read=False)
    assert not any(p.startswith('/tree') for p in tree)
    assert '/empty' not in tree and '/docs/readme.md' not in tree and '/rt/lower.txt' not in tree
    assert '/docs/café €/notes.txt' in tree and '/hello.txt' in tree
    assert [e['name'] for e in list_all(kb, '/')[0]] == sorted(
        ['docs', 'hello.txt', 'rt', 'm', 'resume.bin', 'retry.bin', 'busy-a.bin', 'busy-b.bin', 'idle.bin',
         'n' * 254], key=lambda n: n.encode())
    assert_healthy(kb)
