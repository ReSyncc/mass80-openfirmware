"""RENAME (channel 2, method 9; docs/contracts/gaps1/README.md "Row 24") on the custom firmware in the emulator, against
the real FatFs: the contract's case table (docs/contracts/gaps1/fixtures/files_rename_cases.json) and golden frames
(gaps1_files_rename_* in that directory's vectors.json), then what only a real FAT card shows -- timestamps kept, a
directory moved with everything in it (and still sound: the system's FAT checker finds nothing wrong), case changes
beyond ASCII, a short-name alias that must not move a directory into itself, a retried request answered once, an
upload left alone.

Results are checked through the protocol and by reading the FAT image back (pyfatfs: case-insensitive, as it ignores
FatFs's lower-case flags; exact names through LIST). One machine and card for the module, made by tools/mksdcard.py in
a temp dir and deleted afterwards (helpers: test_m80fw_files.py); every test lays out the card it needs first."""
import json, os, shutil, subprocess
import pytest
from m80fw_util import ROOT, requires_fw, Mass80, FW, hello, hold_lit, assert_healthy, LinkError, m80link, FILES, CONTROL
from test_m80fw_files import (STAT, WRITE_END, DELETE, MKDIR, RENAME, TIME_SET, T0_MS, make_sd, discard_sd, fat_tree,
                              rq, err, begin, send_chunks, upload, read_all, list_all, xfer_state, no_upload_leftovers)

pytestmark = requires_fw

FIXTURES = os.path.join(ROOT, 'docs', 'contracts', 'gaps1', 'fixtures')
with open(os.path.join(FIXTURES, 'files_rename_cases.json'), encoding='utf-8') as _f:
    TABLE = json.load(_f)
with open(os.path.join(FIXTURES, 'vectors.json'), encoding='utf-8') as _f:
    VECTORS = {v['name']: v for v in json.load(_f) if v['name'].startswith('gaps1_files_rename_')}

# ------------------------------------------------------------------------------------------------ helpers

def rename(kb, frm, to):
    return rq(kb, RENAME, {'from': frm, 'to': to})

def set_clock(kb, unix_ms):
    assert kb.link_request(CONTROL, TIME_SET, {'unix_ms': unix_ms, 'tz_min': 0}) == {}

def clear_card(kb):
    """Delete everything in the root (LIST hides the staging directory; the firmware removes it itself)."""
    for e in list_all(kb, '/')[0]:
        assert rq(kb, DELETE, {'path': '/' + e['name'], 'recursive': True}) == {}

def lay_out(kb, paths):
    """The card holds exactly `paths` (fixture notation: a trailing '/' is a directory, anything else an empty file),
    except the staging directory, which only an upload in progress makes (stage())."""
    clear_card(kb)
    for p in paths:
        if p.lower().rstrip('/') == '/m80tmp':
            continue
        assert (rq(kb, MKDIR, {'path': p[:-1]}) if p.endswith('/') else upload(kb, p, b'')) == {}, p

def stage(kb):
    """Begin an upload and leave it running: the firmware creates /m80tmp with the upload's part file in it."""
    return begin(kb, '/staged.bin', b'staged data')

def card_paths(img):
    """The card in fixture notation, lower-cased (pyfatfs's view), without the running upload's part file."""
    tree = fat_tree(img, read=False)
    return {p + '/' if tree[p] is None else p for p in tree if not (p.startswith('/m80tmp/') and p.endswith('.part'))}

def assert_names(kb, paths):
    """Every directory holds exactly these names, spelled exactly so (LIST: the firmware's view of the card)."""
    dirs = {}
    for p in paths:
        q = p.rstrip('/')
        if q.lower() == '/m80tmp':
            continue                                     # hidden from LIST
        parent, name = q.rsplit('/', 1)
        dirs.setdefault(parent or '/', set()).add(name)
        if p.endswith('/'):
            dirs.setdefault(q, set())
    for d, names in dirs.items():
        assert {e['name'] for e in list_all(kb, d)[0]} == names, d

def fsck(img):
    """The system's FAT checker, read-only, on the card (macOS fsck_msdos, dosfstools elsewhere): (ok, output), or
    None without one. It finds lost or cross-linked clusters and wrong '.'/'..' entries."""
    tool = shutil.which('fsck_msdos') or shutil.which('fsck.fat') or shutil.which('dosfsck')
    if not tool:
        return None
    r = subprocess.run([tool, '-n', img], capture_output=True, text=True, timeout=300)
    return r.returncode == 0, r.stdout + r.stderr

@pytest.fixture(scope='module')
def card(tmp_path_factory):
    img = make_sd(str(tmp_path_factory.mktemp('files-rename-sd')), {'/from the computer.txt': b'hello\n'})
    kb = None
    try:
        kb = Mass80(FW, sdcard=img).boot()
        hello(kb)
        hold_lit(kb)          # minutes of virtual time: no dimming, sleep or pixel shift midway
        set_clock(kb, T0_MS)
        yield kb, img
    finally:
        discard_sd(kb, img)

# ------------------------------------------------------------------------------------------------ tests

def test_rename_case_table(card):
    """Every case of files_rename_cases.json on the card it describes (`before`, its /m80tmp being an upload in
    progress), with the clock moved on before the rename: the answer, the card afterwards (`after`, names exact), the
    moved entry's timestamp unchanged, and the upload still there (RENAME neither waits for nor cancels it)."""
    kb, img = card
    assert len(TABLE['cases']) == 18
    for i, c in enumerate(TABLE['cases']):
        set_clock(kb, T0_MS + i * 7_200_000)
        lay_out(kb, TABLE['before'])
        set_clock(kb, T0_MS + i * 7_200_000 + 3_600_000)   # an hour later: anything re-stamped would show
        b = stage(kb)
        ok = c['result'] == 'ok'
        st = rq(kb, STAT, {'path': c['from']}) if ok else None
        try:
            got = rename(kb, c['from'], c['to'])
        except LinkError as e:
            got = {'code': e.code, 'msg': e.msg}
        if ok:
            assert got == {}, c['name']
        else:
            want = c['result']
            assert got.get('code') == want['code'], (c['name'], got)
            if 'msg' in want:
                assert got['msg'] == want['msg'], (c['name'], got)
            else:
                assert got['msg'].startswith(want['msg_prefix']) and len(got['msg']) > len(want['msg_prefix']), got
        assert (xfer_state(kb) or {}).get('id') == b['xfer'], c['name']
        assert card_paths(img) == {p.lower() for p in c['after']}, c['name']
        assert_names(kb, c['after'])
        if ok:
            assert rq(kb, STAT, {'path': c['to']}) == st, c['name']
        assert err(kb, WRITE_END, {'xfer': b['xfer']})[:2] == (7, 'hash mismatch')   # cancel it
    assert no_upload_leftovers(fat_tree(img, read=False))

def test_rename_golden_frames(card):
    """The REQ vector's payload, sent byte for byte, moves the file and is answered with the RSP vector's bytes; the
    ERR vectors are the firmware's answers to those requests, byte for byte."""
    kb, img = card
    lay_out(kb, TABLE['before'])
    req, rsp = VECTORS['gaps1_files_rename_req'], VECTORS['gaps1_files_rename_rsp']
    assert (req['chan'], req['kind'], req['method']) == (FILES, m80link.REQ, RENAME)
    f = kb.link_call(FILES, RENAME, raw_payload=bytes.fromhex(req['payload_hex']), timeout_ms=10_000)
    assert f['kind'] == m80link.RSP and f['raw'] == bytes.fromhex(rsp['payload_hex'])
    assert '/wallpapers/desk.jpg' in card_paths(img) and '/pictures/desk.jpg' not in card_paths(img)
    lay_out(kb, TABLE['before'])
    for name, frm, to in (('gaps1_files_rename_not_found_err', '/nope.txt', '/yes.txt'),
                          ('gaps1_files_rename_exists_err', '/notes.txt', '/pictures/desk.jpg'),
                          ('gaps1_files_rename_no_parent_err', '/notes.txt', '/archive/notes.txt'),
                          ('gaps1_files_rename_inside_err', '/pictures', '/pictures/old/pictures'),
                          ('gaps1_files_rename_root_err', '/', '/x'),
                          ('gaps1_files_rename_reserved_err', '/m80tmp', '/x')):
        f = kb.link_call(FILES, RENAME, {'from': frm, 'to': to}, timeout_ms=10_000)
        assert f['kind'] == m80link.ERR and f['raw'] == bytes.fromhex(VECTORS[name]['payload_hex']), (name, f)
    # gaps1_files_rename_old_err is what a firmware before RENAME answered: this one answers so above method 9
    f = kb.link_call(FILES, RENAME + 1, {'from': '/notes.txt', 'to': '/x'}, timeout_ms=10_000)
    assert f['kind'] == m80link.ERR and f['raw'] == bytes.fromhex(VECTORS['gaps1_files_rename_old_err']['payload_hex'])

def test_rename_moves_a_tree_and_keeps_timestamps(card):
    kb, img = card
    clear_card(kb)
    set_clock(kb, T0_MS)
    data = os.urandom(20000)
    assert rq(kb, MKDIR, {'path': '/photos/2026/nov'}) == {}
    assert upload(kb, '/photos/2026/nov/big.bin', data) == {}
    assert upload(kb, '/photos/top.txt', b'top') == {}
    assert rq(kb, MKDIR, {'path': '/archive'}) == {}
    inner = ('', '/2026', '/2026/nov', '/2026/nov/big.bin', '/top.txt')
    before = {p: rq(kb, STAT, {'path': '/photos' + p}) for p in inner}
    set_clock(kb, T0_MS + 86_400_000)                    # a day later
    assert rename(kb, '/photos', '/archive/Photos 2026') == {}
    assert {p: rq(kb, STAT, {'path': '/archive/Photos 2026' + p}) for p in inner} == before
    assert err(kb, STAT, {'path': '/photos'})[:2] == (4, 'not found')
    assert read_all(kb, '/archive/Photos 2026/2026/nov/big.bin') == data
    assert [e['name'] for e in list_all(kb, '/archive')[0]] == ['Photos 2026']
    tree = fat_tree(img)
    assert tree['/archive/photos 2026/2026/nov/big.bin'] == (data, before['/2026/nov/big.bin']['mtime'])
    assert tree['/archive/photos 2026/top.txt'][0] == b'top'
    assert tree.stored_name('/archive/photos 2026') == 'Photos 2026'
    assert not any(p.startswith('/photos') for p in tree)
    # the moved directory works where it is now (FatFs rewrote its '..'): written to, then moved out again
    assert upload(kb, '/archive/Photos 2026/2026/new.txt', b'new') == {}
    assert rename(kb, '/archive/Photos 2026/2026', '/2026') == {}
    assert [e['name'] for e in list_all(kb, '/2026')[0]] == ['new.txt', 'nov']
    assert read_all(kb, '/2026/nov/big.bin') == data
    assert rename(kb, '/2026/new.txt', '/archive/new.txt') == {}
    tree = fat_tree(img)
    assert tree['/2026/nov/big.bin'][0] == data and tree['/archive/new.txt'][0] == b'new'
    assert sorted(p for p in tree if p.startswith('/archive')) == ['/archive', '/archive/new.txt',
                                                                   '/archive/photos 2026', '/archive/photos 2026/top.txt']
    checked = fsck(img)
    if checked is not None:
        assert checked[0], checked[1]

def test_rename_changes_case_as_fat_compares_names(card):
    """A change of case only renames, also beyond ASCII (FatFs's ff_wtoupper decides what is the same name); the
    same comparison refuses an existing target and a `to` inside `from`."""
    kb, img = card
    clear_card(kb)
    assert upload(kb, '/Äpfel.txt', b'apples') == {}
    assert rename(kb, '/Äpfel.txt', '/äPFEL.TXT') == {}
    assert [e['name'] for e in list_all(kb, '/')[0]] == ['äPFEL.TXT']
    assert rq(kb, MKDIR, {'path': '/Über'}) == {}
    assert err(kb, RENAME, {'from': '/Über', 'to': '/über/x'})[:2] == (2, 'to: inside from')
    assert err(kb, RENAME, {'from': '/äPFEL.TXT', 'to': '/ÜBER'})[:2] == (2, 'to: already exists')
    assert rename(kb, '/Über', '/ÜBER') == {}
    assert rq(kb, MKDIR, {'path': '/файл'}) == {}
    assert rename(kb, '/файл', '/ФАЙЛ') == {}
    assert rq(kb, MKDIR, {'path': '/αβγ'}) == {}
    assert rename(kb, '/αβγ', '/ΑΒΓ') == {}
    assert rename(kb, '/äpfel.txt', '/ÜBER/Äpfel.txt') == {}   # and a plain move, spelled in another case
    assert sorted(e['name'] for e in list_all(kb, '/')[0]) == sorted(['ÜBER', 'ФАЙЛ', 'ΑΒΓ'])
    assert [e['name'] for e in list_all(kb, '/ÜBER')[0]] == ['Äpfel.txt']
    tree = fat_tree(img)
    assert tree['/über/äpfel.txt'][0] == b'apples'
    assert tree.stored_name('/über/äpfel.txt') == 'Äpfel.txt'
    assert sorted(p for p in tree if p.count('/') == 1) == sorted(['/über', '/файл', '/αβγ'])

def test_rename_short_name_alias_cannot_move_a_directory_into_itself(card):
    """FAT gives a long name a short alias ("WALLPA~1" for "wallpapers") that FatFs resolves too. A `to` that reaches
    `from` through it passes the check by name, yet f_rename() would cut the directory off the card; the FatFs backend
    refuses it by identity (files_fatfs.c rename_loops) with the same answer."""
    kb, img = card
    clear_card(kb)
    blob = os.urandom(1000)
    assert rq(kb, MKDIR, {'path': '/wallpapers/sub'}) == {}
    assert upload(kb, '/wallpapers/sub/w.bin', blob) == {}
    assert rq(kb, STAT, {'path': '/WALLPA~1'})['dir'] is True            # the alias FatFs gave it
    assert rq(kb, STAT, {'path': '/WALLPA~1/SUB/W.BIN'})['size'] == 1000
    for frm, to in (('/wallpapers', '/WALLPA~1/x'), ('/wallpapers', '/WALLPA~1/sub/x'),
                    ('/WALLPA~1', '/wallpapers/x'), ('/wallpapers/sub', '/WALLPA~1/sub/x')):
        assert err(kb, RENAME, {'from': frm, 'to': to})[:2] == (2, 'to: inside from'), (frm, to)
    # the alias of `from` names an entry that exists
    assert err(kb, RENAME, {'from': '/wallpapers', 'to': '/WALLPA~1'})[:2] == (2, 'to: already exists')
    tree = fat_tree(img)
    assert tree['/wallpapers/sub/w.bin'][0] == blob
    assert sorted(tree) == ['/wallpapers', '/wallpapers/sub', '/wallpapers/sub/w.bin']
    # moving it elsewhere through its alias is fine
    assert rq(kb, MKDIR, {'path': '/other'}) == {}
    assert rename(kb, '/WALLPA~1', '/other/wallpapers') == {}
    assert read_all(kb, '/other/wallpapers/sub/w.bin') == blob
    assert sorted(fat_tree(img, read=False)) == ['/other', '/other/wallpapers', '/other/wallpapers/sub',
                                                 '/other/wallpapers/sub/w.bin']
    checked = fsck(img)
    if checked is not None:
        assert checked[0], checked[1]

def test_retried_rename_is_answered_once(card):
    """A REQ retried with the same seq gets the first answer again instead of running a second time (which would
    answer "not found": the file has moved)."""
    kb, img = card
    clear_card(kb)
    assert upload(kb, '/a.txt', b'a') == {}
    st0 = kb.link_get('dbg.files')
    seq = kb.next_seq()
    first = kb.link_call(FILES, RENAME, {'from': '/a.txt', 'to': '/b.txt'}, seq=seq, timeout_ms=10_000)
    again = kb.link_call(FILES, RENAME, {'from': '/a.txt', 'to': '/b.txt'}, seq=seq, timeout_ms=10_000)
    assert first['kind'] == again['kind'] == m80link.RSP and first['raw'] == again['raw'] == b'\xa0'
    assert kb.link_get('dbg.files')['replayed'] == st0['replayed'] + 1
    assert err(kb, RENAME, {'from': '/a.txt', 'to': '/b.txt'})[:2] == (4, 'not found')   # a new request runs
    assert [e['name'] for e in list_all(kb, '/')[0]] == ['b.txt']

def test_rename_neither_waits_for_nor_cancels_an_upload(card):
    """RENAME during an upload is answered at once; the upload goes on, and when its directory has moved away its
    WRITE_END fails as for a parent that vanished, leaving nothing behind."""
    kb, img = card
    clear_card(kb)
    assert rq(kb, MKDIR, {'path': '/up'}) == {}
    data = os.urandom(10000)
    b = begin(kb, '/up/target.bin', data)
    send_chunks(kb, b, data, stop=3584)
    assert rename(kb, '/up', '/moved') == {}
    assert xfer_state(kb) == {'id': b['xfer'], 'written': 3584, 'size': len(data)}
    # its staged data stays out of reach: the staging directory and what is in it, as `from` or as `to`
    part = f"/m80tmp/xfer{b['xfer']}.part"
    for frm, to in ((part, '/stolen.part'), ('/M80TMP', '/elsewhere'), ('/moved', '/m80tmp/moved')):
        assert err(kb, RENAME, {'from': frm, 'to': to})[:2] == (5, 'reserved path'), (frm, to)
    assert part in fat_tree(img, read=False)
    send_chunks(kb, b, data, start=3584)
    assert err(kb, WRITE_END, {'xfer': b['xfer']})[0] == 4
    tree = fat_tree(img, read=False)
    assert sorted(tree) == ['/moved'] and no_upload_leftovers(tree)
    assert upload(kb, '/moved/target.bin', data) == {}            # nothing stuck
    assert read_all(kb, '/moved/target.bin') == data
    assert_healthy(kb)
