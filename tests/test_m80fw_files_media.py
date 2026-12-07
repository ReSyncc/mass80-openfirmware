"""files (channel 2) in the emulator: a card with no room left, no card at all, and a multi-megabyte transfer.
Each card is built in a temp dir with tools/mksdcard.py and deleted when its test is done (helpers:
test_m80fw_files.py)."""
import hashlib, os, re, struct
import pytest
from m80fw_util import requires_fw, Mass80, FW, hello, assert_healthy, CONTROL
from test_m80fw_files import (STAT, LIST, WRITE_BEGIN, WRITE_CHUNK, WRITE_END, READ, DELETE, MKDIR, RENAME, INFO,
                              make_sd, discard_sd, fat_tree, rq, err, begin, send_chunks, upload, read_all, list_all,
                              xfer_state, no_upload_leftovers)

pytestmark = requires_fw

def fat32_geometry(img):
    """(clusters, bytes per cluster) from the boot sector of a FAT32 image."""
    with open(img, 'rb') as f:
        bs = f.read(512)
    bps, spc, rsvd, nfats = struct.unpack_from('<HBHB', bs, 11)
    total, fatsz = struct.unpack_from('<I', bs, 32)[0], struct.unpack_from('<I', bs, 36)[0]
    return (total - rsvd - nfats * fatsz) // spc, bps * spc

LEFT = 150 * 1024         # free space the filler leaves on the "full" card

@pytest.fixture(scope='module')
def full_card(tmp_path_factory):
    import warnings
    warnings.simplefilter('ignore')
    from pyfatfs.PyFatFS import PyFatFS
    img = make_sd(str(tmp_path_factory.mktemp('files-full')), {'/keep.txt': b'keep me'})
    kb = None
    try:
        clusters, csize = fat32_geometry(img)
        free = (clusters - 2) * csize                  # minus the root directory and keep.txt
        with PyFatFS(img) as fs:                       # a computer filled the card (pyfatfs leaves FSINFO stale)
            fs.writebytes('/filler.bin', bytes(free - LEFT))
        kb = Mass80(FW, sdcard=img).boot()
        hello(kb)
        yield kb, img, csize
    finally:
        discard_sd(kb, img)

@pytest.fixture
def empty_card(tmp_path_factory):
    img = make_sd(str(tmp_path_factory.mktemp('files-big')), {})
    kb = None
    try:
        kb = Mass80(FW, sdcard=img).boot()
        hello(kb)
        yield kb, img
    finally:
        discard_sd(kb, img)

def free_from_err(msg):
    m = re.search(r'(\d+) bytes needed, (\d+) free', msg)
    assert m, msg
    return int(m.group(2))

def test_card_full(full_card):
    kb, img, csize = full_card
    code, msg, _ = err(kb, WRITE_BEGIN, {'path': '/huge.bin', 'size': 0xFFFFFFFF, 'sha256': bytes(32)})
    assert code == 6
    free = free_from_err(msg)                          # counted from the FAT, not taken from the stale FSINFO
    assert abs(free - LEFT) <= 4 * csize, (free, LEFT)
    assert kb.link_request(CONTROL, INFO)['sd_free'] == free
    # exactly what fits: the data plus one cluster for the staging directory
    data = os.urandom(free - csize)
    code, msg, _ = err(kb, WRITE_BEGIN, {'path': '/fits.bin', 'size': len(data) + 1,
                                         'sha256': hashlib.sha256(data).digest()})
    assert code == 6 and 'no space' in msg
    assert upload(kb, '/fits.bin', data) == {}
    assert read_all(kb, '/fits.bin') == data
    left = kb.link_request(CONTROL, INFO)['sd_free']
    assert left == csize                               # the staging directory's cluster is free again
    for size in (1, csize, 10_000):
        code, msg, _ = err(kb, WRITE_BEGIN, {'path': '/more.bin', 'size': size, 'sha256': bytes(32)})
        assert code == 6, msg
    assert xfer_state(kb) is None
    assert rq(kb, MKDIR, {'path': '/d1'}) == {}        # takes the last cluster
    assert err(kb, MKDIR, {'path': '/d2'})[0] == 6     # nothing left for another directory
    assert err(kb, STAT, {'path': '/d2'})[0] == 4
    # RENAME needs no free cluster while the directory has room for the entry: into /d1 and back
    assert rq(kb, RENAME, {'from': '/keep.txt', 'to': '/d1/Keep Me.txt'}) == {}
    assert read_all(kb, '/d1/Keep Me.txt') == b'keep me'
    assert rq(kb, RENAME, {'from': '/d1/keep me.txt', 'to': '/keep.txt'}) == {}
    tree = fat_tree(img)
    assert tree['/fits.bin'][0] == data and tree['/keep.txt'][0] == b'keep me'
    assert '/more.bin' not in tree and '/huge.bin' not in tree and '/d2' not in tree and no_upload_leftovers(tree)
    # deleting makes room again
    assert rq(kb, DELETE, {'path': '/filler.bin'}) == {}
    assert kb.link_request(CONTROL, INFO)['sd_free'] > 30 << 20
    assert upload(kb, '/more.bin', b'now it fits') == {}
    assert fat_tree(img)['/more.bin'][0] == b'now it fits'
    assert_healthy(kb)

def test_no_card_answers_err_4_on_everything():
    kb = Mass80(FW, sdcard='').boot()
    assert any('no SD card mounted' in l for l in kb.lines)
    assert 'files' in hello(kb)['caps']                # the channel is there; the card is not
    assert kb.link_request(CONTROL, INFO)['sd_total'] == 0
    requests = [
        (STAT, {'path': '/'}), (LIST, {'path': '/'}), (WRITE_BEGIN, {'path': '/x', 'size': 1, 'sha256': bytes(32)}),
        (WRITE_CHUNK, {'xfer': 1, 'off': 0, 'data': b'x'}), (WRITE_END, {'xfer': 1}),
        (READ, {'path': '/x', 'off': 0, 'len': 1}), (DELETE, {'path': '/x'}), (MKDIR, {'path': '/x'}),
        (RENAME, {'from': '/x', 'to': '/y'}),
        (STAT, {'path': '/a/../b'}), (STAT, None),     # even malformed requests: there is no card
        (RENAME, {'from': '/', 'to': '/m80tmp'}), (RENAME, {}),
    ]
    for method, payload in requests:
        code, msg, _ = err(kb, method, payload)
        assert (code, msg) == (4, 'no SD card'), (method, payload)
    assert err(kb, 0x7FFF, {'path': '/'})[0] == 1      # an unknown method is still that
    assert_healthy(kb)

def test_multi_megabyte_round_trip(empty_card):
    kb, img = empty_card
    data = os.urandom(2 * 1024 * 1024 + 777)
    assert rq(kb, MKDIR, {'path': '/big'}) == {}
    b = begin(kb, '/big/two-megabytes.bin', data)
    assert b['chunk'] == 3584
    send_chunks(kb, b, data)
    assert rq(kb, WRITE_END, {'xfer': b['xfer']}, timeout_ms=30_000) == {}
    assert kb.m.sha.blocks >= len(data) // 64          # hashed by the (emulated) SHA accelerator
    assert rq(kb, STAT, {'path': '/big/two-megabytes.bin'})['size'] == len(data)
    assert [(e['name'], e['size']) for e in list_all(kb, '/big')[0]] == [('two-megabytes.bin', len(data))]
    assert read_all(kb, '/big/two-megabytes.bin') == data
    tree = fat_tree(img)
    assert tree['/big/two-megabytes.bin'][0] == data and no_upload_leftovers(tree)
    assert_healthy(kb)
