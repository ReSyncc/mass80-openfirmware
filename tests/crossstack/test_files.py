"""Cross-stack, files: the real m80ctl -> m80d pushes 1 MiB to the emulated firmware's SD card over the TCP link
(`m80ctl files push`, docs/contracts/files/ipc.md), reads it back (`files stat`, `files pull`), and the card image
is checked on the host.

The push also settles the wrong-offset recovery against the real firmware: one WRITE_CHUNK reply is lost on the
way back (dropped by a frame filter between the emulator and the TCP bridge, together with the device's replays of
it), so m80d times out and re-sends that chunk at the offset it last saw acknowledged; the device, which did write
it, answers ERR 2 with its `next` in the ERR payload; m80d must continue from that `next` (contract: "a WRITE_CHUNK
refused with ERR 2 resumes from the device's `next`"). Re-sending the same offset would be refused again until m80d
gives up (MAX_RESYNC).

The session-wide `stack` runs without an SD card (hermetic), so this scenario brings its own: a device booted with
an image built by tools/mksdcard.py in a temp dir, and its own m80d (private config dir and socket), both torn down
at the end of the module. It does not touch the shared stack, so it needs no ordering mark. The push starts after
that m80d's first profile sync, which now carries a wallpaper file (files_stack)."""
import hashlib, os, shutil, subprocess, sys
import pytest
import harness
from harness import EmulatedDevice, M80d, wait_until
from emu.harness import Mass80
import m80link

REMOTE = '/crossstack/one-mebibyte.bin'
WRITE_CHUNK = 4
LOSE_REPLY_AT = 256 * 1024        # the first WRITE_CHUNK acknowledged at or beyond this offset loses its reply


class FrameTap:
    """Byte pipe between the TCP bridge and the firmware's UART1 that decodes the channel 2 traffic both ways (bytes
    pass unchanged) and can drop device->host frames, as a lossy cable would lose a reply. Frames are 0x00-delimited
    COBS (docs/protocol/README.md), so a dropped frame leaves the rest of the stream intact."""

    def __init__(self, uart):
        self.uart = uart
        self.rx, self.tx = bytearray(), m80link.Deframer()
        self.log = []                 # ('req', seq, off) host->device WRITE_CHUNK; (kind, seq, payload) device->host
        self.drop_seq = None          # device->host frames on channel 2 with this seq are dropped (reply + replays)
        self.dropped = []
        self.lose_next_at = None      # arm: drop the reply of the first WRITE_CHUNK acked with next >= this

    def host_write(self, data):       # host -> device: observe only
        for f in self.tx.feed(data):
            if f['chan'] == m80link.CH_FILES and f['kind'] == m80link.REQ and f['method'] == WRITE_CHUNK:
                self.log.append(('req', f['seq'], f['payload']['off']))
        self.uart.host_write(data)

    def host_read(self):              # device -> host: observe, maybe drop
        self.rx += self.uart.host_read()
        out = bytearray()
        while (i := self.rx.find(0)) >= 0:
            wire = bytes(self.rx[:i + 1])
            del self.rx[:i + 1]
            try:
                f = m80link.decode(wire[:-1]) if len(wire) > 1 else None
            except ValueError:
                f = None
            if f is not None and f['chan'] == m80link.CH_FILES and f['method'] == WRITE_CHUNK:
                p = f['payload'] or {}
                if (self.lose_next_at is not None and f['kind'] == m80link.RSP
                        and p.get('next', 0) >= self.lose_next_at):
                    self.lose_next_at, self.drop_seq = None, f['seq']
                if self.drop_seq is not None and f['seq'] == self.drop_seq:
                    self.dropped.append((f['kind'], f['seq'], p))
                    continue
                self.log.append(({m80link.RSP: 'rsp', m80link.ERR: 'err'}.get(f['kind'], f['kind']), f['seq'], p))
            out += wire
        return bytes(out)


def read_card(img):
    """{path: bytes or None (directory)} of the image (pyfatfs, read-only)."""
    import warnings
    warnings.simplefilter('ignore')
    from pyfatfs.PyFatFS import PyFatFS
    out = {}
    with PyFatFS(img, read_only=True) as fs:
        for path, info in fs.walk.info():
            out[path.lower()] = None if info.is_dir else fs.readbytes(path)
    return out


@pytest.fixture(scope='module')
def files_stack(host_bins):
    d = harness.short_tempdir('m80xf-')
    dev = svc = None
    try:
        src = os.path.join(d, 'card')
        os.makedirs(os.path.join(src, 'docs'))
        with open(os.path.join(src, 'docs', 'readme.txt'), 'wb') as f: f.write(b'already on the card\n')
        img = os.path.join(d, 'sd.img')
        subprocess.run([sys.executable, '-W', 'ignore', os.path.join(harness.ROOT, 'tools', 'mksdcard.py'), src, img,
                        '40'], check=True, capture_output=True)
        dev = EmulatedDevice(Mass80(harness.FW, sdcard=img).boot())
        tap = FrameTap(dev.kb.m.uart1)
        dev.bridge.uart = tap
        dev.start()
        svc = M80d(host_bins, d, dev.port)
        svc.start()
        diag = lambda: svc.diagnostics() + '\n' + dev.diagnostics()      # noqa: E731
        svc.wait_linked(60, diag=diag)
        # A fresh install's first profile sync uploads the theme's default wallpaper (460,812 bytes, docs/contracts/
        # imaging) through the same files channel, and the device takes one upload at a time; m80d retries a busy
        # WRITE_BEGIN for 30 s (files ipc.md), less than that upload takes in the emulator. This scenario is about one
        # push and its lost reply, so it starts once that sync is done (imaging.get waits for the starters).
        wp, rotate_s = harness.effective_wallpapers(svc)
        want = hashlib.sha256(harness.theme_section('graphite', wp, rotate_s)).hexdigest()
        wait_until(lambda: (lambda p: p['synced'] and not p['syncing'] and any(
            s['name'] == 'theme' and s['sha256'] == want for s in p['sections']))(svc.ipc.call('profile.get')),
            120, 'the first profile sync (with the default wallpaper) done', diag, clock=lambda: dev.vclock)
        yield dev, svc, img, d, tap
    finally:
        try:
            if svc is not None: svc.stop()
        finally:
            if dev is not None: dev.close()
            shutil.rmtree(d, ignore_errors=True)


def test_m80ctl_push_1mib_lands_on_the_card(files_stack):
    dev, svc, img, d, tap = files_stack
    diag = lambda: svc.diagnostics() + '\n' + dev.diagnostics()      # noqa: E731
    assert 'files' in svc.link()['device']['caps']
    data = os.urandom(1 << 20)
    local = os.path.join(d, 'one-mebibyte.bin')
    with open(local, 'wb') as f: f.write(data)
    with dev.lock: tap.lose_next_at = LOSE_REPLY_AT
    try:
        t = svc.ctl('files', 'push', local, REMOTE, timeout=600)     # waits for the transfer; --json: the Transfer
    except Exception:
        print(diag())
        raise
    assert (t['dir'], t['state'], t['remote']) == ('push', 'done', REMOTE), t
    assert os.path.realpath(t['local']) == os.path.realpath(local), t                  # m80ctl resolves symlinks
    assert t['bytes'] == t['total'] == len(data) and 'error' not in t, t
    assert any(x['xfer_id'] == t['xfer_id'] and x['state'] == 'done'
               for x in svc.ctl('files', 'transfers')['transfers'])

    # the lost reply and how m80d recovered from it
    with dev.lock:
        log, dropped = list(tap.log), list(tap.dropped)
    assert dropped and dropped[0][0] == m80link.RSP, dropped
    lost_seq, held = dropped[0][1], dropped[0][2]['next']               # the device holds `held` bytes
    lost_off = next(off for kind, seq, off in log if kind == 'req' and seq == lost_seq)
    after = log[next(i for i, e in enumerate(log) if e[0] == 'req' and e[1] == lost_seq) + 1:]
    retries = [off for kind, seq, off in after if kind == 'req' and seq == lost_seq]       # link-level, same seq
    reqs = [(seq, off) for kind, seq, off in after if kind == 'req' and seq != lost_seq]
    errs = [(seq, p) for kind, seq, p in after if kind == 'err']
    assert retries and set(retries) == {lost_off}, retries
    # m80d timed out, re-sent the chunk at the last acknowledged offset (a new request) ...
    assert reqs[0][1] == lost_off, (lost_off, reqs[:3])
    # ... the device refused it with ERR 2 and its `next` ...
    assert errs[0] == (reqs[0][0], {'code': 2, 'msg': errs[0][1]['msg'], 'next': held}), errs[:3]
    # ... and m80d continued from that `next` (not the same offset again): one refusal, no other resync
    assert reqs[1][1] == held, f'after ERR 2 next={held} m80d sent off={reqs[1][1]} (lost chunk at {lost_off})'
    assert len(errs) == 1, errs

    # read back through the service: STAT, then a pull into a local file
    st = svc.ctl('files', 'stat', REMOTE)
    assert (st['size'], st['dir']) == (len(data), False), st
    back = os.path.join(d, 'pulled.bin')
    p = svc.ctl('files', 'pull', REMOTE, back, timeout=600)
    assert (p['dir'], p['state'], p['bytes'], p['total']) == ('pull', 'done', len(data), len(data)), p
    with open(back, 'rb') as f: assert hashlib.sha256(f.read()).digest() == hashlib.sha256(data).digest()

    # the device finished it (nothing staged or in progress) ...
    st = wait_until(lambda: (lambda v: v if v['xfer'] is None else None)(svc.get('dbg.files')), 30,
                    'no upload in progress on the device', diag)
    assert st['busy'] == 0
    assert svc.link()['state'] == 'linked'
    # ... and the card holds exactly the file, next to what was there, with the parent created by m80d's MKDIR
    with dev.locked():                                   # the emulator is paused while the image is read
        card = read_card(img)
    assert card[REMOTE.lower()] == data
    assert card['/crossstack'] is None
    assert card['/docs/readme.txt'] == b'already on the card\n'
    assert not any(p == '/m80tmp' or p.startswith('/m80tmp/') for p in card)
    assert any('HELLO from m80d' in l for l in dev.uart_lines())


NEW_NAME = '/crossstack/renamed.bin'


def _rename(svc, src, dst):
    """files.rename: None when done, else the error text."""
    try:
        svc.ipc.call('files.rename', {'from': src, 'to': dst})
        return None
    except RuntimeError as e:
        return str(e)


def test_rename_on_a_firmware_without_rename(files_stack):
    """gaps1 "Row 24" against this firmware, whose files channel has no RENAME (method 9; gaps1-files-fw is not
    built): `files.rename` answers -32003 (the device's ERR 1, host/docs/ipc/files.md) and the file stays where it is.
    The rename itself: test_rename_moves_the_file."""
    dev, svc, img, d, tap = files_stack
    probe = _rename(svc, '/crossstack/no-such-file', '/crossstack/none')   # moves nothing on any firmware
    if probe is None or "'code': -32003" not in probe:
        pytest.skip('this firmware answers RENAME: test_rename_moves_the_file covers it')
    err = _rename(svc, REMOTE, NEW_NAME)
    assert err is not None and "'code': -32003" in err, err
    st = svc.ctl('files', 'stat', REMOTE)
    assert (st['size'], st['dir']) == (1 << 20, False), st
    assert svc.link()['state'] == 'linked'


def test_rename_moves_the_file(files_stack):
    """gaps1 cross-stack list, test_files.py: `m80ctl files mv` -> the list shows the new name, a stat of the old path
    -> device_code 4. (Waits for gaps1-files-fw; unverified until that firmware exists.)"""
    dev, svc, img, d, tap = files_stack
    err = _rename(svc, '/crossstack/no-such-file', '/crossstack/none')   # a probe that moves nothing
    if err is not None and "'code': -32003" in err:
        pytest.skip('waits for gaps1-files-fw (channel 2 RENAME, docs/contracts/gaps1 "Row 24")')
    svc.ctl('files', 'mv', REMOTE, NEW_NAME)
    names = [e['name'] for e in svc.ctl('files', 'ls', '/crossstack')['entries']]
    assert 'renamed.bin' in names and 'one-mebibyte.bin' not in names, names
    with pytest.raises(RuntimeError) as e:
        svc.ipc.call('files.stat', {'path': REMOTE})
    assert "'device_code': 4" in str(e.value), e.value
