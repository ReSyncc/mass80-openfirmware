"""Generates every JSON file in docs/contracts/fw-update/fixtures/ (../README.md, ../ipc.md, fixtures/README.md).

The functions below are the reference model of the rules in ../README.md and ../ipc.md: the ESP app image and its
parse (I2), the image acceptance rules I1-I8 with the manifest, the offer and the check (K1-K4, I9, I11, the route),
the start (params, environment, confirmation), the device checks after sync (K5-K13, I9, I10), the reasons and their
texts, cancel, the journal and what the service does at start, the problems, and the job's notifications. The
expectations in the files come from them. Pure Python, no dependencies, deterministic, no device and no file outside
this directory.

    .venv/bin/python docs/contracts/fw-update/fixtures/gen_fixtures.py          # write
    .venv/bin/python docs/contracts/fw-update/fixtures/gen_fixtures.py --check  # compare, exit 1 on a difference

A lane that finds this model and the prose disagree stops and reports (contract rule 2).
"""
import base64
import hashlib
import json
import os
import re
import struct
import sys

HERE = os.path.dirname(os.path.abspath(__file__))

# ---- constants (README "Seams" FU-S1, "Timeouts", "The route") -------------------------------------------------

APP_OFFSET = 0x10000
APP_MAX = 0x500000
BOOT_REGION = (0x2000, 0x9000)
FLASH_SIZE = 8 << 20
CHIP_ID_ESP32P4 = 0x12
CONSOLE_VID_PID = (0x303A, 0x1001)
LINK_VID_PID = (0x303A, 0x4001)
KEYBOARD_VID = 0x4D57
M80FW_PRODUCT = 'MASS80 Screen (m80fw)'
PROTO_MAJOR = 1
FLASH_MODE_FROM = (0, 1, 1)
TEST_HOOK_MARK = b'debug hook: '
DESC_MAGIC = 0xABCD5432
FW_REFUSED = -32010
HOLD_S_MAX = 120

TIMEOUTS_MS = {
    'reboot_ack': 5000,
    'session_end_after_reboot': 5000,
    'console_settle': 6000,
    'console_wait': 30000,
    'unplug': 120000,
    'plug_in': 60000,
    'catch_poll_max': 20,
    'unplug_poll': 100,
    'retry_answer': 600000,
    'reset_to_watchdogs_off': 5000,
    'connecting': 15000,
    'checking': 60000,
    'writing': 180000,
    'verifying': 180000,
    'link_after_reset': 30000,
    'link_after_replug_request': 60000,
    'boot_confirmed': 45000,
    'progress_min_interval': 100,
    'notification_coalesce': 100,
}

OUTCOMES = [  # outcome, code, written
    ('updated', 0, 'yes'),
    ('rehearsed', 0, 'no'),
    ('stopped', 1, 'yes'),
    ('refused', 2, 'no'),
    ('write_interrupted', 3, 'partly'),
    ('not_flashed', 4, 'no'),
]
CODE = {o: c for o, c, _ in OUTCOMES}
WRITTEN = {o: w for o, _, w in OUTCOMES}

STAGES = ['preparing', 'entering', 'catch', 'connecting', 'checking', 'writing', 'verifying', 'restarting',
          'confirming', 'finished']
CANCELLABLE = {'preparing', 'entering', 'catch', 'connecting', 'checking'}
JOURNAL_STAGES = ['preparing', 'entering', 'catch', 'connecting', 'checked', 'writing', 'verifying', 'written']

T0 = 1794736800000  # 2026-11-15 10:00:00 UTC, Unix ms

HOME = '/Users/me'
DATA = HOME + '/Library/Application Support/dev.m80.m80d'
SOCKET = DATA + '/m80d.sock'
FW_DIR = DATA + '/fw'
BUNDLED_DIR = '/Applications/MASS80 Manager.app/Contents/Resources/firmware'
USER_FILE = HOME + '/m80/firmware/build-hw/m80fw.bin'
CONSOLE_PATH = '/dev/cu.usbmodem21401'
LINK_PATH = '/dev/cu.usbmodem21401'

KB = 'a1b2c3d4e5f6'             # the keyboard's device id (HELLO device_id, the chip's factory MAC)
KB_SERIAL = 'A1:B2:C3:D4:E5:F6'  # its console's USB serial number (documented by Espressif: the MAC)
OTHER = '0a1b2c3d4e5f'           # another keyboard


def sha_of(text):
    return hashlib.sha256(text.encode('utf-8')).hexdigest()


# ---- reasons (ipc.md "Reason kinds"; README "What the person sees") ---------------------------------------------
# kind, where it appears, outcome (for "result"), text, next. `where`: "error" (a -32010 error's data.kind),
# "start" (a refusal of fw.check, or of fw.start in -32010 "refused"), "result" (a job's result), "retry"
# (FwJob.retry_reason while waiting_for is "retry"). Placeholders are {name}.

ERRORS = [  # reworded 2026-11-15 in the design's style (FU-D2): no contractions, a sentence that reads as a toast's
    # <reason> once its first letter is lowered and its full stop dropped ("Could not cancel the update: <reason>")
    ('busy', 'An update is already running.'),
    ('locked', 'The computer is locked.'),
    ('unavailable', 'This copy of the service cannot update firmware.'),
    ('not_cancellable', 'It can no longer be cancelled.'),  # the design's wording (0a55812)
    ('bad_state', 'The update is not waiting for an answer.'),
    ('no_job', 'There is no such update.'),  # the design's wording (0a55812)
    ('refused', '<the text of the first refusal>'),
]
ERROR_MESSAGE = dict(ERRORS)

# The design's final wording (design/screens/desktop/firmware-update.md "Reason kinds: final wording", design
# fe1e80f, 2026-11-15): no contractions, ’ for apostrophes, “ ” around a button's name, no dash as
# punctuation.
REASONS = [
    ('no_bundled_image', ['start'], None,
     "This copy of the app carries no firmware.",
     "Install from a file, or use an app that carries firmware."),
    ('no_recovery', ['start'], None,
     "There is no interrupted update to finish.",
     "Nothing to do."),
    ('no_previous', ['start'], None,
     "No previous firmware is kept for this keyboard.",
     "Nothing to put back."),
    ('image_unreadable', ['start'], None,
     "The firmware file cannot be read.",
     "Check the file and choose it again."),
    ('image_too_large', ['start', 'result'], 'refused',
     "This firmware is larger than the keyboard’s space for it ({max_mb} MB).",
     "Use an m80fw image built for this keyboard."),
    ('image_invalid', ['start'], None,
     "This is not a valid firmware image.",
     "Use an m80fw image built with firmware/build.sh hw."),
    ('image_chip', ['start'], None,
     "This firmware is for another chip.",
     "Use an m80fw image built for this keyboard."),
    ('image_flash_header', ['start'], None,
     "This firmware is set up for another flash chip.",
     "Use an m80fw image built with firmware/build.sh hw."),
    ('image_project', ['start'], None,
     "This firmware is not m80fw.",
     "Only m80fw can be installed from the app. The original firmware comes back with the guide "
     "(docs/FIRST-FLASH.md)."),
    ('image_version', ['start'], None,
     "This firmware’s version cannot be read.",
     "Use an m80fw release build."),
    ('image_test_build', ['start'], None,
     "This is a test build that crashes on purpose.",
     "Never install it on the keyboard. Build with firmware/build.sh hw."),
    ('image_profile', ['start'], None,
     "This firmware is not built for the keyboard (hw profile).",
     "Build with firmware/build.sh hw."),
    ('manifest_missing', ['start'], None,
     "The firmware’s manifest ({name}.json) is missing.",
     "Make it with tools/hw/preflight.sh --manifest and keep it next to the image."),
    ('manifest_mismatch', ['start'], None,
     "The manifest does not belong to this image ({fields}).",
     "Make the manifest again with tools/hw/preflight.sh --manifest."),
    ('image_proto', ['start'], None,
     "This firmware speaks app protocol {image_proto}; this app speaks {proto}.",
     "Use firmware that matches this app."),
    ('image_revision', ['start', 'result'], 'refused',
     "This firmware does not support the keyboard’s chip (revision {revision}).",
     "Use an m80fw image built for this keyboard."),
    ('same_build', ['start'], None,
     "The keyboard already runs this build.",
     "Nothing to do."),
    ('older', ['start'], None,
     "This firmware ({version}) is older than the installed one ({installed}).",
     "Confirm the older version to install it."),
    ('bundled_older', ['start'], None,
     "This app’s firmware ({version}) is older than the installed one ({installed}).",
     "Nothing to do. The keyboard runs newer firmware."),
    ('confirm_mismatch', ['start'], None,
     "The firmware or the keyboard changed since you confirmed.",
     "Review the update again."),
    ('stock_firmware', ['start'], None,
     "This keyboard runs its original firmware.",
     "Installing m80fw the first time is done with the step-by-step guide (docs/FIRST-FLASH.md)."),
    ('two_keyboards', ['start'], None,
     "Two keyboards are connected.",
     "Unplug the other keyboard, then update."),
    ('two_consoles', ['start', 'result'], 'refused',
     "Another Espressif device is connected.",
     "Unplug it, then update."),
    ('no_keyboard', ['start'], None,
     "No keyboard is connected.",
     "Connect the keyboard."),
    ('unknown_keyboard', ['start'], None,
     "The app cannot tell which keyboard this is.",
     "Connect it while m80fw runs on it, or use the tools in tools/hw."),
    ('console_other', ['result'], 'refused',
     "The flashing port belongs to another device.",
     "Unplug other Espressif devices, then try again."),
    ('device_chip', ['result'], 'refused',
     "This is not the keyboard’s chip.",
     "Nothing was written. Unplug other Espressif devices, then try again."),
    ('device_mac', ['result'], 'refused',
     "This is not the keyboard you confirmed.",
     "Nothing was written. Connect only that keyboard and review the update again."),
    ('device_revision', ['result'], 'refused',
     "The keyboard’s chip revision cannot be used ({revision}).",
     "Nothing was written. Use the tools in tools/hw."),
    ('device_flash_size', ['result'], 'refused',
     "The keyboard’s flash is not 8 MB.",
     "Nothing was written. Use the tools in tools/hw."),
    ('device_security', ['result'], 'refused',
     "Secure boot or flash encryption is on.",
     "Nothing was written. The app cannot update this keyboard."),
    ('boot_region', ['result'], 'refused',
     "The keyboard’s bootloader or partition table is not the one the app knows.",
     "Nothing was written. Use the tools in tools/hw with your backup."),
    ('partition_table', ['result'], 'refused',
     "The keyboard’s firmware space is not where the app expects it.",
     "Nothing was written. Use the tools in tools/hw with your backup."),
    ('installed_stock', ['result'], 'refused',
     "The keyboard has its original firmware installed.",
     "Nothing was written. Installing m80fw the first time is done with the guide "
     "(docs/FIRST-FLASH.md)."),
    ('installed_unknown', ['result'], 'refused',
     "The keyboard’s installed firmware cannot be read.",
     "Nothing was written. If an update was interrupted, use “Write it again”. Otherwise use the "
     "tools in tools/hw."),
    ('catch_lost_race', ['retry'], None,
     "The keyboard started too quickly.",
     "Nothing was changed. Try again. A cable straight into the computer, without a hub or dock, "
     "helps."),
    ('catch_never_appeared', ['retry'], None,
     "The keyboard did not appear.",
     "Check that the cable is plugged into the keyboard and straight into the computer."),
    ('catch_sync_failed', ['retry'], None,
     "The keyboard did not answer.",
     "Nothing was written. Try again, and unplug and plug in when this asks."),
    ('catch_still_plugged', ['retry'], None,
     "The keyboard is still plugged in.",
     "Unplug the cable when this asks, then plug it back in."),
    ('cancelled', ['result'], 'not_flashed',
     "You cancelled the update.",
     "Nothing was written."),
    ('cancelled_in_flash_mode', ['result'], 'not_flashed',
     "You cancelled the update.",
     "Nothing was written. To leave flash mode, unplug the keyboard and plug it in again."),
    ('timed_out', ['result'], 'not_flashed',
     "The update waited 10 minutes for you to try again.",
     "Nothing was written. Unplug the keyboard and plug it in; then try again."),
    ('port_busy', ['result'], 'not_flashed',
     "Another program is using the keyboard’s flashing port.",
     "Nothing was written. Close flashing tools (esptool, tools/hw), then try again."),
    ('sync_failed', ['result'], 'not_flashed',
     "The keyboard did not answer in download mode.",
     "Nothing was written. Unplug the keyboard and plug it in, then try again."),
    ('watchdog', ['result'], 'not_flashed',
     "The keyboard restarted before the update could start.",
     "Nothing was written. Try again. If it happens again, copy the details and report it."),
    ('lost', ['result'], 'not_flashed',
     "The connection to the keyboard was lost before anything was written.",
     "Nothing was written. Unplug the keyboard and plug it in, then try again."),
    ('ended_before_write', ['result'], 'not_flashed',
     "The update stopped before anything was written (the service ended).",
     "Nothing was written. Unplug the keyboard and plug it in."),
    ('write_lost', ['result'], 'write_interrupted',
     "The connection was lost while writing.",
     "Write it again. The keyboard cannot start until then, and writing it again always works."),
    ('verify_failed', ['result'], 'write_interrupted',
     "What was written does not match the firmware.",
     "Write it again, with another cable or port if you can."),
    ('ended_while_writing', ['result'], 'write_interrupted',
     "The service stopped while writing.",
     "Write it again. The keyboard cannot start until then."),
    ('not_started', ['result'], 'stopped',
     "The keyboard did not start the new firmware.",
     "Unplug it and plug it in. If it still does not start, write the firmware again or put back "
     "the previous one."),
    ('other_build', ['result'], 'stopped',
     "The keyboard runs build {build}, not {expected}.",
     "Copy the details and report it."),
    ('unconfirmed', ['result'], 'stopped',
     "The new firmware restarted by itself.",
     "You can put back m80fw {previous}."),
    ('unconfirmed_no_previous', ['result'], 'stopped',
     "The new firmware restarted by itself.",
     "Unplug it and plug it in. If it keeps restarting, write the firmware again."),
    ('not_confirmed_after_restart', ['result'], 'stopped',
     "The firmware was written, but the update did not see it start.",
     "Connect the keyboard and the app checks it then."),
    ('updated', ['result'], 'updated',
     "Updated to m80fw {version}.",
     ''),
    ('rehearsed', ['result'], 'rehearsed',
     "The update route works; nothing was written.",
     ''),
]
REASON = {r[0]: r for r in REASONS}
PLACEHOLDER = re.compile(r'\{([a-z_]+)\}')


def reason(kind, detail=None, **vals):
    _k, _where, _outcome, text, nxt = REASON[kind]
    need = set(PLACEHOLDER.findall(text + nxt))
    assert need == set(vals), (kind, need, vals)
    return {'kind': kind, 'text': text.format(**vals), 'next': nxt.format(**vals), 'detail': detail}


def reason_kinds_file():
    return {
        'placeholders': 'Python str.format names, {name}; every placeholder of a kind is filled',
        'errors': [{'kind': k, 'code': FW_REFUSED, 'message': m} for k, m in ERRORS],
        'kinds': [{'kind': k, 'where': w, 'outcome': o, 'code': CODE[o] if o else None,
                   'written': WRITTEN[o] if o else None, 'text': t, 'next': n,
                   'placeholders': sorted(set(PLACEHOLDER.findall(t + n)))}
                  for k, w, o, t, n in REASONS],
        'outcomes': [{'outcome': o, 'code': c, 'written': w} for o, c, w in OUTCOMES],
    }


# ---- the ESP app image (README I2; tools/hw/hw_espimage.py's format) ---------------------------------------------

FLASH_SIZE_NIBBLE = {0: 1 << 20, 1: 2 << 20, 2: 4 << 20, 3: 8 << 20, 4: 16 << 20, 5: 32 << 20, 6: 64 << 20,
                     7: 128 << 20}
FLASH_FREQ_NIBBLE = {0x0: 40, 0x1: 26, 0x2: 20, 0xF: 80}
FLASH_MODE_BYTE = {0: 'qio', 1: 'qout', 2: 'dio', 3: 'dout'}
GOOD_ELF = bytes(range(0x1A, 0x1A + 32))  # the ELF SHA-256 in the descriptor: build id 1a1b1c1d1e1f2021


def app_desc(project='m80fw', version='0.3.0', elf=GOOD_ELF, idf='v5.5.1', date='Nov 14 2026', time='09:32:00'):
    d = struct.pack('<II8s32s32s16s16s32s32s', DESC_MAGIC, 0, b'', version.encode(), project.encode(),
                    time.encode(), date.encode(), idf.encode(), elf)
    return d + b'\0' * (256 - len(d))


def build_image(chip_id=CHIP_ID_ESP32P4, mode=2, size_nib=3, freq_nib=0, min_rev=0, max_rev=199,
                hash_appended=1, desc=None, segments=None, nseg=None, bad_checksum=False, bad_hash=False,
                trailing=b'', truncate=None, extra_code=b''):
    """The bytes of an app image: header, extended header, segments, checksum, appended SHA-256."""
    if segments is None:
        seg0 = (app_desc() if desc is None else desc) + bytes((i * 7) & 0xFF for i in range(256))
        seg1 = bytes((0x55 + i) & 0xFF for i in range(128)) + extra_code
        segments = [(0x40000020, seg0), (0x4FF00000, seg1)]
    count = len(segments) if nseg is None else nseg
    out = struct.pack('<BBBBI', 0xE9, count, mode, (size_nib << 4) | freq_nib, 0x4FF00A00)
    out += struct.pack('<B3sHBHH4sB', 0xEE, b'\0\0\0', chip_id, min_rev // 100, min_rev, max_rev, b'\0' * 4,
                       hash_appended)
    ck = 0xEF
    for addr, data in segments:
        out += struct.pack('<II', addr, len(data)) + data
        for b in data:
            ck ^= b
    ck_off = ((len(out) + 16) & ~0xF) - 1
    out += b'\0' * (ck_off - len(out)) + bytes([ck ^ (1 if bad_checksum else 0)])
    if hash_appended == 1:
        h = hashlib.sha256(out).digest()
        out += bytes([h[0] ^ 1]) + h[1:] if bad_hash else h
    out += trailing
    return out[:truncate] if truncate is not None else out


def parse_app_image(data):
    """I2. Returns (image dict, None) or (None, detail)."""
    if len(data) < 32:
        return None, 'file too short to be an ESP image'
    magic, nseg, mode, szfreq, _entry = struct.unpack_from('<BBBBI', data, 0)
    if magic != 0xE9:
        return None, 'bad image magic 0x%02x (expected 0xe9)' % magic
    if not 1 <= nseg <= 16:
        return None, 'implausible segment count %d' % nseg
    chip_id = struct.unpack_from('<H', data, 12)[0]
    min_rev, max_rev = struct.unpack_from('<HH', data, 15)
    hash_appended = data[23]
    off, ck, first = 24, 0xEF, None
    for i in range(nseg):
        if off + 8 > len(data):
            return None, 'segment %d header runs past the end of the file' % i
        _addr, ln = struct.unpack_from('<II', data, off)
        off += 8
        if off + ln > len(data):
            return None, 'segment %d (%d bytes) runs past the end of the file' % (i, ln)
        seg = data[off:off + ln]
        first = seg if first is None else first
        for b in seg:
            ck ^= b
        off += ln
    ck_off = ((off + 16) & ~0xF) - 1
    if ck_off >= len(data):
        return None, 'file truncated before the checksum byte'
    if data[ck_off] != ck:
        return None, 'segment checksum mismatch (file 0x%02x, computed 0x%02x)' % (data[ck_off], ck)
    end = ck_off + 1
    if hash_appended == 1:
        if end + 32 > len(data):
            return None, 'file truncated before the appended SHA-256'
        if hashlib.sha256(data[:end]).digest() != data[end:end + 32]:
            return None, 'appended SHA-256 does not match the image contents'
        end += 32
    elif hash_appended == 0:
        return None, 'image has no appended SHA-256 (hash_appended=0)'
    else:
        return None, 'bad hash_appended field %d' % hash_appended
    if end != len(data):
        return None, '%d unexpected trailing bytes after the image' % (len(data) - end)
    desc = None
    if first is not None and len(first) >= 256 and struct.unpack_from('<I', first, 0)[0] == DESC_MAGIC:
        cstr = lambda b: b.split(b'\0', 1)[0].decode('utf-8', 'replace')  # noqa: E731
        desc = {'version': cstr(first[16:48]), 'project': cstr(first[48:80]), 'time': cstr(first[80:96]),
                'date': cstr(first[96:112]), 'idf': cstr(first[112:144]), 'elf_sha256': first[144:176].hex()}
    return {'size': len(data), 'chip_id': chip_id, 'min_rev': min_rev, 'max_rev': max_rev,
            'flash': {'size_mb': FLASH_SIZE_NIBBLE.get(szfreq >> 4, 0) >> 20, 'mode': FLASH_MODE_BYTE.get(mode, ''),
                      'freq_mhz': FLASH_FREQ_NIBBLE.get(szfreq & 0xF, 0)},
            'desc': desc}, None


VERSION_RE = re.compile(r'^[0-9]+\.[0-9]+\.[0-9]+$')
BUILD_RE = re.compile(r'^([0-9a-f]{16})-([a-z0-9]+)$')
HEX64 = re.compile(r'^[0-9a-f]{64}$')
HEX12 = re.compile(r'^[0-9a-f]{12}$')
MANIFEST_REQUIRED = ['v', 'project', 'version', 'build', 'sha256', 'size', 'chip_id', 'rev_min', 'rev_max',
                     'flash', 'proto']


def manifest_for(data, img=None, **over):
    """The manifest preflight.sh --manifest writes for these bytes (then `over` applied; None deletes a key)."""
    img = img or parse_app_image(data)[0]
    d = img['desc']
    m = {'v': 1, 'project': d['project'], 'version': d['version'], 'build': d['elf_sha256'][:16] + '-hw',
         'sha256': hashlib.sha256(data).hexdigest(), 'size': len(data), 'chip_id': img['chip_id'],
         'rev_min': img['min_rev'], 'rev_max': img['max_rev'], 'flash': dict(img['flash']), 'proto': PROTO_MAJOR,
         'idf': d['idf'], 'built': '%s %s' % (d['date'], d['time']), 'made_by': 'tools/hw/preflight.sh'}
    for k, v in over.items():
        if v is None:
            m.pop(k, None)
        else:
            m[k] = v
    return m


def check_image(data, manifest, name='m80fw.bin', size=None, unreadable=False):
    """I1-I8 (README "Image acceptance rules"). Returns (refusals, accepted info or None). A refusal is
    {"kind", "detail"} plus "fields" for manifest_mismatch. I1 or I2 failing ends the check; otherwise every rule
    I3-I8 is evaluated and each failing rule adds one refusal, in table order."""
    def r(kind, detail, **vals):
        return dict(reason(kind, detail, **vals))
    if unreadable:
        return [r('image_unreadable', 'No such file or directory (os error 2)')], None
    total = len(data) if size is None else size
    if total > APP_MAX:
        return [r('image_too_large', '%d bytes; at most %d' % (total, APP_MAX), max_mb=APP_MAX >> 20)], None
    img, why = parse_app_image(data)
    if img is None:
        return [r('image_invalid', why)], None
    out = []
    if img['chip_id'] != CHIP_ID_ESP32P4:
        out.append(r('image_chip', 'chip id 0x%x, not ESP32-P4 (0x12)' % img['chip_id']))
    fl = img['flash']
    bad = [k for k, want in (('size_mb', 8), ('mode', 'dio'), ('freq_mhz', 40)) if fl[k] != want]
    if bad:
        out.append(r('image_flash_header', 'header %s; expected 8 MB, dio, 40 MHz' % ', '.join(
            '%s %s' % (k, fl[k]) for k in bad)))
    d = img['desc']
    if d is None:
        out.append(r('image_invalid', 'no app descriptor'))
    else:
        if d['project'] != 'm80fw':
            out.append(r('image_project', 'project %r' % d['project']))
        if not VERSION_RE.match(d['version']):
            out.append(r('image_version', 'version %r' % d['version']))
        if not d['elf_sha256'].strip('0'):
            out.append(r('image_invalid', 'no build id (the ELF SHA-256 is all zeros)'))
    if TEST_HOOK_MARK in data:
        out.append(r('image_test_build', "the image contains the crash-injection hook's log text"))
    proto_ok = False
    if manifest is None:
        out.append(r('manifest_missing', '%s.json not found' % name, name=name))
    else:
        fields, profile = [], None
        if not isinstance(manifest, dict):
            fields = ['json']
        else:
            for k in MANIFEST_REQUIRED:
                if k not in manifest:
                    fields.append(k)
                    continue
                v = manifest[k]
                if k == 'v' and v != 1:
                    fields.append(k)
                elif k == 'project' and v != 'm80fw':
                    fields.append(k)
                elif k == 'version' and d is not None and v != d['version']:
                    fields.append(k)
                elif k == 'build':
                    m = BUILD_RE.match(v) if isinstance(v, str) else None
                    if m is None or (d is not None and m.group(1) != d['elf_sha256'][:16]):
                        fields.append(k)
                    else:
                        profile = m.group(2)
                elif k == 'sha256' and v != hashlib.sha256(data).hexdigest():
                    fields.append(k)
                elif k == 'size' and v != len(data):
                    fields.append(k)
                elif k == 'chip_id' and v != img['chip_id']:
                    fields.append(k)
                elif k == 'rev_min' and v != img['min_rev']:
                    fields.append(k)
                elif k == 'rev_max' and v != img['max_rev']:
                    fields.append(k)
                elif k == 'flash' and v != fl:
                    fields.append(k)
                elif k == 'proto':
                    if not isinstance(v, int) or isinstance(v, bool):
                        fields.append(k)
                    else:
                        proto_ok = True
        if fields:
            mm = r('manifest_mismatch', 'differs: ' + ', '.join(fields), fields=', '.join(fields))
            mm['fields'] = fields
            out.append(mm)
        if profile is not None and profile != 'hw':
            out.append(r('image_profile', 'build profile %r' % profile))
        if proto_ok and manifest['proto'] != PROTO_MAJOR:
            out.append(r('image_proto', 'manifest proto %d' % manifest['proto'], image_proto=manifest['proto'],
                         proto=PROTO_MAJOR))
    if out:
        return out, None
    return [], {'version': d['version'], 'build': manifest['build'], 'sha256': manifest['sha256'],
                'size': len(data), 'rev_min': img['min_rev'], 'rev_max': img['max_rev']}


def b64(data):
    return base64.b64encode(data).decode('ascii')


def image_cases():
    good = build_image()
    gm = manifest_for(good)
    cases = []

    def add(name, what, data=None, manifest='good', recipe=None, size=None, unreadable=False, manifest_text=None):
        if manifest == 'good':
            manifest = manifest_for(data)
        c = {'name': name, 'what': what}
        if recipe is not None:
            c['recipe'] = recipe
        else:
            c['image_b64'] = b64(data)
        if recipe is not None and 'zeros' in recipe:
            data = b'\0' * recipe['zeros']
        if manifest_text is not None:
            c['manifest_text'] = manifest_text
            mobj = 'not json'
        else:
            c['manifest'] = manifest
            mobj = manifest
        refusals, info = check_image(data if data is not None else b'', None if mobj is None else mobj,
                                     size=size, unreadable=unreadable)
        exp = {'refusals': [x['kind'] for x in refusals]}
        mm = [x for x in refusals if x['kind'] == 'manifest_mismatch']
        if mm:
            exp['manifest_fields'] = mm[0]['fields']
        if info:
            exp['accepted'] = info
        exp['details'] = [x['detail'] for x in refusals]
        c['expected'] = exp
        cases.append(c)

    add('good', 'a valid m80fw 0.3.0 hw image with its manifest', good)
    add('good_unknown_manifest_key', 'an extra manifest key is ignored', good, dict(gm, signed_by='me'))
    add('missing_file', 'the path does not exist (I1)', None, None, recipe={'missing': True}, unreadable=True)
    add('too_large', 'one byte more than the slot: refused before it is read (I1)', None, None,
        recipe={'zeros': APP_MAX + 1})
    add('slot_sized_zeros', 'exactly 0x500000 bytes of zeros: read, then not an image (I1 passes, I2 fails)', None,
        None, recipe={'zeros': APP_MAX})
    add('bad_magic', 'first byte 0xE8 (I2)', b'\xe8' + good[1:], gm)
    add('no_segments', 'segment count 0 (I2)', build_image(nseg=0), gm)
    add('seventeen_segments', 'segment count 17 (I2)', build_image(nseg=17), gm)
    add('segment_past_end', 'a segment longer than the file (I2)', build_image(truncate=300), gm)
    add('bad_checksum', 'the segment checksum is off by one bit (I2)', build_image(bad_checksum=True), gm)
    add('no_hash', 'hash_appended 0 (I2)', build_image(hash_appended=0), gm)
    add('bad_hash_field', 'hash_appended 2 (I2)', build_image(hash_appended=2), gm)
    add('bad_hash', 'the appended SHA-256 does not match (I2)', build_image(bad_hash=True), gm)
    add('trailing_bytes', 'four bytes after the image (I2)', build_image(trailing=b'\0\0\0\0'), gm)
    add('truncated_hash', 'the file ends inside the appended SHA-256 (I2)', good[:-5], gm)
    other_chip = build_image(chip_id=0x0D)
    add('other_chip', 'chip id 0x0d (ESP32-C6) (I3)', other_chip)
    add('flash_16mb', 'header flash size 16 MB (I4)', build_image(size_nib=4))
    add('flash_qio_80', 'header mode QIO, 80 MHz (I4: one refusal naming both)', build_image(mode=0, freq_nib=0xF))
    stock = build_image(desc=app_desc(project='smartKeyboard', version='0.13.4'))
    add('stock_project', "the vendor's project name (I5); its manifest as preflight would never write it", stock,
        manifest_for(stock))
    add('stock_no_manifest', 'the vendor image as it is, no manifest (I5, I7)', stock, None)
    v2 = build_image(desc=app_desc(version='0.3'))
    add('two_part_version', 'version "0.3" (I5)', v2)
    add('dev_version', 'version "0.3.0-dev" (I5)', build_image(desc=app_desc(version='0.3.0-dev')))
    zero_elf = build_image(desc=app_desc(elf=b'\0' * 32))
    add('no_build_id', 'the ELF SHA-256 is all zeros (I5)', zero_elf, manifest_for(zero_elf))
    short = build_image(segments=[(0x40000020, b'\x11' * 64), (0x4FF00000, b'\x22' * 64)])
    add('no_descriptor', 'no app descriptor in the first segment (I5); the manifest otherwise agrees', short,
        dict(gm, sha256=hashlib.sha256(short).hexdigest(), size=len(short)))
    test_build = build_image(extra_code=TEST_HOOK_MARK + b'abort link_task')
    add('test_build', "the crash-injection hook's text is in the image (I6)", test_build)
    add('no_manifest', 'no manifest next to the image (I7)', good, None)
    add('manifest_not_json', 'the manifest file is not a JSON object (I7)', good, None, manifest_text='{"v": 1,')
    add('manifest_v2', 'manifest v 2 (I7)', good, dict(gm, v=2))
    add('manifest_sha', "the manifest's SHA-256 is another image's (I7)", good, dict(gm, sha256=sha_of('other')))
    add('manifest_sha_upper', "the manifest's SHA-256 in upper case (I7: compared exactly)", good,
        dict(gm, sha256=gm['sha256'].upper()))
    add('manifest_size', "the manifest's size differs (I7)", good, dict(gm, size=len(good) + 16))
    add('manifest_version', "the manifest says 0.3.1 (I7)", good, dict(gm, version='0.3.1'))
    add('manifest_build_other', "the manifest's build is another ELF's (I7)", good,
        dict(gm, build='5d6e7f8091a2b3c4-hw'))
    add('manifest_build_malformed', "the manifest's build has no profile (I7)", good,
        dict(gm, build=gm['build'][:16]))
    add('manifest_profile_test', 'the build profile is test (I7, image_profile)', good,
        dict(gm, build=gm['build'][:16] + '-test'))
    add('manifest_profile_emu', 'the build profile is emu (I7, image_profile)', good,
        dict(gm, build=gm['build'][:16] + '-emu'))
    add('manifest_chip', "the manifest's chip id is 13 (I7)", good, dict(gm, chip_id=13))
    add('manifest_rev', "the manifest's revision range differs from the header's (I7)", good, dict(gm, rev_max=99))
    add('manifest_flash', "the manifest says 80 MHz (I7)", good, dict(gm, flash=dict(gm['flash'], freq_mhz=80)))
    add('manifest_no_proto', 'the manifest has no proto (I7; I8 skipped)', good, manifest_for(good, proto=None))
    add('manifest_three_fields', 'three fields differ: one refusal naming them in key order (I7)', good,
        dict(gm, version='0.4.0', size=1, flash=dict(gm['flash'], size_mb=16)))
    add('proto_2', 'the manifest says protocol 2 (I8)', good, dict(gm, proto=2))
    add('several', 'another chip, a 16 MB header and no manifest: three refusals in table order', build_image(
        chip_id=0x0D, size_nib=4), None)
    return {
        'constants': {'app_max': APP_MAX, 'chip_id': CHIP_ID_ESP32P4, 'flash': {'size_mb': 8, 'mode': 'dio',
                                                                                'freq_mhz': 40},
                      'proto': PROTO_MAJOR, 'test_hook_mark': TEST_HOOK_MARK.decode(),
                      'manifest_required': MANIFEST_REQUIRED, 'version_re': VERSION_RE.pattern,
                      'build_re': BUILD_RE.pattern, 'file_name': 'm80fw.bin'},
        'recipes': {'zeros': 'a file of that many zero bytes (write it to a temporary file; 5 MB)',
                    'missing': 'a path that does not exist'},
        'compare': 'tests compare `refusals` (kinds, in order), `manifest_fields` and `accepted`; `details` are '
                   'informative',
        'cases': cases,
    }


# ---- versions, the offer and the check (README I9, I11, K1-K4, "The route"; ipc.md FwCheck) ---------------------

def vt(v):
    return tuple(int(x) for x in v.split('.')) if isinstance(v, str) and VERSION_RE.match(v) else None


def normal_mac(serial):
    if not isinstance(serial, str):
        return None
    s = serial.replace(':', '').replace('-', '').lower()
    return s if HEX12.match(s) else None


def offer(bundled, kb):
    if bundled is None or kb is None or not kb['linked'] or kb['fw'] != 'm80fw':
        return 'none'
    iv, bv = vt(kb['fw_ver']), vt(bundled['version'])
    if iv is None or bv is None:
        return 'none'
    if bv > iv:
        return 'update'
    if bv < iv:
        return 'older'
    return 'up_to_date' if kb['build'] is not None and kb['build'] == bundled['build'] else 'same_version'


def offer_cases():
    B = {'version': '0.3.0', 'build': '1a2b3c4d5e6f7a8b-hw'}
    def kb(ver, build, linked=True, fw='m80fw'):
        return {'device_id': KB, 'linked': linked, 'fw': fw, 'fw_ver': ver, 'build': build, 'console': not linked,
                'recorded': True}
    rows = [
        ('newer', B, kb('0.2.0', 'e82efec393f8f089-hw')),
        ('same_build', B, kb('0.3.0', '1a2b3c4d5e6f7a8b-hw')),
        ('same_version_other_build', B, kb('0.3.0', '9f8e7d6c5b4a3928-hw')),
        ('same_version_build_unknown', B, kb('0.3.0', None)),
        ('older', B, kb('0.4.0', '5d6e7f8091a2b3c4-hw')),
        ('minor_and_patch_numeric', {'version': '0.10.0', 'build': '1a2b3c4d5e6f7a8b-hw'}, kb('0.9.12', None)),
        ('no_bundled', None, kb('0.2.0', 'e82efec393f8f089-hw')),
        ('no_keyboard', B, None),
        ('not_linked', B, kb('0.2.0', 'e82efec393f8f089-hw', linked=False)),
        ('not_linked_same_build', B, kb('0.3.0', '1a2b3c4d5e6f7a8b-hw', linked=False)),
        ('installed_unparsable', B, kb('0.2.0-dev', None)),
        ('not_m80fw', B, kb('0.13.4', None, fw='smartKeyboard')),
    ]
    return {'rule': 'none without a bundled image or a linked m80fw keyboard whose fw_ver parses; then by version '
                    '(numbers compared as integers); equal versions: up_to_date when the builds are equal, else '
                    'same_version (also when the installed build is unknown)',
            'cases': [{'name': n, 'bundled': b, 'keyboard': k, 'offer': offer(b, k)} for n, b, k in rows]}


def port(kind, serial=None, product=None, path=None):
    if kind == 'console':
        return {'path': path or CONSOLE_PATH, 'vid': 0x303A, 'pid': 0x1001, 'serial': serial,
                'product': 'USB JTAG/serial debug unit'}
    if kind == 'm80fw':
        return {'path': path or LINK_PATH, 'vid': 0x303A, 'pid': 0x4001, 'serial': serial or 'M80-' + KB.upper(),
                'product': M80FW_PRODUCT}
    if kind == 'stock':
        return {'path': path or LINK_PATH, 'vid': 0x303A, 'pid': 0x4001, 'serial': '123456',
                'product': product or 'Espressif Device'}
    if kind == 'matrix':
        return {'path': None, 'vid': KEYBOARD_VID, 'pid': 0x0080, 'serial': None, 'product': 'Mass 80'}
    raise ValueError(kind)


def check(inp):
    """README "The keyboard" K1-K4, I9, I11 and "The route". `inp`: source, image (None, or {version, build,
    rev_min, rev_max, refusals}), link (None or {fw, fw_ver, build, device_id}), ports, records ({id: {fw_ver,
    build, revision}}), recovery (a device id or None)."""
    src = inp['source']['kind']
    link, ports, records, recovery = inp['link'], inp['ports'], inp['records'], inp.get('recovery')
    consoles = [p for p in ports if (p['vid'], p['pid']) == CONSOLE_VID_PID]
    m80 = [p for p in ports if (p['vid'], p['pid']) == LINK_VID_PID and p['product'] == M80FW_PRODUCT]
    stock = [p for p in ports if (p['vid'], p['pid']) == LINK_VID_PID and (p['product'] or '').strip()
             and p['product'] != M80FW_PRODUCT]

    def from_record(dev, console):
        r = records.get(dev, {})
        return {'device_id': dev, 'linked': False, 'fw': 'm80fw' if dev in records else None,
                'fw_ver': r.get('fw_ver'), 'build': r.get('build'), 'console': console, 'recorded': dev in records}
    kb = None
    if link is not None:
        kb = {'device_id': link['device_id'], 'linked': True, 'fw': link['fw'], 'fw_ver': link['fw_ver'],
              'build': link['build'], 'console': bool(consoles), 'recorded': link['device_id'] in records}
    elif src == 'recovery' and recovery:
        kb = from_record(recovery, bool(consoles))
    elif len(consoles) == 1:
        mac = normal_mac(consoles[0]['serial'])
        if mac is not None:
            kb = from_record(mac, True) if mac in records else None
        elif recovery:
            kb = from_record(recovery, True)
        elif len(records) == 1:
            kb = from_record(next(iter(records)), True)
    refusals = []
    img = inp['image']
    if img is None:
        refusals.append({'bundled': 'no_bundled_image', 'recovery': 'no_recovery', 'previous': 'no_previous'}[src])
        return finish_check(inp, kb, refusals, None, None)
    refusals += img['refusals']
    kref = []
    if link is not None and link['fw'] != 'm80fw':
        kref.append('stock_firmware')
    elif stock:
        kref.append('stock_firmware')
    if len(m80) > 1:
        kref.append('two_keyboards')
    if len(consoles) > 1 or (link is not None and consoles):
        kref.append('two_consoles')
    if not kref and kb is None:
        kref.append('no_keyboard' if not consoles and link is None else 'unknown_keyboard')
    refusals += kref
    verdict = None
    if not kref:
        rev = records.get(kb['device_id'], {}).get('revision')
        if rev is not None and not img['rev_min'] <= rev <= img['rev_max']:
            refusals.append('image_revision')
        if src == 'recovery':
            verdict = 'reinstall'
        else:
            iv, nv = vt(kb['fw_ver']), vt(img['version'])
            if iv is None:
                verdict = 'reinstall'
            elif nv > iv:
                verdict = 'update'
            elif nv == iv:
                if kb['build'] is not None and kb['build'] == img['build']:
                    # amended 2026-11-15 (FU-DC5): without a link the keyboard's state is not known (safe mode, flash
                    # mode), so writing the same build again is allowed: verdict reinstall; linked it is refused
                    if link is None:
                        verdict = 'reinstall'
                    else:
                        refusals.append('same_build')
                else:
                    verdict = 'same_version'
            elif src == 'bundled':
                refusals.append('bundled_older')
            else:
                verdict = 'older'
    route = None
    if not refusals:
        if link is not None:
            route = 'command' if (vt(link['fw_ver']) or (0,)) >= FLASH_MODE_FROM else 'catch'
        elif len(consoles) == 1:
            route = 'console'
        else:
            route = 'catch'
    return finish_check(inp, kb, refusals, verdict, route)


def finish_check(inp, kb, refusals, verdict, route):
    notes = []
    if not refusals:
        if inp['source']['kind'] == 'file':
            notes.append('file_source')
        if verdict == 'older':
            notes += ['older', 'settings_may_reset']
        if verdict == 'same_version':
            notes.append('same_version')
        if route == 'catch':
            notes.append('catch_route')
    return {'verdict': 'refused' if refusals else verdict, 'route': route, 'refusals': refusals, 'notes': notes,
            'keyboard': kb}


IMG_030 = {'version': '0.3.0', 'build': '1a2b3c4d5e6f7a8b-hw', 'rev_min': 0, 'rev_max': 199, 'refusals': []}
IMG_020 = {'version': '0.2.0', 'build': 'e82efec393f8f089-hw', 'rev_min': 0, 'rev_max': 199, 'refusals': []}
IMG_040 = {'version': '0.4.0', 'build': '5d6e7f8091a2b3c4-hw', 'rev_min': 0, 'rev_max': 199, 'refusals': []}
LINK_020 = {'fw': 'm80fw', 'fw_ver': '0.2.0', 'build': 'e82efec393f8f089-hw', 'device_id': KB}
LINK_010 = {'fw': 'm80fw', 'fw_ver': '0.1.0', 'build': '0f1e2d3c4b5a6978-hw', 'device_id': KB}
LINK_030 = {'fw': 'm80fw', 'fw_ver': '0.3.0', 'build': '1a2b3c4d5e6f7a8b-hw', 'device_id': KB}
REC_020 = {KB: {'fw_ver': '0.2.0', 'build': 'e82efec393f8f089-hw', 'revision': 103}}
REC_030 = {KB: {'fw_ver': '0.3.0', 'build': '1a2b3c4d5e6f7a8b-hw', 'revision': 103}}
BUNDLED = {'kind': 'bundled'}
FILE = {'kind': 'file', 'path': USER_FILE}
RECOVERY = {'kind': 'recovery'}
PREVIOUS = {'kind': 'previous'}
LINKED_PORTS = [port('m80fw'), port('matrix')]


def check_inputs():
    two = dict(REC_020)
    two[OTHER] = {'fw_ver': '0.2.0', 'build': 'e82efec393f8f089-hw', 'revision': 103}
    return [
        ('update_command', 'linked m80fw 0.2.0, the bundled 0.3.0', BUNDLED, IMG_030, LINK_020, LINKED_PORTS, REC_020,
         None),
        ('update_no_revision_recorded', 'linked; no session with its ROM yet, so no revision recorded', BUNDLED,
         IMG_030, LINK_020, LINKED_PORTS, {KB: {'fw_ver': '0.2.0', 'build': 'e82efec393f8f089-hw',
                                                 'revision': None}}, None),
        ('update_catch_010', 'linked m80fw 0.1.0: its flash mode does not work', BUNDLED, IMG_030, LINK_010,
         LINKED_PORTS, {KB: {'fw_ver': '0.1.0', 'build': '0f1e2d3c4b5a6978-hw', 'revision': None}}, None),
        ('update_console_safe_mode', 'safe mode: the console with the MAC as serial, a record', BUNDLED, IMG_030,
         None, [port('console', KB_SERIAL), port('matrix')], REC_020, None),
        ('console_serial_not_mac_one_record', 'a console whose serial is not a MAC; one record', BUNDLED, IMG_030,
         None, [port('console', 'USB-JTAG'), port('matrix')], REC_020, None),
        ('console_serial_not_mac_two_records', 'the same with two records: which keyboard is unknown', BUNDLED,
         IMG_030, None, [port('console', None), port('matrix')], two, None),
        ('console_unknown_mac', 'a console whose MAC this computer never saw running m80fw', BUNDLED, IMG_030, None,
         [port('console', '0A:1B:2C:3D:4E:5F')], REC_020, None),
        ('same_build', 'the keyboard runs the bundled build', BUNDLED, IMG_030, LINK_030, LINKED_PORTS, REC_030,
         None),
        ('same_version_other_build', 'a file of the same version, another build', FILE,
         dict(IMG_030, build='9f8e7d6c5b4a3928-hw'), LINK_030, LINKED_PORTS, REC_030, None),
        ('bundled_older', "the app's firmware is older than the keyboard's", BUNDLED, IMG_030,
         dict(LINK_030, fw_ver='0.4.0', build='5d6e7f8091a2b3c4-hw'), LINKED_PORTS,
         {KB: {'fw_ver': '0.4.0', 'build': '5d6e7f8091a2b3c4-hw', 'revision': 103}}, None),
        ('file_newer', 'a newer file', FILE, IMG_040, LINK_020, LINKED_PORTS, REC_020, None),
        ('file_older', 'an older file: allowed with confirm.allow_older', FILE, IMG_020, LINK_030, LINKED_PORTS,
         REC_030, None),
        ('file_refused_by_image', 'a file without its manifest', FILE,
         dict(IMG_040, refusals=['manifest_missing']), LINK_020, LINKED_PORTS, REC_020, None),
        ('previous_put_back', 'put back 0.2.0 after 0.3.0 did not confirm', PREVIOUS, IMG_020, LINK_030,
         LINKED_PORTS, REC_030, None),
        ('previous_none', 'no previous image kept', PREVIOUS, None, LINK_030, LINKED_PORTS, REC_030, None),
        ('recovery_console', 'an interrupted write; the ROM console on the bus', RECOVERY, IMG_030, None,
         [port('console', KB_SERIAL), port('matrix')], REC_020, KB),
        ('recovery_catch', 'an interrupted write; no console now (the catch)', RECOVERY, IMG_030, None,
         [port('matrix')], REC_020, KB),
        ('recovery_after_stopped', '"Write it again" after a stopped result (unconfirmed): the last job\'s target '
         'again; the keyboard linked, running it', RECOVERY, IMG_030, LINK_030, LINKED_PORTS, REC_030, KB),
        ('recovery_none', 'nothing to recover', RECOVERY, None, LINK_020, LINKED_PORTS, REC_020, None),
        ('no_bundled', 'this service has no bundled image', BUNDLED, None, LINK_020, LINKED_PORTS, REC_020, None),
        ('stock_port', 'the stock firmware runs (its CDC port, product "Espressif Device")', BUNDLED, IMG_030, None,
         [port('stock'), port('matrix')], {}, None),
        ('two_keyboards', 'two m80fw link ports', BUNDLED, IMG_030, LINK_020,
         [port('m80fw'), port('m80fw', 'M80-0A1B2C3D4E5F', path='/dev/cu.usbmodem21301')], REC_020, None),
        ('two_consoles', 'two consoles, no link', BUNDLED, IMG_030, None,
         [port('console', KB_SERIAL), port('console', None, path='/dev/cu.usbmodem1101')], REC_020, None),
        ('linked_and_a_console', 'linked, and a console on the bus: another Espressif device', BUNDLED, IMG_030,
         LINK_020, LINKED_PORTS + [port('console', None, path='/dev/cu.usbmodem1101')], REC_020, None),
        ('no_keyboard', 'nothing on the bus', BUNDLED, IMG_030, None, [], REC_020, None),
        ('revision_outside', "the record's revision v1.3 is outside the image's v0.0-v0.99", BUNDLED,
         dict(IMG_030, rev_max=99), LINK_020, LINKED_PORTS, REC_020, None),
        ('safe_mode_same_build', 'safe mode (no link, the console), the record\'s build equals the bundled one: '
         'written again (FU-DC5)', BUNDLED, IMG_030, None, [port('console', KB_SERIAL), port('matrix')], REC_030, None),
        ('safe_mode_same_build_file', 'the same with a file of that build', FILE, IMG_030, None,
         [port('console', KB_SERIAL), port('matrix')], REC_030, None),
        ('safe_mode_newer_bundled', 'safe mode, the bundled image newer than the record (as update_console_safe_mode)',
         BUNDLED, IMG_030, None, [port('console', KB_SERIAL), port('matrix')], REC_020, None),
        ('linked_same_build', 'linked, running the bundled build: still refused (as same_build)', BUNDLED, IMG_030,
         LINK_030, LINKED_PORTS, REC_030, None),
        ('installed_version_unparsable', 'a development build reports 0.2.0-dev', BUNDLED, IMG_030,
         dict(LINK_020, fw_ver='0.2.0-dev', build=None), LINKED_PORTS,
         {KB: {'fw_ver': '0.2.0-dev', 'build': None, 'revision': 103}}, None),
    ]


def check_cases():
    out = []
    for name, what, src, img, link, ports, records, recovery in check_inputs():
        inp = {'source': src, 'image': img, 'link': link, 'ports': ports, 'records': records, 'recovery': recovery}
        res = check(inp)
        out.append({'name': name, 'what': what, 'input': inp, 'expected': {
            k: res[k] for k in ('verdict', 'route', 'refusals', 'notes', 'keyboard')}})
    return {'order': 'refusals: the source (no_bundled_image / no_recovery / no_previous, then nothing else), the '
                     'image (I1-I8, image_cases.json), the keyboard (K1-K3, then no_keyboard or unknown_keyboard; '
                     'with any of them I9 and I11 are skipped), I9 (image_revision against the record), I11 '
                     '(same_build, bundled_older; without a link an equal build is verdict reinstall, not '
                     'same_build: amended 2026-11-15, FU-DC5)',
            'cases': out}


# ---- the start (ipc.md "fw.start"; README "Who may start an update") -------------------------------------------

def start(case):
    """-> ("error", code, data) or ("job", {route, dry_run})."""
    p = case['params']
    for key, bad in (('route', 'route' in p and not p.get('dry_run')),
                     ('hold_s', 'hold_s' in p and not p.get('dry_run')),
                     ('hold_s', not 0 <= p.get('hold_s', 0) <= HOLD_S_MAX),
                     ('sha256', not HEX64.match(p['confirm']['sha256'])),
                     ('device_id', not HEX12.match(p['confirm']['device_id'])),
                     ('path', p['source']['kind'] == 'file' and not p['source']['path'].startswith('/'))):
        if bad:
            return {'error': {'code': -32602, 'message': 'invalid params: %s' % key, 'data': {'key': key}}}
    env = case['env']
    for kind in ('unavailable', 'busy', 'locked'):
        if env[kind]:
            return {'error': {'code': FW_REFUSED, 'message': ERROR_MESSAGE[kind], 'data': {'kind': kind}}}
    chk = check(case['check'])
    refusals = list(chk['refusals'])
    if not refusals:
        kb = chk['keyboard']
        if not case['confirm_matches']['sha256'] or p['confirm']['device_id'] != kb['device_id']:
            refusals.append('confirm_mismatch')
        if chk['verdict'] == 'older' and not p['confirm'].get('allow_older'):
            refusals.append('older')
    if refusals:
        return {'error': {'code': FW_REFUSED, 'data': {'kind': 'refused', 'refusals': refusals}}}
    route = 'catch' if p.get('route') == 'catch' else chk['route']
    return {'job': {'route': route, 'dry_run': bool(p.get('dry_run'))}}


def start_cases():
    base_check = {'source': BUNDLED, 'image': IMG_030, 'link': LINK_020, 'ports': LINKED_PORTS, 'records': REC_020,
                  'recovery': None}
    sha = sha_of('m80fw 0.3.0 1a2b3c4d5e6f7a8b-hw')
    ok = {'unavailable': False, 'busy': False, 'locked': False}

    def c(name, what, params=None, env=None, chk=None, sha_ok=True):
        params = params or {'source': BUNDLED, 'confirm': {'sha256': sha, 'device_id': KB}}
        return {'name': name, 'what': what, 'params': params, 'env': env or ok, 'check': chk or base_check,
                'confirm_matches': {'sha256': sha_ok}}
    rows = [
        c('ok', 'the bundled update, confirmed'),
        c('rehearsal_catch', 'a rehearsal forced through the catch, holding 30 s', {
            'source': BUNDLED, 'confirm': {'sha256': sha, 'device_id': KB}, 'dry_run': True, 'route': 'catch',
            'hold_s': 30}),
        c('hold_without_dry_run', 'hold_s is only for a rehearsal', {
            'source': BUNDLED, 'confirm': {'sha256': sha, 'device_id': KB}, 'hold_s': 30}),
        c('route_without_dry_run', 'route is only for a rehearsal', {
            'source': BUNDLED, 'confirm': {'sha256': sha, 'device_id': KB}, 'route': 'catch'}),
        c('hold_too_long', 'hold_s above 120', {
            'source': BUNDLED, 'confirm': {'sha256': sha, 'device_id': KB}, 'dry_run': True, 'hold_s': 121}),
        c('sha_prefix_only', 'an 8-digit SHA-256 prefix is not a confirmation', {
            'source': BUNDLED, 'confirm': {'sha256': sha[:8], 'device_id': KB}}),
        c('device_id_with_colons', 'the device id in another form', {
            'source': BUNDLED, 'confirm': {'sha256': sha, 'device_id': KB_SERIAL}}),
        c('relative_path', 'a relative file path', {
            'source': {'kind': 'file', 'path': 'm80fw.bin'}, 'confirm': {'sha256': sha, 'device_id': KB}}),
        c('unavailable', 'a service without FwEnv (inert)', env=dict(ok, unavailable=True)),
        c('busy', 'a job runs', env=dict(ok, busy=True)),
        c('locked', 'the computer is locked', env=dict(ok, locked=True)),
        c('busy_and_locked', 'busy wins over locked', env=dict(ok, busy=True, locked=True)),
        c('refused_by_check', 'the check refuses (same build)', chk=dict(base_check, link=LINK_030, records=REC_030)),
        c('sha_mismatch', 'the image changed since the check', sha_ok=False),
        c('device_mismatch', 'another keyboard is linked now', {
            'source': BUNDLED, 'confirm': {'sha256': sha, 'device_id': OTHER}}),
        c('older_without_consent', 'an older file without allow_older', {
            'source': FILE, 'confirm': {'sha256': sha, 'device_id': KB}},
          chk=dict(base_check, source=FILE, image=IMG_020, link=LINK_030, records=REC_030)),
        c('older_with_consent', 'the same with allow_older', {
            'source': FILE, 'confirm': {'sha256': sha, 'device_id': KB, 'allow_older': True}},
          chk=dict(base_check, source=FILE, image=IMG_020, link=LINK_030, records=REC_030)),
        c('safe_mode_same_build', 'safe mode, the keyboard\'s recorded build is the bundled one (FU-DC5)',
          chk=dict(base_check, link=None, ports=[port('console', KB_SERIAL), port('matrix')], records=REC_030)),
        c('recovery_catch', 'the recovery of an interrupted write, no console now', {
            'source': RECOVERY, 'confirm': {'sha256': sha, 'device_id': KB}},
          chk=dict(base_check, source=RECOVERY, link=None, ports=[port('matrix')], recovery=KB)),
    ]
    out = []
    for row in rows:
        out.append(dict(row, expected=start(row)))
    return {'order': 'params (-32602, data.key: route, hold_s, sha256, device_id, path), then unavailable, busy, '
                     'locked (-32010 with that data.kind), then the check\'s refusals, then confirm_mismatch, then '
                     'older (without allow_older), all as one -32010 "refused" listing them; else the job (route '
                     '"catch" when the rehearsal asks for it)',
            'cases': out}


# ---- the device after sync (README K5-K13, I9, I10) -------------------------------------------------------------

VENDOR_TABLE = [{'label': 'nvs', 'type': 1, 'subtype': 2, 'offset': 0x9000, 'size': 0x6000},
                {'label': 'phy_init', 'type': 1, 'subtype': 1, 'offset': 0xF000, 'size': 0x1000},
                {'label': 'factory', 'type': 0, 'subtype': 0, 'offset': 0x10000, 'size': 0x500000},
                {'label': 'storage', 'type': 1, 'subtype': 0x82, 'offset': 0x510000, 'size': 0x100000},
                {'label': 'coredump', 'type': 1, 'subtype': 3, 'offset': 0x610000, 'size': 0x10000}]


def device_check(c):
    """-> {"refusals", "opened", "read_flash", "previous_read", "may_write", "after"}."""
    exp = c['expect']
    mac = normal_mac(c['console_serial'])
    if mac is not None and mac != exp['mac']:
        return {'refusals': ['console_other'], 'opened': False, 'read_flash': False, 'previous_read': False,
                'may_write': False, 'after': 'not opened'}
    ch, sec = c['chip'], c['chip']['security']
    out = []
    if ch['chip'] != 'ESP32-P4' or sec['chip_id'] not in (None, CHIP_ID_ESP32P4):
        out.append('device_chip')
    if normal_mac(ch['mac']) != exp['mac']:
        out.append('device_mac')
    if ch['revision'] is None or (exp['record_revision'] is not None and ch['revision'] != exp['record_revision']):
        out.append('device_revision')
    if ch['flash_size'] != FLASH_SIZE:
        out.append('device_flash_size')
    if sec['flags'] != 0 or sec['flash_crypt_cnt'] != 0:
        out.append('device_security')
    if out:
        return {'refusals': out, 'opened': True, 'read_flash': False, 'previous_read': False, 'may_write': False,
                'after': 'hard reset'}
    if not c['boot_region_vendor']:
        out.append('boot_region')
    table = VENDOR_TABLE if c['partition_table'] == 'vendor' else c['partition_table']
    factory = [p for p in table if p['type'] == 0 and p['subtype'] == 0 and p['offset'] == APP_OFFSET]
    overlap = [p for p in table if p not in factory and p['offset'] < APP_OFFSET + APP_MAX
               and p['offset'] + p['size'] > APP_OFFSET]
    if not factory or factory[0]['size'] != APP_MAX or overlap:
        out.append('partition_table')
    if out:
        return {'refusals': out, 'opened': True, 'read_flash': True, 'previous_read': False, 'may_write': False,
                'after': 'hard reset'}
    img = c['image']
    if not img['rev_min'] <= ch['revision'] <= img['rev_max']:
        out.append('image_revision')
    if img['size'] > factory[0]['size']:
        out.append('image_too_large')
    inst = c['installed']
    if inst == 'stock':
        out.append('installed_stock')
    elif inst in ('garbage', 'other_project') and c['source'] not in ('recovery', 'previous'):
        out.append('installed_unknown')
    if out:
        return {'refusals': out, 'opened': True, 'read_flash': True, 'previous_read': False, 'may_write': False,
                'after': 'hard reset'}
    prev = inst == 'm80fw' and c['installed_build_known'] and not c['installed_is_target']
    return {'refusals': [], 'opened': True, 'read_flash': True, 'previous_read': prev, 'may_write': not c['dry_run'],
            'after': 'hard reset' if c['dry_run'] else 'write'}


def device_cases():
    unit = {'chip': 'ESP32-P4', 'revision': 103, 'mac': 'a1:b2:c3:d4:e5:f6', 'flash_size': FLASH_SIZE,
            'security': {'flags': 0, 'flash_crypt_cnt': 0, 'chip_id': 18}}
    base = {'source': 'bundled', 'dry_run': False, 'console_serial': KB_SERIAL,
            'expect': {'mac': KB, 'record_revision': 103}, 'chip': unit, 'boot_region_vendor': True,
            'partition_table': 'vendor', 'installed': 'm80fw', 'installed_build_known': True,
            'installed_is_target': False, 'image': {'rev_min': 0, 'rev_max': 199, 'size': 1123456}}

    def c(name, what, **over):
        d = json.loads(json.dumps(base))
        for k, v in over.items():
            if k == 'chip':
                d['chip'].update(v)
            elif k == 'security':
                d['chip']['security'].update(v)
            else:
                d[k] = v
        return dict({'name': name, 'what': what}, **d)
    rows = [
        c('healthy', 'the unit as it is: write'),
        c('rehearsal', 'the same in a rehearsal: no write, a hard reset', dry_run=True),
        c('first_time_no_record', 'no record revision yet', expect={'mac': KB, 'record_revision': None}),
        c('serial_absent', 'the platform reports no serial: K5 skipped', console_serial=None),
        c('serial_not_mac', 'a serial that is not a MAC: K5 skipped', console_serial='USB-JTAG'),
        c('console_other', "the console's serial is another MAC: not opened", console_serial='0A:1B:2C:3D:4E:5F'),
        c('other_chip', 'an ESP32-S3', chip={'chip': 'ESP32-S3'}, security={'chip_id': 9}),
        c('mac_differs', 'another keyboard', chip={'mac': '0a:1b:2c:3d:4e:5f'}),
        c('revision_unknown', 'revision unreadable (espflash would pick the rev-3 stub)', chip={'revision': None}),
        c('revision_differs', 'revision v1.0 where the record says v1.3', chip={'revision': 100}),
        c('flash_16mb', '16 MB flash', chip={'flash_size': 16 << 20}),
        c('secure_boot', 'secure boot on', security={'flags': 1}),
        c('flash_encryption', 'flash encryption on', security={'flash_crypt_cnt': 1}),
        c('several_chip_facts', 'another MAC and 16 MB: all of K6-K10 listed, then stop',
          chip={'mac': '0a:1b:2c:3d:4e:5f', 'flash_size': 16 << 20}),
        c('boot_region', "the bootloader is not the vendor's", boot_region_vendor=False),
        c('table_factory_smaller', 'factory is 3 MB',
          partition_table=[dict(p, size=0x300000) if p['label'] == 'factory' else p for p in VENDOR_TABLE]),
        c('table_ota', 'an A/B table: ota_0 at 0x10000, no factory',
          partition_table=[{'label': 'ota_0', 'type': 0, 'subtype': 0x10, 'offset': 0x10000, 'size': 0x300000}]),
        c('boot_and_table', 'both differ: two refusals', boot_region_vendor=False, partition_table=[]),
        c('image_revision', 'the image needs v2.0 or later', image={'rev_min': 200, 'rev_max': 299,
                                                                     'size': 1123456}),
        c('installed_stock', 'the stock app is in the slot', installed='stock'),
        c('installed_garbage_bundled', 'a slot that does not parse, for a normal update', installed='garbage'),
        c('installed_garbage_recovery', 'the same for a recovery: accepted', installed='garbage', source='recovery'),
        c('installed_other_project_previous', 'another project, putting back the previous: accepted',
          installed='other_project', source='previous'),
        c('installed_stock_recovery', 'stock in the slot during a recovery: refused', installed='stock',
          source='recovery'),
        c('installed_unconfirmable_build', 'm80fw whose build neither the link nor the record confirms: not kept',
          installed_build_known=False),
        c('installed_is_target', 'the slot already holds the target image: nothing kept as previous',
          installed_is_target=True),
    ]
    return {'order': 'K5 before the port is opened (then stop); after sync K6, K7, K8, K9, K10 (all evaluated, then '
                     'stop if any failed: no flash is read); K11, K12 from the boot region read (then stop); I9, I10, '
                     'K13. Every refusal after sync ends with a hard reset',
            'vendor_partition_table': VENDOR_TABLE,
            'cases': [dict(r, expected=device_check(r)) for r in rows]}


# ---- images, keyboards, status objects (ipc.md §1) --------------------------------------------------------------

def image_info(source, version, build, size, built, path=None):
    return {'source': source, 'project': 'm80fw', 'version': version, 'build': build,
            'sha256': sha_of('m80fw %s %s' % (version, build)), 'size': size, 'idf': 'v5.5.1', 'built': built,
            'path': path}


BUNDLED_030 = image_info('bundled', '0.3.0', '1a2b3c4d5e6f7a8b-hw', 1123456, 'Nov 14 2026 09:32:00')
PREV_020 = image_info('previous', '0.2.0', 'e82efec393f8f089-hw', 1098752, 'Nov 13 2026 18:05:12')
FILE_040 = image_info('file', '0.4.0', '5d6e7f8091a2b3c4-hw', 1150976, 'Nov 15 2026 08:40:03', USER_FILE)
RECOVERY_030 = dict(BUNDLED_030, source='recovery')
PREV_010 = image_info('previous', '0.1.0', '0f1e2d3c4b5a6978-hw', 1015808, 'Nov 12 2026 21:14:55')


def keyboard(linked, ver='0.2.0', build='e82efec393f8f089-hw', console=False, recorded=True, dev=KB, fw='m80fw'):
    return {'device_id': dev, 'linked': linked, 'fw': fw, 'fw_ver': ver, 'build': build, 'console': console,
            'recorded': recorded}


def job(job_id=7, stage='preparing', t=0, started=0, source='bundled', target=BUNDLED_030, route=None,
        frm=('0.2.0', 'e82efec393f8f089-hw'), progress=None, waiting_for=None, attempt=0, retry_reason=None,
        result=None, dry_run=False):
    return {'job_id': job_id, 'dry_run': dry_run, 'source': source, 'target': target, 'device_id': KB,
            'from': {'fw_ver': frm[0], 'build': frm[1]} if frm else None, 'route': route, 'stage': stage,
            'since_ms': T0 + t, 'started_ms': T0 + started, 'progress': progress, 'waiting_for': waiting_for,
            'attempt': attempt, 'cancellable': stage in CANCELLABLE, 'retry_reason': retry_reason, 'result': result}


def result(outcome, rsn, t, refusals=None):
    assert REASON[rsn['kind']][2] == outcome, (outcome, rsn['kind'])
    return {'outcome': outcome, 'code': CODE[outcome], 'written': WRITTEN[outcome], 'reason': rsn,
            'refusals': refusals or [], 'ended_ms': T0 + t}


def status(job_=None, kb=None, previous=None, bundled=BUNDLED_030, recovery=None):
    return {'v': 1, 'job': job_, 'recovery': recovery, 'bundled': bundled, 'previous': previous, 'keyboard': kb,
            'offer': offer(bundled, kb)}


def recovery_obj(t, job_id=7, stage='writing', image=RECOVERY_030):
    return {'device_id': KB, 'job_id': job_id, 'since_ms': T0 + t, 'stage': stage, 'image': image}


# ---- the job's notifications (README "The job"; ipc.md topic fw) -------------------------------------------------

class Seq:
    """One scenario: the `fw` notifications in order, each with the cause that produced it."""

    def __init__(self, name, what):
        self.name, self.what, self.items, self.calls = name, what, [], []

    def call(self, t, method, params, result=None, result_file=None):
        c = {'t_ms': t, 'method': method, 'params': params}
        if result_file is not None:
            c['result_file'] = result_file
        else:
            c['result'] = result
        self.calls.append(c)

    def note(self, t, cause, st, progress_only=False, problems=None):
        e = {'t_ms': t, 'cause': cause, 'progress_only': progress_only, 'params': st}
        if problems is not None:
            e['problems'] = problems
        self.items.append(e)

    def file(self):
        return {'what': self.what, 'calls': self.calls, 'notifications': self.items}


def seq_command_update():
    s = Seq('command_update', 'm80fw 0.2.0 linked, the bundled 0.3.0, route command, updated and confirmed')
    linked = keyboard(True)
    s.note(0, 'subscribe', status(None, linked))
    sha = BUNDLED_030['sha256']
    s.call(4000, 'fw.check', {'source': BUNDLED}, result_file='ipc_fw_check_update_command.json')
    s.call(5000, 'fw.start', {'source': BUNDLED, 'confirm': {'sha256': sha, 'device_id': KB}}, {'job_id': 7})
    J = dict(started=5000, route=None)
    s.note(5000, 'fw.start', status(job(stage='preparing', t=5000, **J), linked))
    J['route'] = 'command'
    s.note(5300, 'stage: REBOOT bootloader sent through the held link', status(job(stage='entering', t=5300, **J),
                                                                               linked))
    unlinked = keyboard(False)
    s.note(5600, 'the session ended (the keyboard dropped USB)', status(job(stage='entering', t=5300, **J), unlinked))
    cons = keyboard(False, console=True)
    s.note(9400, 'the console appeared', status(job(stage='entering', t=5300, **J), cons))
    s.note(15400, 'settled 6 s: opened, reset into the downloader', status(job(stage='connecting', t=15400, **J), cons))
    s.note(16600, 'synced, watchdogs off, stub loaded', status(job(stage='checking', t=16600, **J), cons))
    s.note(17000, 'reading the installed app (the previous image)', status(job(
        stage='checking', t=16600, progress={'done': 0, 'total': 1098752}, **J), cons), progress_only=True)
    s.note(23500, 'read', status(job(stage='checking', t=16600, progress={'done': 1098752, 'total': 1098752}, **J),
                                 cons, PREV_020), progress_only=False)
    t = 23600
    jb = dict(J, t_w=t)
    for frac, dt in ((0, 0), (0.5, 4000), (1, 4000)):
        t += dt
        s.note(t, 'progress' if frac else 'stage: journal "writing", the write starts', status(job(
            stage='writing', t=jb['t_w'], progress={'done': int(1123456 * frac), 'total': 1123456}, **J), cons,
            PREV_020), progress_only=bool(frac))
    tv = t + 200
    for frac, dt in ((0, 200), (0.5, 3600), (1, 3600)):
        t += dt
        s.note(t, 'progress' if frac else 'stage: journal "verifying" (MD5, then the read-back)', status(job(
            stage='verifying', t=tv, progress={'done': int(1123456 * frac), 'total': 1123456}, **J), cons,
            PREV_020), progress_only=bool(frac))
    t += 300
    s.note(t, 'stage: journal "written", hard reset, console closed, hold released', status(job(
        stage='restarting', t=t, **J), unlinked, PREV_020))
    t_link = t + 3800
    new = keyboard(True, '0.3.0', '1a2b3c4d5e6f7a8b-hw')
    s.note(t_link, 'linked: m80fw 0.3.0, INFO build equal', status(job(stage='confirming', t=t_link, **J), new,
                                                                   PREV_020))
    t_ok = t_link + 30400
    s.note(t_ok, 'INFO boot_count 0: confirmed', status(job(stage='finished', t=t_ok, result=result(
        'updated', reason('updated', None, version='0.3.0'), t_ok), **J), new, PREV_020), problems=[])
    s.call(t_ok + 5000, 'fw.dismiss', {'job_id': 7}, status(None, new, PREV_020))
    s.note(t_ok + 5000, 'fw.dismiss', status(None, new, PREV_020))
    return s


def seq_catch_lost_race():
    s = Seq('catch_lost_race', 'm80fw 0.1.0 linked (its flash mode does not work): the catch, lost once, then '
                               'caught; updated to the bundled 0.3.0')
    frm = ('0.1.0', '0f1e2d3c4b5a6978-hw')
    linked = keyboard(True, *frm)
    s.note(0, 'subscribe', status(None, linked))
    sha = BUNDLED_030['sha256']
    s.call(5000, 'fw.start', {'source': BUNDLED, 'confirm': {'sha256': sha, 'device_id': KB}}, {'job_id': 8})
    J = dict(job_id=8, started=5000, frm=frm, route=None)
    s.note(5000, 'fw.start', status(job(stage='preparing', t=5000, **J), linked))
    J['route'] = 'catch'
    gone = keyboard(False, *frm, recorded=True)
    s.note(5300, 'stage: the link held; the keyboard is on the bus', status(job(
        stage='catch', t=5300, waiting_for='unplug', attempt=1, **J), linked))
    s.note(9800, 'unplugged (no 303a:*, no 4d57:*)', status(job(stage='catch', t=5300, waiting_for='plug_in',
                                                                attempt=1, **J), gone))
    lost = reason('catch_lost_race', 'the console was gone 412 ms after it appeared, before the reset took')
    s.note(13100, 'the console appeared and left before the reset took: m80fw won', status(job(
        stage='catch', t=5300, waiting_for='retry', attempt=1, retry_reason=lost, **J), keyboard(
        False, *frm, recorded=True)))
    s.call(20000, 'fw.retry', {'job_id': 8}, result_file='ipc_fw_retry.json')
    s.note(20000, 'fw.retry: the keyboard runs (held link), so "Unplug"', status(job(
        stage='catch', t=5300, waiting_for='unplug', attempt=2, **J), gone))
    s.note(23500, 'unplugged', status(job(stage='catch', t=5300, waiting_for='plug_in', attempt=2, **J), gone))
    cons = keyboard(False, *frm, console=True, recorded=True)
    s.note(26200, 'the console appeared; reset sent 216 ms later; synced', status(job(
        stage='connecting', t=26200, attempt=2, **J), cons))
    s.note(26900, 'watchdogs off, stub loaded', status(job(stage='checking', t=26900, attempt=2, **J), cons))
    s.note(33000, 'the previous image read', status(job(stage='checking', t=26900, attempt=2, progress={
        'done': 1015808, 'total': 1015808}, **J), cons, PREV_010))
    t = 33100
    for frac, dt in ((0, 0), (1, 8000)):
        t += dt
        s.note(t, 'progress' if frac else 'stage: writing', status(job(stage='writing', t=33100, attempt=2, progress={
            'done': int(1123456 * frac), 'total': 1123456}, **J), cons, PREV_010), progress_only=bool(frac))
    tv = t + 200
    for frac, dt in ((0, 200), (1, 7200)):
        t += dt
        s.note(t, 'progress' if frac else 'stage: verifying', status(job(stage='verifying', t=tv, attempt=2, progress={
            'done': int(1123456 * frac), 'total': 1123456}, **J), cons, PREV_010), progress_only=bool(frac))
    t += 300
    s.note(t, 'stage: hard reset, hold released', status(job(stage='restarting', t=t, attempt=2, **J), gone,
                                                         PREV_010))
    t2 = t + 4100
    new = keyboard(True, '0.3.0', '1a2b3c4d5e6f7a8b-hw')
    s.note(t2, 'linked: 0.3.0', status(job(stage='confirming', t=t2, attempt=2, **J), new, PREV_010))
    t3 = t2 + 30300
    s.note(t3, 'confirmed', status(job(stage='finished', t=t3, attempt=2, result=result(
        'updated', reason('updated', None, version='0.3.0'), t3), **J), new, PREV_010), problems=[])
    return s


def seq_write_interrupted():
    s = Seq('write_interrupted', 'route command; the cable is pulled while writing; the slot does not start; the '
                                 'recovery through the console (job 8) writes it again')
    linked = keyboard(True)
    s.note(0, 'subscribe', status(None, linked))
    sha = BUNDLED_030['sha256']
    s.call(5000, 'fw.start', {'source': BUNDLED, 'confirm': {'sha256': sha, 'device_id': KB}}, {'job_id': 7})
    J = dict(started=5000, route='command')
    cons = keyboard(False, console=True)
    s.note(5000, 'fw.start', status(job(stage='preparing', t=5000, route=None, started=5000), linked))
    s.note(5300, 'stage: entering', status(job(stage='entering', t=5300, **J), linked))
    s.note(15400, 'console settled', status(job(stage='connecting', t=15400, **J), cons))
    s.note(16600, 'checking', status(job(stage='checking', t=16600, **J), cons))
    s.note(23500, 'previous image read', status(job(stage='checking', t=16600, progress={
        'done': 1098752, 'total': 1098752}, **J), cons, PREV_020))
    s.note(23600, 'stage: writing', status(job(stage='writing', t=23600, progress={'done': 0, 'total': 1123456},
                                               **J), cons, PREV_020))
    s.note(27600, 'progress', status(job(stage='writing', t=23600, progress={'done': 561728, 'total': 1123456}, **J),
                                     cons, PREV_020), progress_only=True)
    gone = keyboard(False)
    rsn = reason('write_lost', 'connection lost: Device not configured (os error 6)')
    s.note(28100, 'the cable was pulled: the handle failed', status(job(stage='finished', t=28100, result=result(
        'write_interrupted', rsn, 28100), **J), gone, PREV_020, recovery=recovery_obj(28100)),
           problems=['fw.recovery'])
    back = keyboard(False, console=True)
    s.note(41000, 'plugged in again: the ROM console stays on the bus (the slot does not start; unproven, FU-H9)',
           status(job(stage='finished', t=28100, result=result('write_interrupted', rsn, 28100), **J), back, PREV_020,
                  recovery=recovery_obj(28100)), problems=['fw.recovery'])
    s.call(45000, 'fw.check', {'source': RECOVERY}, result_file='ipc_fw_check_reinstall_recovery_console.json')
    s.call(46000, 'fw.start', {'source': RECOVERY, 'confirm': {'sha256': sha, 'device_id': KB}}, {'job_id': 8})
    R = dict(job_id=8, started=46000, source='recovery', target=RECOVERY_030, route=None, frm=None)
    rec = recovery_obj(28100)
    s.note(46000, 'fw.start (recovery): the new job replaces the finished one', status(job(
        stage='preparing', t=46000, **R), back, PREV_020, recovery=rec))
    R['route'] = 'console'
    s.note(46200, 'stage: entering (the console is there; settle 6 s)', status(job(stage='entering', t=46200, **R),
                                                                               back, PREV_020, recovery=rec))
    s.note(52200, 'settled; opened; reset; synced', status(job(stage='connecting', t=52200, **R), back, PREV_020,
                                                           recovery=rec))
    s.note(53300, 'checking: the slot does not parse (accepted for a recovery); no previous image read', status(job(
        stage='checking', t=53300, **R), back, PREV_020, recovery=rec))
    s.note(53900, 'stage: writing', status(job(stage='writing', t=53900, progress={'done': 0, 'total': 1123456}, **R),
                                           back, PREV_020, recovery=rec))
    s.note(61900, 'progress', status(job(stage='writing', t=53900, progress={'done': 1123456, 'total': 1123456},
                                         **R), back, PREV_020, recovery=rec), progress_only=True)
    s.note(62100, 'stage: verifying', status(job(stage='verifying', t=62100, progress={'done': 0, 'total': 1123456},
                                                 **R), back, PREV_020, recovery=rec))
    s.note(69300, 'verified: fw.recovery cleared, recovery null', status(job(
        stage='verifying', t=62100, progress={'done': 1123456, 'total': 1123456}, **R), back, PREV_020),
        progress_only=False, problems=[])
    s.note(69600, 'stage: restarting', status(job(stage='restarting', t=69600, **R), gone, PREV_020), problems=[])
    new = keyboard(True, '0.3.0', '1a2b3c4d5e6f7a8b-hw')
    s.note(73400, 'linked: 0.3.0', status(job(stage='confirming', t=73400, **R), new, PREV_020), problems=[])
    s.note(103800, 'confirmed', status(job(stage='finished', t=103800, result=result(
        'updated', reason('updated', None, version='0.3.0'), 103800), **R), new, PREV_020), problems=[])
    return s


SEQUENCES = [seq_command_update, seq_catch_lost_race, seq_write_interrupted]


# ---- single statuses (ipc_fw_status_*.json) --------------------------------------------------------------------

def statuses():
    linked = keyboard(True)
    cons = keyboard(False, console=True)
    gone = keyboard(False)
    new = keyboard(True, '0.3.0', '1a2b3c4d5e6f7a8b-hw')
    J = dict(started=5000, route='command')
    out = {
        'idle_update': status(None, linked),
        'idle_up_to_date': status(None, new, PREV_020),
        'idle_same_version': status(None, keyboard(True, '0.3.0', '9f8e7d6c5b4a3928-hw')),
        'idle_older': status(None, keyboard(True, '0.4.0', '5d6e7f8091a2b3c4-hw')),
        'idle_no_bundled_image': status(None, linked, bundled=None),
        'idle_no_keyboard': status(None, None),
        'idle_safe_mode': status(None, cons),
        'preparing': status(job(stage='preparing', t=5000, started=5000), linked),
        'entering': status(job(stage='entering', t=5300, **J), gone),
        'catch_unplug': status(job(stage='catch', t=5300, started=5000, route='catch', waiting_for='unplug',
                                   attempt=1), linked),
        'catch_plug_in': status(job(stage='catch', t=5300, started=5000, route='catch', waiting_for='plug_in',
                                    attempt=1), gone),
        'catch_retry_never_appeared': status(job(stage='catch', t=5300, started=5000, route='catch',
                                                 waiting_for='retry', attempt=1, retry_reason=reason(
                                                     'catch_never_appeared', 'no console within 60 s')), gone),
        'catch_retry_sync_failed': status(job(stage='catch', t=5300, started=5000, route='catch', waiting_for='retry',
                                              attempt=2, retry_reason=reason(
                                                  'catch_sync_failed', 'reset sent 221 ms after the console appeared; '
                                                  'no answer to SYNC')), gone),
        'catch_retry_still_plugged': status(job(stage='catch', t=5300, started=5000, route='catch',
                                                waiting_for='retry', attempt=1, retry_reason=reason(
                                                    'catch_still_plugged', 'still on the bus after 120 s')), linked),
        'connecting': status(job(stage='connecting', t=15400, **J), cons),
        'checking': status(job(stage='checking', t=16600, progress={'done': 0, 'total': 1098752}, **J), cons),
        'writing': status(job(stage='writing', t=23600, progress={'done': 561728, 'total': 1123456}, **J), cons,
                          PREV_020),
        'verifying': status(job(stage='verifying', t=31800, progress={'done': 561728, 'total': 1123456}, **J), cons,
                            PREV_020),
        'restarting': status(job(stage='restarting', t=39200, **J), gone, PREV_020),
        'restarting_replug': status(job(stage='restarting', t=39200, waiting_for='replug', **J), gone, PREV_020),
        'confirming': status(job(stage='confirming', t=43000, **J), new, PREV_020),
        'updated': status(job(stage='finished', t=73400, result=result(
            'updated', reason('updated', None, version='0.3.0'), 73400), **J), new, PREV_020),
        'rehearsed': status(job(job_id=9, stage='finished', t=26000, dry_run=True, result=result(
            'rehearsed', reason('rehearsed'), 26000), **J), linked, PREV_020),
        'refused_device_mac': status(job(stage='finished', t=16900, result=result(
            'refused', reason('device_mac', 'device MAC 0a1b2c3d4e5f, expected a1b2c3d4e5f6'), 16900, [
                reason('device_mac', 'device MAC 0a1b2c3d4e5f, expected a1b2c3d4e5f6')]), **J), linked),
        'refused_boot_region': status(job(stage='finished', t=17400, result=result(
            'refused', reason('boot_region', 'SHA-256 of 0x2000..0x9000 is 3f2a..., not the vendor\'s'), 17400, [
                reason('boot_region', 'SHA-256 of 0x2000..0x9000 is 3f2a..., not the vendor\'s')]), **J), linked),
        'not_flashed_cancelled': status(job(stage='finished', t=17000, result=result(
            'not_flashed', reason('cancelled'), 17000), **J), linked),
        'not_flashed_cancelled_in_flash_mode': status(job(stage='finished', t=8000, result=result(
            'not_flashed', reason('cancelled_in_flash_mode'), 8000), **J), cons),
        'not_flashed_port_busy': status(job(stage='finished', t=15500, result=result(
            'not_flashed', reason('port_busy', '/dev/cu.usbmodem21401: Resource busy (os error 16)'), 15500), **J),
            cons),
        'not_flashed_timed_out': status(job(stage='finished', t=613100, started=5000, route='catch', attempt=1,
                                            result=result('not_flashed', reason('timed_out'), 613100)), linked),
        'write_interrupted_verify_failed': status(job(stage='finished', t=39000, result=result(
            'write_interrupted', reason('verify_failed', 'read-back differs at 0x5c000 (twice)'), 39000), **J), cons,
            PREV_020, recovery=recovery_obj(39000, stage='verifying')),
        'stopped_not_started': status(job(stage='finished', t=129200, result=result(
            'stopped', reason('not_started', 'no link within 30 s, nor 60 s after the replug request'), 129200),
            **J), gone, PREV_020),
        'stopped_other_build': status(job(stage='finished', t=43000, result=result(
            'stopped', reason('other_build', None, build='9f8e7d6c5b4a3928-hw', expected='1a2b3c4d5e6f7a8b-hw'),
            43000), **J), keyboard(True, '0.3.0', '9f8e7d6c5b4a3928-hw'), PREV_020),
        'stopped_unconfirmed': status(job(stage='finished', t=61000, result=result(
            'stopped', reason('unconfirmed', 'a new boot_id 18 s after the link', previous='0.2.0'), 61000), **J),
            new, PREV_020),
        'stopped_unconfirmed_no_previous': status(job(stage='finished', t=61000, result=result(
            'stopped', reason('unconfirmed_no_previous', 'boot_count 2 after 45 s'), 61000), **J), new),
        'recovery_at_start': status(job(stage='finished', t=600000, route='command', started=5000, result=result(
            'write_interrupted', reason('ended_while_writing', 'the journal said "writing" at start'), 600000)),
            gone, PREV_020, recovery=recovery_obj(600000)),
    }
    return out


# ---- the check, start, cancel, retry, dismiss, errors as IPC files ---------------------------------------------

def fwcheck(source, image, chk):
    return {'source': source, 'image': image,
            'keyboard': chk['keyboard'], 'verdict': chk['verdict'], 'route': chk['route'],
            'refusals': chk['reason_objs'], 'notes': chk['notes']}


def check_ipc_files():
    by_name = {c[0]: c for c in check_inputs()}
    images = {'update_command': BUNDLED_030, 'update_catch_010': BUNDLED_030, 'update_console_safe_mode': BUNDLED_030,
              'same_version_other_build': dict(BUNDLED_030, source='file', build='9f8e7d6c5b4a3928-hw',
                                               sha256=sha_of('m80fw 0.3.0 9f8e7d6c5b4a3928-hw'), path=USER_FILE),
              'file_older': dict(PREV_020, source='file', path=USER_FILE), 'previous_put_back': PREV_020,
              'recovery_console': RECOVERY_030, 'same_build': BUNDLED_030, 'stock_port': BUNDLED_030,
              'file_refused_by_image': None, 'two_consoles': BUNDLED_030, 'console_unknown_mac': BUNDLED_030,
              'bundled_older': BUNDLED_030, 'safe_mode_same_build': BUNDLED_030}
    texts = {
        'manifest_missing': lambda: reason('manifest_missing', 'm80fw.bin.json not found', name='m80fw.bin'),
        'same_build': lambda: reason('same_build'),
        'bundled_older': lambda: reason('bundled_older', None, version='0.3.0', installed='0.4.0'),
        'stock_firmware': lambda: reason('stock_firmware', '/dev/cu.usbmodem21401 303a:4001 "Espressif Device"'),
        'two_consoles': lambda: reason('two_consoles', '/dev/cu.usbmodem21401, /dev/cu.usbmodem1101'),
        'unknown_keyboard': lambda: reason('unknown_keyboard', 'console serial 0A:1B:2C:3D:4E:5F: no record'),
    }
    out = {}
    names = {'update_command': 'update_command', 'update_catch_010': 'update_catch',
             'update_console_safe_mode': 'update_console', 'same_version_other_build': 'same_version_file',
             'file_older': 'older_file', 'previous_put_back': 'older_previous',
             'recovery_console': 'reinstall_recovery_console', 'same_build': 'refused_same_build',
             'bundled_older': 'refused_bundled_older', 'stock_port': 'refused_stock',
             'file_refused_by_image': 'refused_manifest_missing', 'two_consoles': 'refused_two_consoles',
             'console_unknown_mac': 'refused_unknown_keyboard',
             'safe_mode_same_build': 'reinstall_safe_mode_same_build'}
    for key, fname in names.items():
        name, _what, src, img, link, ports, records, recovery = by_name[key]
        chk = check({'source': src, 'image': img, 'link': link, 'ports': ports, 'records': records,
                     'recovery': recovery})
        chk['reason_objs'] = [texts[k]() for k in chk['refusals']]
        out['ipc_fw_check_%s.json' % fname] = {'params': {'source': src}, 'result': fwcheck(src, images[key], chk)}
    return out


def ipc_files():
    st = statuses()
    out = {'ipc_fw_status_%s.json' % k: {'params': None, 'result': v} for k, v in st.items()}
    out['ipc_fw_subscribe.json'] = {'params': {'topics': ['fw']}, 'result': {'topics': ['fw']},
                                    'first_notification': {'method': 'fw', 'params': st['idle_update']}}
    out.update(check_ipc_files())
    sha = BUNDLED_030['sha256']
    out['ipc_fw_start.json'] = {'params': {'source': BUNDLED, 'confirm': {'sha256': sha, 'device_id': KB}},
                                'result': {'job_id': 7}}
    out['ipc_fw_start_rehearsal.json'] = {'params': {'source': BUNDLED, 'confirm': {'sha256': sha, 'device_id': KB},
                                                     'dry_run': True, 'route': 'catch', 'hold_s': 30},
                                          'result': {'job_id': 9}}
    out['ipc_fw_start_recovery.json'] = {'params': {'source': RECOVERY, 'confirm': {'sha256': sha, 'device_id': KB}},
                                         'result': {'job_id': 8}}
    out['ipc_fw_start_previous.json'] = {'params': {'source': PREVIOUS, 'confirm': {
        'sha256': PREV_020['sha256'], 'device_id': KB, 'allow_older': True}}, 'result': {'job_id': 10}}
    out['ipc_fw_cancel.json'] = {'params': {'job_id': 7}, 'result': st['not_flashed_cancelled']}
    out['ipc_fw_retry.json'] = {'params': {'job_id': 8}, 'result': status(job(
        job_id=8, stage='catch', t=5300, started=5000, route='catch', frm=('0.1.0', '0f1e2d3c4b5a6978-hw'),
        waiting_for='unplug', attempt=2), keyboard(False, '0.1.0', '0f1e2d3c4b5a6978-hw'))}
    out['ipc_fw_dismiss.json'] = {'params': {'job_id': 7}, 'result': status(None, keyboard(
        True, '0.3.0', '1a2b3c4d5e6f7a8b-hw'), PREV_020)}

    def err(params, kind, refusals=None, method='fw.start'):
        data = {'kind': kind}
        if refusals is not None:
            data['refusals'] = refusals
        msg = refusals[0]['text'] if refusals else ERROR_MESSAGE[kind]
        return {'method': method, 'params': params, 'error': {'code': FW_REFUSED, 'message': msg, 'data': data}}
    sp = {'source': BUNDLED, 'confirm': {'sha256': sha, 'device_id': KB}}
    out['ipc_fw_error_busy.json'] = err(sp, 'busy')
    out['ipc_fw_error_locked.json'] = err(sp, 'locked')
    out['ipc_fw_error_unavailable.json'] = err(sp, 'unavailable')
    out['ipc_fw_error_refused_same_build.json'] = err(sp, 'refused', [reason('same_build')])
    out['ipc_fw_error_refused_confirm_mismatch.json'] = err(dict(sp, confirm={'sha256': sha, 'device_id': OTHER}),
                                                            'refused', [reason('confirm_mismatch')])
    out['ipc_fw_error_refused_older.json'] = err(
        {'source': FILE, 'confirm': {'sha256': PREV_020['sha256'], 'device_id': KB}}, 'refused',
        [reason('older', None, version='0.2.0', installed='0.3.0')])
    out['ipc_fw_error_refused_image.json'] = err(
        {'source': FILE, 'confirm': {'sha256': sha, 'device_id': KB}}, 'refused',
        [reason('image_chip', 'chip id 0xd, not ESP32-P4 (0x12)'),
         reason('image_flash_header', 'header size_mb 16; expected 8 MB, dio, 40 MHz'),
         reason('manifest_missing', 'm80fw.bin.json not found', name='m80fw.bin')])
    out['ipc_fw_error_not_cancellable.json'] = err({'job_id': 7}, 'not_cancellable', method='fw.cancel')
    out['ipc_fw_error_bad_state.json'] = err({'job_id': 7}, 'bad_state', method='fw.retry')
    out['ipc_fw_error_no_job.json'] = err({'job_id': 99}, 'no_job', method='fw.dismiss')
    out['ipc_fw_error_invalid_params.json'] = {'method': 'fw.start', 'params': dict(sp, hold_s=30), 'error': {
        'code': -32602, 'message': 'invalid params: hold_s', 'data': {'key': 'hold_s'}}}
    return out


# ---- cancel (README "Cancel") ----------------------------------------------------------------------------------

def cancel_cases():
    rows = [
        ('preparing', None, 'command', False, 'result', 'cancelled', False),
        ('entering', None, 'command', False, 'result', 'cancelled_in_flash_mode', False),
        ('entering', None, 'console', False, 'result', 'cancelled_in_flash_mode', False),
        ('catch', 'unplug', 'catch', False, 'result', 'cancelled', False),
        ('catch', 'plug_in', 'catch', False, 'result', 'cancelled', False),
        ('catch', 'retry', 'catch', False, 'result', 'cancelled', False),
        ('connecting', None, 'command', True, 'result', 'cancelled', True),
        ('checking', None, 'catch', True, 'result', 'cancelled', True),
        ('writing', None, 'command', True, 'error', 'not_cancellable', False),
        ('verifying', None, 'command', True, 'error', 'not_cancellable', False),
        ('restarting', None, 'command', False, 'error', 'not_cancellable', False),
        ('restarting', 'replug', 'command', False, 'error', 'not_cancellable', False),
        ('confirming', None, 'command', False, 'error', 'not_cancellable', False),
        ('finished', None, 'command', False, 'error', 'bad_state', False),
    ]
    out = []
    for stage, waiting, route, console_open, answer, kind, hard_reset in rows:
        e = {'stage': stage, 'waiting_for': waiting, 'route': route, 'console_open': console_open,
             'cancellable': stage in CANCELLABLE}
        if answer == 'error':
            e['expected'] = {'error': {'code': FW_REFUSED, 'data': {'kind': kind}}}
        else:
            e['expected'] = {'result': {'outcome': 'not_flashed', 'code': 4, 'written': 'no', 'kind': kind},
                             'hard_reset': hard_reset, 'hold_released': True,
                             'keyboard_after': ('waits in flash or safe mode' if kind == 'cancelled_in_flash_mode'
                                                else 'restarts with its installed firmware' if hard_reset
                                                else 'unchanged (running, unplugged, or as the catch left it)')}
        out.append(e)
    out.append({'stage': 'writing', 'waiting_for': None, 'route': 'command', 'console_open': True,
                'cancellable': False, 'job_id': 'another', 'expected': {'error': {'code': FW_REFUSED,
                                                                                  'data': {'kind': 'no_job'}}}})
    return {'rule': 'fw.cancel: no_job for an unknown job_id; bad_state for a finished job; not_cancellable while '
                    'the job runs with cancellable false; else the job ends not_flashed (cancelled_in_flash_mode in '
                    '"entering": the console is not open yet, so no hard reset)', 'cases': out}


# ---- the journal and what the service does at start (README "When the app or the service dies") -----------------

def journal(stage, result_=None, resolved=False, job_id=7, route='command', previous=True, source='bundled',
            dry_run=False, t_end=None):
    order = JOURNAL_STAGES.index(stage)
    times = {'preparing': 5000, 'entering': 5300, 'catch': 5300, 'connecting': 15400, 'checked': 23500,
             'writing': 23600, 'verifying': 31800, 'written': 39200}
    stages = [s for s in JOURNAL_STAGES[:order + 1] if not (s == 'catch' and route != 'catch')
              and not (s == 'entering' and route == 'catch')]
    j = {'v': 1, 'job_id': job_id, 'dry_run': dry_run, 'device_id': KB,
         'from': {'fw_ver': '0.2.0', 'build': 'e82efec393f8f089-hw'}, 'source': source,
         'target': {'sha256': BUNDLED_030['sha256'], 'version': '0.3.0', 'build': '1a2b3c4d5e6f7a8b-hw',
                    'size': 1123456},
         'previous': {'sha256': PREV_020['sha256'], 'version': '0.2.0', 'build': 'e82efec393f8f089-hw'}
         if previous and order >= JOURNAL_STAGES.index('checked') else None,
         'route': route if order >= 1 else None, 'stage': stage,
         'stages': [{'stage': s, 'at_ms': T0 + times[s]} for s in stages], 'result': result_, 'resolved': resolved}
    return j


def jresult(outcome, kind, t):
    return {'outcome': outcome, 'code': CODE[outcome], 'kind': kind, 'at_ms': T0 + t}


def journals():
    return {
        'journal_preparing.json': journal('preparing'),
        'journal_entering.json': journal('entering'),
        'journal_catch.json': journal('catch', route='catch'),
        'journal_connecting.json': journal('connecting'),
        'journal_checked.json': journal('checked'),
        'journal_writing.json': journal('writing'),
        'journal_verifying.json': journal('verifying'),
        'journal_written.json': journal('written'),
        'journal_updated.json': journal('written', jresult('updated', 'updated', 73400), True),
        'journal_write_interrupted.json': journal('writing', jresult('write_interrupted', 'write_lost', 28100)),
        'journal_unconfirmed.json': journal('written', jresult('stopped', 'unconfirmed', 61000)),
        'journal_rehearsed.json': journal('checked', jresult('rehearsed', 'rehearsed', 26000), True, job_id=9,
                                          dry_run=True),
    }


def startup_cases():
    S = 600000  # the service starts 10 minutes after T0

    def row(name, journal_file, outcome, kind, recovery, problem, resolved, keyboard_after=None, then=None,
            journal_text=None):
        r = {'name': name, 'journal': journal_file}
        if journal_text is not None:
            r['journal_text'] = journal_text
        r['expected'] = {'result': {'outcome': outcome, 'code': CODE[outcome], 'kind': kind} if outcome else None,
                         'recovery': recovery, 'problems': [problem] if problem else [],
                         'journal_after': {'result': jresult(outcome, kind, S) if outcome else 'unchanged',
                                           'resolved': resolved} if outcome else 'unchanged',
                         'job_shown': outcome is not None}
        if keyboard_after:
            r['expected']['next_step'] = keyboard_after
        if then:
            r['then'] = then
        return r
    rows = [
        row('none', None, None, None, False, None, None),
        row('resolved', 'journal_updated.json', None, None, False, None, True),
        row('rehearsal_resolved', 'journal_rehearsed.json', None, None, False, None, True),
        row('unresolved_result', 'journal_write_interrupted.json', 'write_interrupted', 'write_lost', True,
            'fw.recovery', False),
        row('preparing', 'journal_preparing.json', 'not_flashed', 'ended_before_write', False, None, True,
            'Unplug the keyboard and plug it in'),
        row('entering', 'journal_entering.json', 'not_flashed', 'ended_before_write', False, None, True,
            'Unplug the keyboard and plug it in'),
        row('catch', 'journal_catch.json', 'not_flashed', 'ended_before_write', False, None, True,
            'Unplug the keyboard and plug it in'),
        row('connecting', 'journal_connecting.json', 'not_flashed', 'ended_before_write', False, None, True,
            'Unplug the keyboard and plug it in'),
        row('checked', 'journal_checked.json', 'not_flashed', 'ended_before_write', False, None, True,
            'Unplug the keyboard and plug it in'),
        row('writing', 'journal_writing.json', 'write_interrupted', 'ended_while_writing', True, 'fw.recovery', False),
        row('verifying', 'journal_verifying.json', 'write_interrupted', 'ended_while_writing', True, 'fw.recovery',
            False),
        row('written', 'journal_written.json', 'stopped', 'not_confirmed_after_restart', False, None, False,
            then=[{'event': 'the keyboard links: fw_ver 0.3.0, INFO build 1a2b3c4d5e6f7a8b-hw, boot_count 1',
                   'result': None},
                  {'event': 'INFO boot_count 0', 'result': {'outcome': 'updated', 'code': 0, 'kind': 'updated'},
                   'resolved': True}]),
        row('written_other_build', 'journal_written.json', 'stopped', 'not_confirmed_after_restart', False, None,
            False, then=[{'event': 'the keyboard links: INFO build 9f8e7d6c5b4a3928-hw', 'result': {
                'outcome': 'stopped', 'code': 1, 'kind': 'not_confirmed_after_restart'}},
                         {'event': 'INFO boot_count 0', 'result': None, 'resolved': True}]),
        row('unresolved_stopped', 'journal_unconfirmed.json', 'stopped', 'unconfirmed', False, 'fw.unconfirmed', False,
            then=[{'event': 'fw.check {"kind": "recovery"}: the last job\'s target is offered again ("Write it again")',
                   'result': None},
                  {'event': 'the keyboard links running m80fw and INFO boot_count is 0', 'result': None,
                   'resolved': True, 'problems': []}]),
        row('writing_then_repaired_elsewhere', 'journal_writing.json', 'write_interrupted', 'ended_while_writing',
            True, 'fw.recovery', False, then=[{
                'event': 'the keyboard links running m80fw (written with tools/hw meanwhile)',
                'result': None, 'resolved': True, 'problems': [], 'recovery': False}]),
    ]
    for r in rows:
        if r['name'] in ('unresolved_result', 'unresolved_stopped'):  # the result is in the journal already
            r['expected']['journal_after'] = 'unchanged'
    rows.append({'name': 'unreadable', 'journal': None, 'journal_text': '{"v": 1, "job_id": 7, "stage": "wri',
                 'expected': {'result': None, 'recovery': False, 'problems': [], 'journal_after':
                              'renamed to journal.bad-<ms>.json; none', 'job_shown': False}})
    return {'service_start_ms': T0 + S, 'cases': rows}


# ---- problems (README "Problems") -------------------------------------------------------------------------------

def problem(pid, severity, title, detail, since):
    return {'id': pid, 'severity': severity, 'title': title, 'detail': detail, 'since_ms': T0 + since,
            'feature': 'fw', 'action': {'kind': 'open', 'target': 'device', 'label': 'Open Device'}}


RECOVERY_TITLE = "The keyboard\u2019s firmware needs to be written again"
RECOVERY_DETAIL = ("An update was interrupted while writing. The keyboard cannot start until the firmware is written "
                   "again. Nothing else on it was changed.")
UNCONFIRMED_TITLE = "The new firmware did not finish starting"


def unconfirmed_detail(kind, version, previous):
    if kind == 'unconfirmed':
        return 'm80fw %s restarted by itself. You can put back m80fw %s on the Device page.' % (version, previous)
    if kind == 'unconfirmed_no_previous':
        return ('m80fw %s restarted by itself. Unplug the keyboard and plug it in. If it keeps restarting, write the '
                'firmware again on the Device page.' % version)
    return ("The keyboard did not start m80fw %s after the update. Write it again or put back the previous firmware "
            "on the Device page." % version)


def problem_cases():
    return {
        'register': {'feature': 'fw', 'ids': ['fw.recovery', 'fw.unconfirmed']},
        'examples': {
            'fw.recovery': problem('fw.recovery', 'error', RECOVERY_TITLE, RECOVERY_DETAIL, 28100),
            'fw.unconfirmed': problem('fw.unconfirmed', 'warning', UNCONFIRMED_TITLE,
                                      unconfirmed_detail('unconfirmed', '0.3.0', '0.2.0'), 61000),
        },
        'details': {
            'fw.unconfirmed': {k: unconfirmed_detail(k, '{version}', '{previous}')
                               for k in ('unconfirmed', 'unconfirmed_no_previous', 'not_started')},
        },
        'cases': [
            {'event': 'a job ends write_interrupted (any kind)', 'set': ['fw.recovery'], 'cleared': []},
            {'event': 'the service starts with a journal at writing or verifying, or an unresolved write_interrupted '
                      'result', 'set': ['fw.recovery'], 'cleared': []},
            {'event': 'a later job to that keyboard ends verifying with a match', 'set': [],
             'cleared': ['fw.recovery']},
            {'event': 'that keyboard links running m80fw', 'set': [], 'cleared': ['fw.recovery']},
            {'event': 'a job ends stopped / unconfirmed, unconfirmed_no_previous or not_started',
             'set': ['fw.unconfirmed'], 'cleared': []},
            {'event': 'a job ends stopped / other_build or not_confirmed_after_restart', 'set': [], 'cleared': []},
            {'event': 'the keyboard links and INFO boot_count is 0', 'set': [], 'cleared': ['fw.unconfirmed']},
            {'event': 'a later job to that keyboard reaches writing (one that ends before it changes nothing)',
             'set': [], 'cleared': ['fw.unconfirmed']},
        ],
        'note': 'a keyboard that links clears fw.recovery at once, fw.unconfirmed only once INFO shows boot_count 0',
    }


# ---- files on disk (ipc.md §4) ----------------------------------------------------------------------------------

def manifest_files():
    m030 = {'v': 1, 'project': 'm80fw', 'version': '0.3.0', 'build': '1a2b3c4d5e6f7a8b-hw',
            'sha256': BUNDLED_030['sha256'], 'size': 1123456, 'chip_id': 18, 'rev_min': 0, 'rev_max': 199,
            'flash': {'size_mb': 8, 'mode': 'dio', 'freq_mhz': 40}, 'proto': 1, 'idf': 'v5.5.1',
            'built': 'Nov 14 2026 09:32:00', 'made_by': 'tools/hw/preflight.sh'}
    m020 = {'v': 1, 'project': 'm80fw', 'version': '0.2.0', 'build': 'e82efec393f8f089-hw',
            'sha256': PREV_020['sha256'], 'size': 1098752, 'chip_id': 18, 'rev_min': 0, 'rev_max': 199,
            'flash': {'size_mb': 8, 'mode': 'dio', 'freq_mhz': 40}, 'proto': 1, 'idf': 'v5.5.1',
            'built': 'Nov 13 2026 18:05:12', 'made_by': 'm80d: read back from the keyboard'}
    return {'manifest_030.json': m030, 'manifest_previous_020.json': m020}


def keyboard_record_file():
    return {'v': 1, 'device_id': KB, 'first_seen_ms': T0 - 86400000, 'last_linked_ms': T0 + 73400,
            'fw_ver': '0.3.0', 'build': '1a2b3c4d5e6f7a8b-hw',
            'chip': {'revision': 103, 'flash_size': FLASH_SIZE, 'security_flags': 0,
                     'boot_region_sha256': sha_of('vendor boot region (FU-P2 computes the real value)'),
                     'recorded_ms': T0 + 16900},
            'previous_sha256': PREV_020['sha256'], 'target_sha256': BUNDLED_030['sha256']}


def store_layout():
    return {'dir': FW_DIR, 'journal': FW_DIR + '/journal.json', 'bad_journal': FW_DIR + '/journal.bad-<ms>.json',
            'keyboards': FW_DIR + '/keyboards/<device_id>.json', 'images': FW_DIR + '/images/<sha256>.bin',
            'image_manifests': FW_DIR + '/images/<sha256>.json', 'bundled_image': BUNDLED_DIR + '/m80fw.bin',
            'bundled_manifest': BUNDLED_DIR + '/m80fw.bin.json',
            'bundled_dir': {'macos': '<exe dir>/../Resources/firmware', 'windows': '<exe dir>\\firmware'},
            'kept': 'each keyboard record\'s previous_sha256 and target_sha256, and the journal\'s target while it '
                    'is not resolved; everything else in images/ is removed when a job finishes'}


# ---- app commands (ipc.md §3) -----------------------------------------------------------------------------------

def app_files():
    st = statuses()
    sha = BUNDLED_030['sha256']
    chk = check_ipc_files()['ipc_fw_check_update_command.json']['result']
    out = {
        'app_fw_status.json': {'args': None, 'result': st['idle_update']},
        'app_fw_check.json': {'args': {'source': BUNDLED}, 'result': chk},
        'app_fw_start.json': {'args': {'source': BUNDLED, 'confirm': {'sha256': sha, 'device_id': KB}},
                              'result': {'job_id': 7}},
        'app_fw_cancel.json': {'args': {'job_id': 7}, 'result': st['not_flashed_cancelled']},
        'app_fw_retry.json': {'args': {'job_id': 8}, 'result': ipc_files()['ipc_fw_retry.json']['result']},
        'app_fw_dismiss.json': {'args': {'job_id': 7}, 'result': ipc_files()['ipc_fw_dismiss.json']['result']},
        'app_fw_error_service_down.json': {'command': 'fw_start', 'args': {'source': BUNDLED, 'confirm': {
            'sha256': sha, 'device_id': KB}}, 'error': {'kind': 'service_down', 'message':
            'the m80d service is not running (no connection to %s)' % SOCKET}},
        'app_fw_error_refused.json': {'command': 'fw_start', 'args': {'source': BUNDLED, 'confirm': {
            'sha256': sha, 'device_id': KB}}, 'error': {'kind': 'rpc', 'code': FW_REFUSED,
                                                        'message': reason('same_build')['text'],
                                                        'data': {'kind': 'refused', 'refusals': [
                                                            reason('same_build')]}}},
        'app_fw_rpc_forbidden.json': {'command': 'rpc', 'args': {'method': 'fw.start', 'params': {
            'source': BUNDLED, 'confirm': {'sha256': sha, 'device_id': KB}}}, 'error': {
            'kind': 'internal', 'message': 'fw.* is only reachable through the fw_* commands'}},
        'app_fw_event.json': {'event': 'm80:fw', 'payload': st['writing']},
        'app_fw_lifecycle_actions.json': {
            'rule': "while FwStatus.job exists without a result, ServiceLifecycle.actions lacks restart and stop; "
                    "restart_service and stop_service then change nothing",
            'rows': [
                {'state': 'running', 'managed': 'login_item', 'fw_job': None,
                 'actions': ['restart', 'stop', 'open_logs', 'copy_details']},
                {'state': 'running', 'managed': 'login_item', 'fw_job': 'writing',
                 'actions': ['open_logs', 'copy_details']},
                {'state': 'running', 'managed': 'app', 'fw_job': 'catch', 'actions': ['open_logs', 'copy_details']},
                {'state': 'running', 'managed': 'login_item', 'fw_job': 'finished',
                 'actions': ['restart', 'stop', 'open_logs', 'copy_details']},
                {'state': 'running', 'managed': 'elsewhere', 'fw_job': 'writing',
                 'actions': ['open_logs', 'copy_details']},
            ]},
    }
    return out


def constants_file():
    return {
        'app_offset': APP_OFFSET, 'app_max': APP_MAX, 'boot_region': list(BOOT_REGION), 'flash_size': FLASH_SIZE,
        'chip_id': CHIP_ID_ESP32P4, 'console_vid_pid': list(CONSOLE_VID_PID), 'link_vid_pid': list(LINK_VID_PID),
        'keyboard_vid': KEYBOARD_VID, 'm80fw_product': M80FW_PRODUCT, 'proto_major': PROTO_MAJOR,
        'flash_mode_from': '.'.join(map(str, FLASH_MODE_FROM)), 'test_hook_mark': TEST_HOOK_MARK.decode(),
        'fw_refused_code': FW_REFUSED, 'hold_s_max': HOLD_S_MAX, 'timeouts_ms': TIMEOUTS_MS,
        'stages': STAGES, 'cancellable_stages': [s for s in STAGES if s in CANCELLABLE],
        'journal_stages': JOURNAL_STAGES, 'store': store_layout(),
    }


# ---- output -----------------------------------------------------------------------------------------------------

def outputs():
    out = {
        'constants.json': constants_file(),
        'reason_kinds.json': reason_kinds_file(),
        'image_cases.json': image_cases(),
        'offer_cases.json': offer_cases(),
        'check_cases.json': check_cases(),
        'start_cases.json': start_cases(),
        'device_cases.json': device_cases(),
        'cancel_cases.json': cancel_cases(),
        'startup_cases.json': startup_cases(),
        'problem_cases.json': problem_cases(),
        'keyboard_record.json': keyboard_record_file(),
    }
    out.update(manifest_files())
    out.update(journals())
    out.update(ipc_files())
    out.update(app_files())
    for f in SEQUENCES:
        s = f()
        out['fw_notification_sequence_%s.json' % s.name] = s.file()
    return {k: json.dumps(v, indent=1, ensure_ascii=False) + '\n' for k, v in out.items()}


def main():
    check_mode = sys.argv[1:] == ['--check']
    if sys.argv[1:] not in ([], ['--check']):
        sys.exit('usage: gen_fixtures.py [--check]')
    bad = []
    expected = outputs()
    for name, text in expected.items():
        path = os.path.join(HERE, name)
        if check_mode:
            try:
                with open(path, encoding='utf-8') as f:
                    if f.read() != text:
                        bad.append(name)
            except FileNotFoundError:
                bad.append(name)
        else:
            with open(path, 'w', encoding='utf-8') as f:
                f.write(text)
    if check_mode:
        extra = sorted(n for n in os.listdir(HERE) if n.endswith('.json') and n not in expected)
        bad += ['unexpected ' + n for n in extra]
    if bad:
        sys.exit('stale: ' + ', '.join(bad))
    print('fw-update fixtures %s (%d files)' % ('up to date' if check_mode else 'written', len(expected)))


if __name__ == '__main__':
    main()
