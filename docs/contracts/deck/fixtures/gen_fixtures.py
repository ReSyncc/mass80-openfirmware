"""Generates the Deck contract's fixtures (docs/contracts/deck/README.md, fixtures/README.md) from one story.

    .venv/bin/python docs/contracts/deck/fixtures/gen_fixtures.py           # write every file
    .venv/bin/python docs/contracts/deck/fixtures/gen_fixtures.py --check   # exit 1 if a file differs

The wire vectors are separate: fixtures/vectors.py -> vectors.json through tools/m80link.py.

Everything is deterministic: icons are synthetic patterns (not real rasterisations; lanes that need real glyphs, e.g.
emulator goldens, render their own), the user image is a stored-deflate PNG, the section is canonical CBOR
(cbor2 canonical=True, identical to RFC 8949 4.2.1 for these keys).
"""
import base64
import copy
import hashlib
import json
import os
import struct
import sys
import zlib

import cbor2

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, '..', '..', '..', '..'))
LUCIDE = os.path.join(ROOT, 'design', 'assets', 'icons', 'lucide')

SECTION_MAX = 262144
T0 = 1794648600000  # 2026-11-14 09:30 UTC, service wall clock ms


# ------------------------------------------------------------------------------------------------ grid geometry

AREA = 448
MARGIN = 16


def axis(n):
    gap = 12 if n <= 4 else 8
    cell = (AREA - (n - 1) * gap) // n
    spare = AREA - (n * cell + (n - 1) * gap)
    offset = MARGIN + (spare + 1) // 2
    return {'gap': gap, 'cell': cell, 'offset': offset, 'starts': [offset + c * (cell + gap) for c in range(n)]}


def glyph_side(short_cell):
    """Nearest even integer to 0.34 x the shorter cell side (no ties occur for the six cell sizes)."""
    return 2 * ((17 * short_cell + 50) // 100)


def tile_box(cols, rows, x, y, w=1, h=1):
    ax, ay = axis(cols), axis(rows)
    bw = w * ax['cell'] + (w - 1) * ax['gap']
    bh = h * ay['cell'] + (h - 1) * ay['gap']
    bx, by = ax['starts'][x], ay['starts'][y]
    g = glyph_side(min(ax['cell'], ay['cell']))
    label = ax['cell'] >= 80 and ay['cell'] >= 80
    block = g + (8 + 20 if label else 0)
    gy = by + (bh - block + 1) // 2
    gx = bx + (bw - g + 1) // 2
    out = {'cols': cols, 'rows': rows, 'x': x, 'y': y, 'w': w, 'h': h,
           'body': {'x': bx, 'y': by, 'w': bw, 'h': bh},
           'glyph': {'x': gx, 'y': gy, 'size': g},
           'label': None}
    if label:
        out['label'] = {'y': gy + g + 8, 'h': 20, 'max_w': ax['cell'] - 16}
    return out


def grid_fixture():
    axes = {str(n): axis(n) for n in range(1, 7)}
    glyphs = {str(axis(n)['cell']): glyph_side(axis(n)['cell']) for n in range(1, 7)}
    cases = [tile_box(n, n, 0, 0) for n in range(1, 7)]
    cases += [tile_box(4, 4, 3, 3), tile_box(4, 4, 0, 1, 2, 1), tile_box(3, 3, 2, 0, 1, 2), tile_box(6, 6, 5, 5),
              tile_box(5, 3, 4, 2), tile_box(2, 6, 1, 0), tile_box(6, 2, 0, 1, 3, 1), tile_box(1, 1, 0, 0)]
    return {'area': {'x': MARGIN, 'y': MARGIN, 'w': AREA, 'h': AREA}, 'axes': axes, 'glyph_by_cell': glyphs,
            'cases': cases}


# ------------------------------------------------------------------------------------------------ icon files

def m80i(w, h, fmt, pixels):
    return struct.pack('<4sHHBBH', b'M80I', w, h, fmt, 0, 0) + pixels


def synth_fmt2(src, size):
    """A deterministic alpha pattern standing in for a rasterised library glyph."""
    d = hashlib.sha256(src.encode()).digest()
    a, b, c = d[0] | 1, d[1] | 1, d[2]
    return m80i(size, size, 2, bytes(((x * a + y * b + c) & 0xFF) for y in range(size) for x in range(size)))


def rgb565(r, g, b):
    return ((62 * r + 255) // 510) << 11 | ((126 * g + 255) // 510) << 5 | ((62 * b + 255) // 510)


def synth_fmt1(size):
    """A full-colour disc with transparent corners standing in for a rendered user image."""
    plane, alpha = bytearray(), bytearray()
    r2 = (size / 2 - 0.5) ** 2
    for y in range(size):
        for x in range(size):
            inside = (x - (size - 1) / 2) ** 2 + (y - (size - 1) / 2) ** 2 <= r2
            plane += struct.pack('<H', rgb565(40 + 5 * x, 90 + 4 * y, 200) if inside else 0)
            alpha.append(255 if inside else 0)
    return m80i(size, size, 1, bytes(plane) + bytes(alpha))


def png_rgba(w, h, rows):
    def chunk(t, data):
        return struct.pack('>I', len(data)) + t + data + struct.pack('>I', zlib.crc32(t + data) & 0xFFFFFFFF)
    raw = b''.join(b'\x00' + bytes(r) for r in rows)
    return (b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('>IIBBBBB', w, h, 8, 6, 0, 0, 0)) +
            chunk(b'IDAT', zlib.compress(raw, 0)) + chunk(b'IEND', b''))


def user_png():
    rows = []
    for y in range(8):
        row = []
        for x in range(8):
            corner = (x in (0, 7)) and (y in (0, 7))
            row += [40 + 20 * x, 90 + 16 * y, 200, 0 if corner else 255]
        rows.append(row)
    return png_rgba(8, 8, rows)


def sha(b):
    return hashlib.sha256(b).hexdigest()


# ------------------------------------------------------------------------------------------------ the story

USER_PNG = user_png()
IMG_ID = sha(USER_PNG)
COVER_ICON = synth_fmt1(36)

LIB = ['mic-off', 'square-terminal', 'lightbulb', 'lock', 'rocket', 'folder', 'play', 'volume-2', 'clock', 'house']
SEARCH_EXTRA = ['volume-1', 'globe', 'mail', 'moon']

ICON_FILES = {}  # sha hex -> record
for name in LIB:
    data = synth_fmt2(f'lib:lucide/{name}', 36)
    ICON_FILES[sha(data)] = {'src': f'lib:lucide/{name}', 'w': 36, 'h': 36, 'fmt': 2, 'hex': data.hex()}
ICON_FILES[sha(COVER_ICON)] = {'src': f'img:{IMG_ID}', 'w': 36, 'h': 36, 'fmt': 1, 'hex': COVER_ICON.hex()}
ICON_OF = {rec['src']: h for h, rec in ICON_FILES.items()}


def act(t, **params):
    return {'type': t, 'params': params}


def button(id_, x, y, kind='push', label='', hue=0, src=None, action=None, w=1, h=1, bg=None, fg=None, target=None,
           state=None):
    return {'id': id_, 'x': x, 'y': y, 'w': w, 'h': h, 'label': label, 'hue': hue, 'bg': bg, 'fg': fg, 'kind': kind,
            'target': target, 'action': action, 'icon_src': src, 'icon_fill': False,
            'icon': ICON_OF.get(src) if src else None, 'imported': False, 'state': state}


ACTION_TERM = act('command', program='/usr/bin/open', args=['-a', 'Terminal'])
ACTION_DEPLOY = act('command', program='/Users/studio/bin/deploy.sh', args=['--prod'], cwd='/Users/studio/site')

PAGES = [
    {'id': 'main', 'name': 'Main', 'cols': 4, 'rows': 4, 'buttons': [
        button('mute', 0, 0, label='Mute', hue=1, src='lib:lucide/mic-off',
               action=act('hotkey', keys=['shift', 'meta', 'm'])),
        button('term', 1, 0, label='Terminal', hue=6, src='lib:lucide/square-terminal', action=ACTION_TERM),
        button('lights', 2, 0, kind='toggle', label='Lights', hue=3, src='lib:lucide/lightbulb',
               action=act('command', program='/usr/local/bin/hue', args=['toggle', 'desk']), state={'on': True}),
        button('lock', 3, 0, label='Lock', src='lib:lucide/lock', bg=0x1F2A37, fg=0xF5D76E,
               action=act('hotkey', keys=['ctrl', 'meta', 'q'])),
        button('deploy', 0, 1, w=2, label='Deploy', hue=2, src='lib:lucide/rocket', action=ACTION_DEPLOY),
        button('cover', 2, 1, label='Site', src=f'img:{IMG_ID}', action=act('open', target='https://studio.example')),
        button('more', 3, 3, kind='folder', label='More', src='lib:lucide/folder', target='media'),
    ]},
    {'id': 'media', 'name': 'Media', 'cols': 4, 'rows': 4, 'buttons': [
        button('play', 1, 0, label='Play', hue=5, src='lib:lucide/play', action=act('media', key='play_pause')),
        button('louder', 2, 0, hue=5, src='lib:lucide/volume-2', action=act('media', key='volume_up')),
        button('signoff', 0, 1, label='Sign-off', hue=7, action=act('text', text='Best,\nSam')),
        button('standup', 1, 1, label='Standup', hue=4, src='lib:lucide/clock',
               action=act('multi', steps=[act('open', target='https://meet.example/standup'),
                                          act('hotkey', keys=['meta', 'shift', 'a'])], delay_ms=500)),
        button('main', 3, 3, label='Main', src='lib:lucide/house', action=act('page', page='main')),
    ]},
]
REV = 7


# ------------------------------------------------------------------------------------------------ deck.cbor

def section_map(pages):
    """The device-facing layout (README "Profile section deck.cbor"); byte strings as bytes."""
    out = []
    for p in pages:
        bs = []
        for b in sorted(p['buttons'], key=lambda b: (b['y'], b['x'])):
            m = {'id': b['id'], 'x': b['x'], 'y': b['y'], 'kind': b['kind']}
            if b['w'] != 1:
                m['w'] = b['w']
            if b['h'] != 1:
                m['h'] = b['h']
            if b['label']:
                m['label'] = b['label']
            if b['icon']:
                m['icon'] = bytes.fromhex(b['icon'])
            if b['icon_fill']:
                m['fill'] = True
            if b['hue']:
                m['hue'] = b['hue']
            if b['bg'] is not None:
                m['bg'] = b['bg']
            if b['fg'] is not None:
                m['fg'] = b['fg']
            if b['kind'] == 'folder':
                m['target'] = b['target']
            bs.append(m)
        out.append({'id': p['id'], 'cols': p['cols'], 'rows': p['rows'], 'buttons': bs})
    return {'v': 1, 'pages': out}


def encode(m):
    return cbor2.dumps(m, canonical=True)


def as_json(v):
    if isinstance(v, bytes):
        return v.hex()
    if isinstance(v, dict):
        return {k: as_json(x) for k, x in v.items()}
    if isinstance(v, list):
        return [as_json(x) for x in v]
    return v


def canonical_order(m):
    """A JSON copy of the decoded section whose member order is the canonical CBOR key order."""
    return as_json(cbor2.loads(encode(m)))


def worst_case():
    """README "Size": the largest section the service can write."""
    def pid(i):
        return (f'page{i:02d}' + 'x' * 32)[:32]
    pages = []
    for i in range(16):
        bs = []
        for y in range(6):
            for x in range(6):
                if i > 0 and (x, y) == (0, 0):
                    continue  # the Back tile's cell
                n = len(bs)
                bs.append({'id': (f'p{i:02d}b{n:02d}' + 'y' * 32)[:32], 'x': x, 'y': y, 'kind': 'folder',
                           'label': 'L' * 48, 'icon': bytes([i, n]) * 16, 'fill': True, 'hue': 8,
                           'bg': 0xFFFFFF, 'fg': 0xFFFFFF, 'target': pid((i + 1) % 16 or 1)})
        pages.append({'id': pid(i), 'cols': 6, 'rows': 6, 'buttons': bs})
    data = encode({'v': 1, 'pages': pages})
    return {'rule': 'README "Profile section deck.cbor", "Size"', 'bytes': len(data), 'sha256': sha(data),
            'limit': SECTION_MAX, 'buttons': sum(len(p['buttons']) for p in pages)}


# ------------------------------------------------------------------------------------------------ IPC

READ_ONLY = ('icon', 'imported', 'state')


def strip(pages, drop=READ_ONLY):
    out = copy.deepcopy(pages)
    for p in out:
        for b in p['buttons']:
            for k in drop:
                b.pop(k, None)
    return out


def library_test():
    icons = []
    for name in sorted(LIB + SEARCH_EXTRA):
        with open(os.path.join(LUCIDE, name + '.svg'), encoding='utf-8') as f:
            svg = f.read()
        icons.append({'id': f'lucide/{name}', 'name': name.replace('-', ' '), 'pack': 'lucide',
                      'tags': {'mic-off': ['mute', 'microphone'], 'square-terminal': ['console', 'shell'],
                               'lightbulb': ['light', 'idea'], 'volume-1': ['sound', 'speaker'],
                               'volume-2': ['sound', 'speaker', 'louder'], 'house': ['home']}.get(name, []),
                      'svg': svg})
    return {'format': 1,
            'packs': [{'id': 'lucide', 'name': 'Lucide', 'version': '1.72.0', 'license': 'ISC',
                       'notice': 'lucide/LICENSE'}],
            'icons': icons,
            'suggested': ['lucide/square-terminal', 'lucide/mic-off', 'lucide/play', 'lucide/lock',
                          'lucide/lightbulb', 'lucide/folder']}


def log_entries():
    by_id = {b['id']: (p['id'], b) for p in PAGES for b in p['buttons']}

    def e(t, bid, source, ok, result, detail, ms, action=None):
        page, b = by_id[bid] if bid else (None, None)
        return {'t_ms': t, 'button': bid, 'label': b['label'] if b else '', 'page': page if source != 'test' else None,
                'action': action if action is not None else b['action'], 'source': source, 'ok': ok,
                'result': result, 'detail': detail, 'ms': ms}
    return [
        e(T0 + 41000, 'deploy', 'press', False, 'failed', 'exit code 1', 2310),
        e(T0 + 30000, 'lights', 'press', True, 'ok', '', 41),
        e(T0 + 20000, 'mute', 'long', True, 'ok', '', 12),
        e(T0 + 10000, 'term', 'press', False, 'refused', 'computer locked', None),
        e(T0, 'term', 'test', True, 'ok', '', 35),
    ]


BUILTIN_TYPES = [
    {'id': 'command', 'name': 'Run a command', 'plugin': None, 'state': 'press', 'params': {
        'type': 'object', 'additionalProperties': False, 'required': ['program'], 'properties': {
            'program': {'type': 'string', 'title': 'Program', 'minLength': 1, 'maxLength': 1024},
            'args': {'type': 'array', 'title': 'Arguments', 'items': {'type': 'string', 'maxLength': 4096},
                     'maxItems': 64},
            'cwd': {'type': 'string', 'title': 'Working folder', 'minLength': 1, 'maxLength': 1024},
            'env': {'type': 'object', 'title': 'Environment', 'maxProperties': 32,
                    'additionalProperties': {'type': 'string', 'maxLength': 4096}}}}},
    {'id': 'open', 'name': 'Open a file, app or link', 'plugin': None, 'state': 'press', 'params': {
        'type': 'object', 'additionalProperties': False, 'required': ['target'], 'properties': {
            'target': {'type': 'string', 'title': 'Target', 'minLength': 1, 'maxLength': 2048}}}},
    {'id': 'hotkey', 'name': 'Press a hotkey', 'plugin': None, 'state': 'press', 'params': {
        'type': 'object', 'additionalProperties': False, 'required': ['keys'], 'properties': {
            'keys': {'type': 'array', 'title': 'Keys', 'items': {'type': 'string'}, 'minItems': 1, 'maxItems': 5}}}},
    {'id': 'media', 'name': 'Press a media key', 'plugin': None, 'state': 'press', 'params': {
        'type': 'object', 'additionalProperties': False, 'required': ['key'], 'properties': {
            'key': {'type': 'string', 'title': 'Key', 'enum': ['play_pause', 'next', 'previous', 'stop',
                                                            'volume_up', 'volume_down', 'mute']}}}},
    {'id': 'text', 'name': 'Type text', 'plugin': None, 'state': 'press', 'params': {
        'type': 'object', 'additionalProperties': False, 'required': ['text'], 'properties': {
            'text': {'type': 'string', 'title': 'Text', 'minLength': 1, 'maxLength': 4096}}}},
    {'id': 'page', 'name': 'Go to a page', 'plugin': None, 'state': 'press', 'params': {
        'type': 'object', 'additionalProperties': False, 'required': ['page'], 'properties': {
            'page': {'type': 'string', 'title': 'Page', 'minLength': 1, 'maxLength': 32}}}},
    {'id': 'multi', 'name': 'Several steps', 'plugin': None, 'state': 'press', 'params': {
        'type': 'object', 'additionalProperties': False, 'required': ['steps'], 'properties': {
            'steps': {'type': 'array', 'title': 'Steps', 'items': {'type': 'object'}, 'minItems': 1,
                      'maxItems': 16},
            'delay_ms': {'type': 'integer', 'title': 'Delay between steps', 'minimum': 0, 'maximum': 10000}}}},
]

PLUGIN_TYPE = {'id': 'weather.refresh', 'name': 'Refresh the weather', 'plugin': 'weather', 'state': 'reported',
               'params': {'type': 'object', 'additionalProperties': False, 'required': ['city'], 'properties': {
                   'city': {'type': 'string', 'title': 'City', 'maxLength': 64},
                   'units': {'type': 'string', 'title': 'Units', 'enum': ['metric', 'imperial'],
                             'default': 'metric'},
                   'every_min': {'type': 'integer', 'title': 'Refresh every (minutes)', 'minimum': 5,
                                 'maximum': 240},
                   'alerts': {'type': 'boolean', 'title': 'Show alerts', 'description': 'Badge on severe weather'}}}}


def wire(kind, method, payload):
    return {'chan': 5, 'kind': kind, 'method': method, 'payload': payload}


def glyph_set(spec):
    """design/tokens/core.json glyph-sets spec, e.g. "U+0020-007E,U+00B0": the set of code points."""
    out = set()
    for item in spec.split(','):
        a, _, b = item.strip().partition('-')
        lo = int(a[2:], 16)
        hi = int(b, 16) if b else lo
        out.update(range(lo, hi + 1))
    return out


def label_glyphs():
    """README "Labels and the keyboard's glyph set": the service's replacement, one "?" per code point outside the
    set of type.mono-s (the one definition is design/tokens/core.json)."""
    core_path = os.path.join(HERE, '..', '..', '..', '..', 'design', 'tokens', 'core.json')
    with open(core_path, encoding='utf-8') as f:
        core = json.load(f)
    name = core['type']['mono-s']['glyphs']
    spec = core['glyph-sets'][name]
    allowed = glyph_set(spec)

    def fix(text):
        return ''.join(c if ord(c) in allowed else '?' for c in text)
    typed = ['Mute', 'Lights', 'Temp 45\u00b0C \u00b7 OK \u2014', 'Caf\u00e9', 'Standup 9:30', '\u65e5\u672c\u8a9e',
             'Play \U0001f3b5', 'e\u0301', 'Sign\u2011off', '']
    return {'glyph_set': name, 'spec': spec,
            'cases': [{'typed': x, 'built': fix(x)} for x in typed]}


def build():
    files = {}
    files['label_glyphs.json'] = label_glyphs()
    sec = section_map(PAGES)
    data = encode(sec)
    assert len(data) <= SECTION_MAX
    files['section_example.json'] = {'cbor_hex': data.hex(), 'sha256': sha(data), 'bytes': len(data),
                                     'decoded': canonical_order(sec)}
    files['section_worst_case.json'] = worst_case()
    files['icons.json'] = dict(sorted(ICON_FILES.items(), key=lambda kv: kv[1]['src']))
    files['grid.json'] = grid_fixture()
    files['library_test.json'] = library_test()

    delivered = {'state': 'delivered', 'message': None}
    files['ipc_deck_get.json'] = {'params': None, 'result': {'pages': PAGES, 'rev': REV, 'delivery': delivered}}

    saved = copy.deepcopy(PAGES)
    saved[0]['buttons'][1]['label'] = 'Shell'
    files['ipc_deck_set.json'] = {'params': {'pages': strip(saved)},
                                  'result': {'rev': REV + 1, 'pages': saved}}

    def err(name, mutate, key, reason=None, message='invalid button'):
        p = strip(PAGES)
        mutate(p)
        data_ = {'key': key}
        if reason:
            data_['reason'] = reason
        files[f'ipc_deck_set_error_{name}.json'] = {'params': {'pages': p},
                                                    'error': {'code': -32602, 'message': message, 'data': data_}}
    err('hue', lambda p: p[0]['buttons'][2].__setitem__('hue', 9), 'pages[0].buttons[2].hue',
        message='hue must be 0-8')
    err('program', lambda p: p[0]['buttons'][1]['action']['params'].__setitem__('program', 'open'),
        'pages[0].buttons[1].action.params.program', 'absolute', 'the program must be an absolute path')
    err('overlap', lambda p: p[0]['buttons'][5].__setitem__('x', 1), 'pages[0].buttons[5].x', 'overlap',
        'Site overlaps Deploy')
    err('back', lambda p: p[1]['buttons'][0].__setitem__('x', 0), 'pages[1].buttons[0].x', 'back',
        'the first cell of this page is the Back tile')

    part = {'format': 1, 'pages': strip(PAGES), 'images': {IMG_ID: base64.b64encode(USER_PNG).decode()}}
    files['deck_part_example.json'] = part
    imported = copy.deepcopy(PAGES)
    for p in imported:
        for b in p['buttons']:
            b['imported'] = b['action'] is not None
            b['state'] = None
    files['ipc_deck_get_imported.json'] = {'params': None, 'result': {
        'pages': imported, 'rev': REV + 1, 'delivery': {'state': 'sending', 'message': None}}}

    files['ipc_deck_actions.json'] = {'params': None, 'result': {'types': BUILTIN_TYPES}}
    files['ipc_deck_actions_plugin.json'] = {'params': None, 'result': {'types': BUILTIN_TYPES + [PLUGIN_TYPE]}}
    files['ipc_deck_icons_search.json'] = {'params': {'q': 'vol', 'limit': 15}, 'result': {
        'icons': [{'id': 'lucide/volume-1', 'name': 'volume 1', 'pack': 'lucide'},
                  {'id': 'lucide/volume-2', 'name': 'volume 2', 'pack': 'lucide'}],
        'total': len(LIB) + len(SEARCH_EXTRA), 'matches': 2}}
    files['ipc_deck_icons_search_empty.json'] = {'params': {'q': '', 'limit': 7}, 'result': {
        'icons': [{'id': f'lucide/{n}', 'name': n.replace('-', ' '), 'pack': 'lucide'}
                  for n in ['square-terminal', 'mic-off', 'play', 'lock', 'lightbulb', 'folder', 'clock']],
        'total': len(LIB) + len(SEARCH_EXTRA), 'matches': len(LIB) + len(SEARCH_EXTRA)}}
    files['ipc_deck_icons_preview.json'] = {'params': {'src': 'lib:lucide/play', 'size': 40}, 'result': {
        'png_base64': '(compared loosely: a PNG of 40 x 40 pixels, white with the glyph in alpha)', 'tint': True}}
    files['ipc_deck_test.json'] = {'params': {'action': ACTION_TERM, 'button': 'term'}, 'result': {
        'ok': True, 'result': 'ok', 'detail': '', 'ms': 35, 'log': ''}}
    files['ipc_deck_test_failed.json'] = {'params': {'action': act('command', program='/bin/sh',
                                                                    args=['-c', 'echo nope >&2; exit 1'])},
                                          'result': {'ok': False, 'result': 'failed', 'detail': 'exit code 1',
                                                     'ms': 6, 'log': 'nope\n'}}
    files['ipc_deck_log.json'] = {'params': {'limit': 200}, 'result': {'entries': log_entries()}}
    files['ipc_deck_log_clear.json'] = {'params': None, 'result': {}}
    files['ipc_deck_notification_result.json'] = {'result': log_entries()[0]}
    files['ipc_deck_notification_delivery.json'] = {'delivery': {'state': 'sending', 'message': None}}
    files['ipc_deck_notification_state.json'] = {'state': {'button': 'lights', 'state': {'on': False}}}

    play_icon = bytes.fromhex(ICON_OF['lib:lucide/play']).hex()
    files['state_set.json'] = wire(2, 2, {'button': 'lights', 'on': True})
    files['state_set_full.json'] = wire(2, 2, {'button': 'mute', 'label': 'Muted', 'icon': play_icon, 'hue': 1,
                                               'badge': '3', 'progress': 40})
    files['state_set_reset.json'] = wire(2, 2, {'button': 'mute', 'label': None, 'icon': None, 'hue': None,
                                                'badge': None, 'progress': None})
    for ev, t in (('down', 1000), ('long', 1500), ('up', 1620), ('cancel', 1300)):
        files[f'input_{ev}.json'] = wire(2, 3, {'page': 'main', 'button': 'term', 'ev': ev, 't_ms': t,
                                                'press': 12 if ev != 'cancel' else 13})
    files['page_dev.json'] = wire(2, 4, {'page': 'media'})
    files['page_host.json'] = wire(2, 4, {'page': 'main'})
    files['ack_ok.json'] = wire(2, 5, {'button': 'term', 'press': 12, 'ok': True})
    files['ack_running.json'] = wire(2, 5, {'button': 'deploy', 'press': 14, 'ok': True, 'running': True})
    # the keyboard's form of the deploy run's failure (README "The keyboard's reasons", amended 2026-11-15): the log's
    # detail stays "exit code 1"; the golden frame deck_ack_failed keeps its earlier text (vectors are append only)
    files['ack_reason.json'] = wire(2, 5, {'button': 'deploy', 'press': 14, 'ok': False, 'reason': 'program error'})
    files['ack_refused.json'] = wire(2, 5, {'button': 'term', 'press': 15, 'ok': False,
                                            'reason': 'computer locked'})
    return files


def dump(v):
    return json.dumps(v, indent=1, ensure_ascii=False) + '\n'


def main():
    files = build()
    check = sys.argv[1:] == ['--check']
    bad = []
    for name, v in files.items():
        path = os.path.join(HERE, name)
        text = dump(v)
        if check:
            try:
                with open(path, encoding='utf-8') as f:
                    if f.read() != text:
                        bad.append(name)
            except FileNotFoundError:
                bad.append(name)
        else:
            with open(path, 'w', encoding='utf-8') as f:
                f.write(text)
    if check:
        for b in bad:
            print('stale:', b)
        sys.exit(1 if bad else 0)
    print(f'wrote {len(files)} files')


if __name__ == '__main__':
    main()
