"""Generates every JSON file in docs/contracts/imaging/fixtures/ (../README.md, fixtures/README.md).

Reference implementation of the exact steps of the image pipeline ("The image pipeline", README): the ordered dither
to RGB565, the darkening steps and the legibility check, the M80I encoding, and the theme section with the wallpaper
keys. Pure Python plus cbor2 (the repo's .venv). Deterministic: a re-run writes the same bytes.

    .venv/bin/python docs/contracts/imaging/fixtures/gen_fixtures.py          # write
    .venv/bin/python docs/contracts/imaging/fixtures/gen_fixtures.py --check  # compare, exit 1 on a difference
"""
import base64
import hashlib
import json
import os
import struct
import sys
import zlib

import cbor2

HERE = os.path.dirname(os.path.abspath(__file__))
THEME = os.path.join(HERE, '..', '..', 'theme', 'fixtures')

# ------------------------------------------------------------------------------------------------ exact steps

BAYER4 = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]]
LV5 = [(q << 3) | (q >> 2) for q in range(32)]
LV6 = [(q << 2) | (q >> 4) for q in range(64)]


def quant_dither(v, levels, x, y):
    """Index of the level chosen for 8-bit v at (x, y): README "Quantising" (ordered dither)."""
    idx = max(q for q in range(len(levels)) if levels[q] <= v)
    idx = min(idx, len(levels) - 2)
    lo, hi = levels[idx], levels[idx + 1]
    d = 2 * BAYER4[y & 3][x & 3] + 1
    return idx + 1 if 32 * (v - lo) > d * (hi - lo) else idx


def quant_nearest(v, bits):
    """README "Quantising" (nearest): the theme contract's snap formula."""
    return (62 * v + 255) // 510 if bits == 5 else (126 * v + 255) // 510


def to565(px, w, h, dither):
    words = []
    for y in range(h):
        for x in range(w):
            r, g, b = px[y * w + x]
            if dither:
                r5, g6, b5 = quant_dither(r, LV5, x, y), quant_dither(g, LV6, x, y), quant_dither(b, LV5, x, y)
            else:
                r5, g6, b5 = quant_nearest(r, 5), quant_nearest(g, 6), quant_nearest(b, 5)
            words.append((r5 << 11) | (g6 << 5) | b5)
    return words


def expand(word):
    r5, g6, b5 = word >> 11, (word >> 5) & 63, word & 31
    return LV5[r5], LV6[g6], LV5[b5]


def lin(v):
    s = v / 255
    return s / 12.92 if s <= 0.03928 else ((s + 0.055) / 1.055) ** 2.4


def lum(rgb):
    r, g, b = rgb
    return 0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b)


def contrast(ya, yb):
    return (max(ya, yb) + 0.05) / (min(ya, yb) + 0.05)


Y_IMAGE_TEXT = lum((255, 255, 255))  # image.text, #ffffff


def y98(words, w, region):
    ys = sorted(lum(expand(words[y * w + x])) for (rx, ry, rw, rh) in region
                for y in range(ry, ry + rh) for x in range(rx, rx + rw))
    n = len(ys)
    rank = (98 * n + 99) // 100  # nearest rank, 1-based
    return ys[rank - 1]


def darken(px, k):
    return [tuple((c * k + 50) // 100 for c in p) for p in px]


def legible(px, w, h, region):
    """README "Darkening until legible": the first K of 60, 55, ..., 5 whose dithered result passes."""
    for k in range(60, 0, -5):
        words = to565(darken(px, k), w, h, True)
        y = y98(words, w, region)
        if contrast(Y_IMAGE_TEXT, y) >= 7.0 or k == 5:
            return k, words, y


def m80i(w, h, fmt, words=None, alpha=None):
    out = b'M80I' + struct.pack('<HHBBH', w, h, fmt, 0, 0)
    if fmt in (0, 1):
        out += b''.join(struct.pack('<H', v) for v in words)
    if fmt in (1, 2):
        out += bytes(alpha)
    return out


def png_rgb(w, h, rgb):
    """A flat-colour 8-bit RGB PNG (valid, minimal), for the IPC examples."""
    raw = b''.join(b'\x00' + bytes(rgb) * w for _ in range(h))

    def chunk(t, d):
        return struct.pack('>I', len(d)) + t + d + struct.pack('>I', zlib.crc32(t + d) & 0xFFFFFFFF)
    return (b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('>IIBBBBB', w, h, 8, 2, 0, 0, 0)) +
            chunk(b'IDAT', zlib.compress(raw, 9)) + chunk(b'IEND', b''))


def hexrgb(t):
    return '#%02x%02x%02x' % t


# ------------------------------------------------------------------------------------------------ images

def img_dither():
    """8 x 4: rows are a red ramp, a green ramp, a blue ramp and a grey ramp (values chosen between RGB565 levels)."""
    w, h = 8, 4
    ramp = [3, 37, 70, 101, 130, 166, 201, 250]
    px = [(v, 0, 0) for v in ramp] + [(0, v, 0) for v in ramp] + [(0, 0, v) for v in ramp] + [(v, v, v) for v in ramp]
    return w, h, px


def img_bright():
    """8 x 8: a white half and a light-grey half (a light picture: needs strong darkening)."""
    w, h = 8, 8
    px = [(255, 255, 255) if x < 4 else (200, 210, 220) for y in range(h) for x in range(w)]
    return w, h, px


def img_dark():
    """8 x 8: a dark blue-grey field with one bright pixel (already legible after the first step)."""
    w, h = 8, 8
    px = [(30, 34, 48)] * (w * h)
    px[9] = (255, 255, 255)
    return w, h, px


# ------------------------------------------------------------------------------------------------ files

def pipeline_dither():
    w, h, px = img_dither()
    d = to565(px, w, h, True)
    n = to565(px, w, h, False)
    return {
        'w': w, 'h': h,
        'rgb888': [[hexrgb(px[y * w + x]) for x in range(w)] for y in range(h)],
        'dither': [[d[y * w + x] for x in range(w)] for y in range(h)],
        'nearest': [[n[y * w + x] for x in range(w)] for y in range(h)],
        'm80i_dither_hex': m80i(w, h, 0, d).hex(),
    }


def legible_case(name, img):
    w, h, px = img()
    region = [(0, 0, w, h)]
    k, words, y = legible(px, w, h, region)
    return {
        'name': name, 'w': w, 'h': h, 'region': [list(r) for r in region],
        'rgb888': [[hexrgb(px[yy * w + x]) for x in range(w)] for yy in range(h)],
        'k': k,
        'y98': round(y, 9),
        'contrast': round(contrast(Y_IMAGE_TEXT, y), 6),
        'words': [[words[yy * w + x] for x in range(w)] for yy in range(h)],
    }


def pipeline_legible():
    return {'cases': [legible_case('bright', img_bright), legible_case('dark', img_dark)]}


def section_hex(theme_id):
    with open(os.path.join(THEME, f'section_{theme_id}.json')) as f:
        return bytes.fromhex(json.load(f)['cbor_hex'])


WP_A = hashlib.sha256(b'm80 imaging example wallpaper A').digest()
WP_B = hashlib.sha256(b'm80 imaging example wallpaper B').digest()


def decoded_json(v):
    if isinstance(v, bytes):
        return v.hex()
    if isinstance(v, dict):
        return {k: decoded_json(x) for k, x in v.items()}
    if isinstance(v, list):
        return [decoded_json(x) for x in v]
    return v


def section_wp(wp, rotate_s):
    m = cbor2.loads(section_hex('graphite'))
    if wp:
        m['wp'] = list(wp)
        if rotate_s:
            m['wp_rotate_s'] = rotate_s
    b = cbor2.dumps(m, canonical=True)
    return {'base': 'section_graphite', 'wp': [x.hex() for x in wp], 'rotate_s': rotate_s,
            'cbor_hex': b.hex(), 'decoded': decoded_json(cbor2.loads(b))}


# ---- IPC examples ----------------------------------------------------------------------------------------------

def sha_of(name):
    return hashlib.sha256(b'm80 imaging example ' + name.encode()).hexdigest()


STARTERS = [('contour', 'Contour'), ('phase', 'Phase'), ('orbit', 'Orbit'), ('tide', 'Tide'), ('fold', 'Fold'),
            ('lanes', 'Lanes')]
USER_SHA = sha_of('lake')
USER_ID = USER_SHA[:16]
USER_SHA2 = sha_of('field')
USER_ID2 = USER_SHA2[:16]


def starter(i):
    return {'id': i, 'name': dict(STARTERS)[i], 'starter': True, 'sha256': sha_of(i)}


def user(sha, name):
    return {'id': sha[:16], 'name': name, 'starter': False, 'sha256': sha}


def state(scope, wps, rotate_s, default=False, slot=None):
    return {'scope': scope, 'slot': slot or scope, 'wallpapers': wps, 'rotate_s': rotate_s, 'default': default,
            'starters': [starter(i) for i, _ in STARTERS]}


def b64(b):
    return base64.b64encode(b).decode()


def ipc_files():
    lake = user(USER_SHA, 'Lake at dusk')
    field = user(USER_SHA2, 'Field')
    s_get = state('global', [starter('contour'), lake], 3600)
    s_set = state('global', [lake, starter('contour')], 600)
    s_add = state('global', [starter('contour'), lake, field], 3600)
    return {
        'ipc_imaging_get.json': {'params': None, 'result': s_get},
        'ipc_imaging_get_default.json': {'params': None, 'result': state('global', [starter('orbit')], 0, True)},
        'ipc_imaging_inspect.json': {
            'params': {'path': '/Users/me/Pictures/field.jpg'},
            'result': {'w': 4032, 'h': 3024, 'format': 'jpeg',
                       'preview': {'w': 448, 'h': 336, 'png_base64': b64(png_rgb(448, 336, (96, 122, 74)))}}},
        'ipc_imaging_add.json': {
            'params': {'path': '/Users/me/Pictures/field.jpg', 'crop': {'x': 504, 'y': 0, 'size': 3024}},
            'result': {'id': USER_ID2, 'state': s_add}},
        'ipc_imaging_add_starter.json': {
            'params': {'starter': 'orbit'},
            'result': {'id': 'orbit', 'state': state('global', [starter('contour'), lake, starter('orbit')], 3600)}},
        'ipc_imaging_add_error_unsupported.json': {
            'params': {'path': '/Users/me/Pictures/scan.tiff'},
            'error': {'code': -32602, 'message': 'not a PNG or JPEG file',
                      'data': {'key': 'path', 'reason': 'unsupported'}}},
        'ipc_imaging_add_error_crop.json': {
            'params': {'path': '/Users/me/Pictures/field.jpg', 'crop': {'x': 1200, 'y': 0, 'size': 3024}},
            'error': {'code': -32602, 'message': 'the crop square leaves the picture (4032 x 3024)',
                      'data': {'key': 'crop', 'reason': 'outside'}}},
        'ipc_imaging_remove.json': {'params': {'id': USER_ID},
                                    'result': state('global', [starter('contour')], 3600)},
        'ipc_imaging_set.json': {'params': {'wallpapers': [USER_ID, 'contour'], 'rotate_s': 600}, 'result': s_set},
        'ipc_imaging_set_scope.json': {
            'params': {'scope': 'this_computer', 'rotate_s': 0},
            'result': state('this_computer', [starter('contour'), lake], 0)},
        'ipc_imaging_set_error_unknown.json': {
            'params': {'wallpapers': ['contour', '0000000000000000']},
            'error': {'code': -32602, 'message': 'unknown wallpaper "0000000000000000"',
                      'data': {'key': 'wallpapers[1]', 'reason': 'unknown'}}},
        'ipc_imaging_get_slot.json': {
            'params': {'slot': 'global'},
            'result': state('this_computer', [starter('contour'), lake], 3600, slot='global')},
        'ipc_imaging_set_slot.json': {
            'params': {'slot': 'global', 'wallpapers': [starter('fold')['id']]},
            'result': state('this_computer', [starter('fold')], 3600, slot='global')},
        'ipc_imaging_set_slot_error.json': {
            'params': {'slot': 'global', 'scope': 'this_computer', 'rotate_s': 0},
            'error': {'code': -32602, 'message': 'slot and scope cannot be given together',
                      'data': {'key': 'slot'}}},
        'ipc_imaging_image.json': {
            'params': {'id': 'contour', 'size': 128},
            'result': {'w': 128, 'h': 128, 'png_base64': b64(png_rgb(128, 128, (24, 27, 33)))}},
        'ipc_imaging_notification.json': s_set,
    }


def outputs():
    out = {
        'pipeline_dither.json': pipeline_dither(),
        'pipeline_legible.json': pipeline_legible(),
        'section_theme_wp.json': section_wp([WP_A, WP_B], 3600),
        'section_theme_wp_single.json': section_wp([WP_A], 0),
    }
    out.update(ipc_files())
    return {k: json.dumps(v, indent=2, ensure_ascii=False) + '\n' for k, v in out.items()}


def main():
    check = sys.argv[1:] == ['--check']
    bad = []
    for name, text in outputs().items():
        path = os.path.join(HERE, name)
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
    if bad:
        sys.exit('stale: ' + ', '.join(bad))


if __name__ == '__main__':
    main()
