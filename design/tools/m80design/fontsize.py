"""Measured flash size of the keyboard's bitmap fonts: LVGL 9 format, 4 bits per pixel, uncompressed.

Assets: every keyboard type token in core.json in its own family, plus, for every `typeface` switch that
substitutes a family (alexandria: Geist -> Alexandria), the tokens of that family in the substitute. Mono and
numeral tokens are never substituted, so today that is 8 + 4 = 12 assets.

For each asset every code point of the token's glyph set is rasterised with Pillow (FreeType) at the token's
size, with the variable font set to the token's weight (`set_variation_by_axes`). The glyph is drawn on a padded
canvas and cropped to its ink box (any non-zero 8-bit pixel), exactly as
firmware/components/ui/fonts/gen_clock_font.py does, and costed as an LVGL 9.2 `lv_font_fmt_txt` font:

    bitmap      ceil(box_w x box_h x 4 / 8) per glyph: one continuous 4 bpp stream, padded to a byte at its end
    descriptor  8 per glyph: lv_font_fmt_txt_glyph_dsc_t (LV_FONT_FMT_TXT_LARGE 0: bitmap_index:20 + adv_w:12,
                box_w, box_h, ofs_x, ofs_y)
    header      64 per font: lv_font_t (36 on a 32-bit target: three function pointers, line_height, base_line,
                the flag byte and two underline bytes padded to 4, dsc, fallback, user_data) + lv_font_fmt_txt_dsc_t
                (20: four pointers, kern_scale and one uint16 of bit fields) + the reserved glyph descriptor id 0 (8)
    cmap        24 per lv_font_fmt_txt_cmap_t entry (range_start u32, range_length u16, glyph_id_start u16, two
                pointers, list_length u16, the type enum as a 4-byte int). A run of 12 or more consecutive code
                points gets its own "format 0 tiny" entry (no lists); shorter runs share one "sparse tiny" entry
                with a uint16 unicode_list (2 bytes per code point), when that is smaller than one entry per run.

Not counted: kerning (none: kern_dsc is NULL, as in gen_clock_font.py) and LVGL's optional bitmap compression,
which would make every figure smaller. Glyphs of the numeric and clock sets are drawn with the OpenType `tnum`
feature when the face has it, because their digits must share one advance (Geist and Alexandria have
proportional digits by default); the firmware's font generator must do the same.

Deterministic and offline: the same font files, core.json and Pillow/FreeType give the same numbers.
"""
import json
import math
import os

from . import sfnt
from .resolve import load_core, parse_glyph_set

# Family -> vendored font file (repo-relative). Variable fonts: the weight comes from the type token.
FONT_FILES = {
    'Geist': 'design/assets/fonts/geist/Geist-Variable.ttf',
    'Geist Mono': 'design/assets/fonts/geistmono/GeistMono-Variable.ttf',
    'Alexandria': 'design/assets/fonts/alexandria/Alexandria-Variable.ttf',
}
MEASURED = 'design/assets/fonts/measured.json'
CORE = 'design/tokens/core.json'

TABULAR_SETS = ('numeric', 'clock')  # digits must share one advance
DIGITS = tuple(range(0x30, 0x3A))
# Code points a face may lack because they never draw ink: emitted as an empty glyph with zero advance.
EMPTY_OK = {0x00AD: 'soft hyphen'}

BPP = 4
GLYPH_DSC = 8
FONT_T = 36
FMT_TXT_DSC = 20
HEADER = FONT_T + FMT_TXT_DSC + GLYPH_DSC
CMAP_ENTRY = 24
LONG_RUN = 12
# LVGL 9 limits with LV_FONT_FMT_TXT_LARGE 0
MAX_BOX = 255
MAX_ADV16 = 4095
MAX_BITMAP = 1 << 20


class FontSizeError(ValueError):
    pass


def assets(core):
    """[{'id', 'token', 'face', 'weight', 'size', 'glyphs'}]: tokens in core.json order, then each typeface
    switch's substitutions in core.json order."""
    out = []
    for token, t in core['type'].items():
        out.append(_asset(token, t, t['family']))
    for switch, subs in core['typeface'].items():
        for token, t in core['type'].items():
            if t['family'] in subs:
                out.append(_asset(token, t, subs[t['family']]))
    return out


def _asset(token, t, face):
    return {'id': '%s %s' % (token, face), 'token': token, 'face': face, 'weight': t['weight'], 'size': t['size'],
            'glyphs': t['glyphs']}


def cmap_bytes(codepoints):
    """Bytes of the cmap entries and lists for a set of code points (rule in the module docstring)."""
    cps = sorted(codepoints)
    runs = []
    for cp in cps:
        if runs and cp == runs[-1][1] + 1:
            runs[-1][1] = cp
        else:
            runs.append([cp, cp])
    lengths = [b - a + 1 for a, b in runs]
    every_run = CMAP_ENTRY * len(runs)
    short = [n for n in lengths if n < LONG_RUN]
    if not short:
        return every_run
    mixed = CMAP_ENTRY * (len(lengths) - len(short)) + CMAP_ENTRY + 2 * sum(short)
    return min(every_run, mixed)


class _Faces:
    """Opens each font file once (coverage, features) and each (face, size, weight) once (Pillow)."""

    def __init__(self, root):
        self.root = root
        self._sfnt = {}
        self._pil = {}

    def path(self, face):
        if face not in FONT_FILES:
            raise FontSizeError('no font file for family %r (add it to fontsize.FONT_FILES)' % face)
        p = os.path.join(self.root, FONT_FILES[face])
        if not os.path.isfile(p):
            raise FontSizeError('%s: missing (family %s)' % (FONT_FILES[face], face))
        return p

    def info(self, face):
        if face not in self._sfnt:
            f = sfnt.Font(self.path(face))
            self._sfnt[face] = {'codepoints': f.codepoints(), 'tnum': 'tnum' in f.features('GSUB'),
                                'axes': {a[0]: a for a in f.axes()}, 'version': f.name(5)}
        return self._sfnt[face]

    def pil(self, face, size, weight):
        key = (face, size, weight)
        if key not in self._pil:
            from PIL import ImageFont
            info = self.info(face)
            font = ImageFont.truetype(self.path(face), size)
            if 'wght' in info['axes']:
                _, lo, _, hi = info['axes']['wght']
                if not lo <= weight <= hi:
                    raise FontSizeError('%s: weight %d outside the wght axis %g-%g' % (face, weight, lo, hi))
                if len(info['axes']) != 1:
                    raise FontSizeError('%s: expected a single wght axis, found %s' % (face, sorted(info['axes'])))
                font.set_variation_by_axes([weight])
            self._pil[key] = font
        return self._pil[key]


def _glyph(font, cp, size, features):
    """(box_w, box_h, ofs_x, ofs_y, adv16) of one glyph, cropped like gen_clock_font.py."""
    from PIL import Image, ImageDraw
    ch = chr(cp)
    adv16 = round(font.getlength(ch, features=features) * 16)
    pad = size
    canvas = Image.new('L', (3 * size, 3 * size), 0)
    ImageDraw.Draw(canvas).text((pad, 2 * size), ch, font=font, fill=255, anchor='ls', features=features)
    box = canvas.getbbox()
    if not box:
        return 0, 0, 0, 0, adv16
    x0, y0, x1, y1 = box
    if x0 == 0 or y0 == 0 or x1 == 3 * size or y1 == 3 * size:
        raise FontSizeError('U+%04X at %d px touches the edge of the render canvas' % (cp, size))
    return x1 - x0, y1 - y0, x0 - pad, 2 * size - y1, adv16


def measure(asset, faces):
    """Size of one asset: {'id', ..., 'count', 'bitmap', 'descriptors', 'overhead', 'bytes', 'tabular'}."""
    face, size, weight = asset['face'], asset['size'], asset['weight']
    info = faces.info(face)
    font = faces.pil(face, size, weight)
    cps = sorted(parse_glyph_set(asset['glyphs_spec']))
    tabular_set = asset['glyphs'] in TABULAR_SETS
    features = ['tnum'] if tabular_set and info['tnum'] else None
    missing = [cp for cp in cps if cp not in info['codepoints'] and cp not in EMPTY_OK]
    if missing:
        raise FontSizeError('%s: %s lacks %s' % (asset['id'], face, ', '.join('U+%04X' % c for c in missing)))
    bitmap = 0
    digit_adv = set()
    empty = []
    for cp in cps:
        if cp not in info['codepoints']:
            empty.append(cp)
            continue
        w, h, ox, oy, adv16 = _glyph(font, cp, size, features)
        if w > MAX_BOX or h > MAX_BOX or adv16 > MAX_ADV16 or not (-128 <= ox <= 127 and -128 <= oy <= 127):
            raise FontSizeError('%s: U+%04X (box %dx%d, ofs %d,%d, adv %d/16) does not fit an LVGL glyph '
                                'descriptor' % (asset['id'], cp, w, h, ox, oy, adv16))
        bitmap += math.ceil(w * h * BPP / 8)
        if cp in DIGITS:
            digit_adv.add(adv16)
    if bitmap >= MAX_BITMAP:
        raise FontSizeError('%s: %d bitmap bytes exceed the 1 MB an LVGL font can index' % (asset['id'], bitmap))
    descriptors = GLYPH_DSC * len(cps)
    overhead = HEADER + cmap_bytes(cps)
    row = dict(asset)
    row.pop('glyphs_spec')
    row.update({'count': len(cps), 'bitmap': bitmap, 'descriptors': descriptors, 'overhead': overhead,
                'bytes': bitmap + descriptors + overhead, 'empty': ['U+%04X' % c for c in empty],
                'tnum': bool(features)})
    if tabular_set:
        row['tabular'] = len(digit_adv) == 1
    return row


def measure_all(core, root):
    faces = _Faces(root)
    rows = []
    for a in assets(core):
        a['glyphs_spec'] = core['glyph-sets'][a['glyphs']]
        rows.append(measure(a, faces))
    return rows


def budget(core):
    b = core.get('font-budget')
    if not isinstance(b, dict) or not all(isinstance(b.get(k), int) for k in ('target', 'ceiling')):
        raise FontSizeError('core.json: "font-budget" needs integer "target" and "ceiling" (bytes)')
    return b['target'], b['ceiling']


def _kb(n):
    return '%.1f' % (n / 1024)


def table(rows, target, ceiling):
    """The measured table as plain text, with the total against the target and ceiling."""
    head = ('asset', 'face', 'wght', 'px', 'glyph set', 'n', 'bitmap', 'bytes', 'KB')
    body = [(r['token'], r['face'], str(r['weight']), str(r['size']), r['glyphs'], str(r['count']),
             '{:,}'.format(r['bitmap']), '{:,}'.format(r['bytes']), _kb(r['bytes'])) for r in rows]
    total = sum(r['bytes'] for r in rows)
    width = [max(len(x[i]) for x in [head] + body) for i in range(len(head))]
    right = {2, 3, 5, 6, 7, 8}
    fmt = lambda cells: '  '.join(c.rjust(width[i]) if i in right else c.ljust(width[i]) for i, c in enumerate(cells))
    lines = [fmt(head), fmt(['-' * w for w in width])] + [fmt(b) for b in body]
    lines.append('total %s bytes (%s KB) in %d assets; target %s (%s KB), ceiling %s (%s KB)' % (
        '{:,}'.format(total), _kb(total), len(rows), '{:,}'.format(target), _kb(target), '{:,}'.format(ceiling),
        _kb(ceiling)))
    return '\n'.join(lines)


def rasteriser():
    from PIL import __version__ as pil, features
    return 'Pillow %s, FreeType %s' % (pil, features.version('freetype2'))


def measured_doc(rows):
    """The content of design/assets/fonts/measured.json for these rows."""
    return {
        'format': 1,
        'method': 'LVGL 9.2 lv_font_fmt_txt, 4 bpp, uncompressed, no kerning; see design/tools/m80design/fontsize.py',
        'rasteriser': rasteriser(),
        'tolerance-pct': 2,
        'assets': {r['id']: {k: r[k] for k in ('face', 'weight', 'size', 'glyphs', 'count', 'bitmap', 'bytes')}
                   for r in rows},
        'total': sum(r['bytes'] for r in rows),
    }


def dumps(doc):
    return json.dumps(doc, indent=2) + '\n'


def compare(rows, doc):
    """Problems between measured rows and a measured.json document (empty list when within tolerance)."""
    tol = doc.get('tolerance-pct', 0)
    problems = []
    want = doc.get('assets', {})
    have = {r['id']: r for r in rows}
    for name in sorted(set(want) - set(have)):
        problems.append('%s: in measured.json but no longer an asset' % name)
    for name in sorted(set(have) - set(want)):
        problems.append('%s: an asset missing from measured.json' % name)
    for name in sorted(set(have) & set(want)):
        a, b = have[name]['bytes'], want[name]['bytes']
        if abs(a - b) > b * tol / 100:
            problems.append('%s: %d bytes measured, %d recorded (more than %g %% apart)' % (name, a, b, tol))
        for k in ('face', 'weight', 'size', 'glyphs', 'count'):
            if have[name][k] != want[name][k]:
                problems.append('%s: %s is %r, recorded %r' % (name, k, have[name][k], want[name][k]))
    return problems


def run(root, ceiling=None, write_measured=False, out=print):
    """Entry point for tools/gen_tokens.py --font-budget. Returns the exit status."""
    core = load_core(os.path.join(root, CORE))
    target, core_ceiling = budget(core)
    ceiling = core_ceiling if ceiling is None else ceiling
    rows = measure_all(core, root)
    out(table(rows, target, ceiling))
    status = 0
    for r in rows:
        if r.get('tabular') is False:
            out('error: %s: digits do not share one advance' % r['id'])
            status = 1
    total = sum(r['bytes'] for r in rows)
    if write_measured:
        with open(os.path.join(root, MEASURED), 'w', encoding='utf-8') as f:
            f.write(dumps(measured_doc(rows)))
        out('wrote ' + MEASURED)
    else:
        try:
            with open(os.path.join(root, MEASURED), encoding='utf-8') as f:
                doc = json.load(f)
        except FileNotFoundError:
            doc = {}
        for p in compare(rows, doc):
            out('error: %s (if intended, rerun with --write-measured and commit %s)' % (p, MEASURED))
            status = 1
    if total > ceiling:
        out('error: font total %s bytes is over the ceiling of %s bytes' % ('{:,}'.format(total), '{:,}'.format(ceiling)))
        status = 1
    elif total > target:
        out('warning: font total is over the %s-byte target' % '{:,}'.format(target))
    return status
