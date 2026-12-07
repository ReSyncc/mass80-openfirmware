#!/usr/bin/env python3
"""Generate the keyboard's bitmap fonts (LVGL 9 lv_font_fmt_txt, 4 bpp) from the vendored variable fonts.

    .venv/bin/python firmware/components/ui/fonts/gen_fonts.py            # (re)write the 12 assets + fonts.json
    .venv/bin/python firmware/components/ui/fonts/gen_fonts.py --check    # exit 1 if the committed files differ

Requirements: Pillow built with libraqm (PIL.features.check('raqm')): the text sets are shaped with the OpenType
`tnum` feature, which only the raqm layout engine applies (it refuses to run without). The committed files were made
with the rasteriser recorded in fonts.json ("rasteriser": Pillow 13.0.0, FreeType 2.14.3, raqm 0.11.0, HarfBuzz
14.5.0); another version may move a pixel, so tests/test_m80fw_fonts.py runs --check only under the recorded one. If
the shared .venv lacks raqm, make a private venv for generation (python -m venv build/fontgen-venv; pip install
pillow -- the PyPI wheels bundle libraqm). The firmware build itself needs none of this: the C files are committed.

What is generated (design/foundations/type.md, design/assets/fonts/README.md; tokens from design/tokens/core.json):

  * one asset per keyboard type token in its own family -- text-s, text-m, clock-l, clock-s in Geist; mono-s,
    mono-m, num-m, num-l in Geist Mono -- plus, for every `typeface` switch value that substitutes a family
    (alexandria: Geist -> Alexandria), the tokens of that family in the substitute: 8 + 4 = 12 assets, in the order
    of design/tools/m80design/fontsize.py (`assets()`), named m80_font_<face>_<token> (m80_font_geist_text_s, ...);
  * the weight is set on the variable font's wght axis before anything is measured (the weight changes advances);
  * the Latin-1 text sets (text-s, text-m) are shaped WITH `tnum`, so digits in running text keep one advance; the
    clock sets (clock-l, clock-s) WITHOUT it (proportional figures, approved by the owner; the firmware repaints the
    whole clock box each minute); Geist Mono has no `tnum` and equal digits anyway (checked);
  * a code point the face lacks that never draws ink (U+00AD soft hyphen, missing in Geist) is an empty glyph with
    zero advance; any other missing code point is an error;
  * each glyph is drawn alone (Pillow / FreeType, anchor at the baseline), cropped to its ink box (any non-zero
    8-bit pixel) and stored as one continuous 4 bpp stream, high nibble first, padded to a byte at its end; the
    advance keeps 1/16 px precision (LVGL rounds it per glyph when drawing); no compression;
  * kerning: the face's own pair kerning as the shaper applies it (the advance of the pair minus the two advances,
    with the asset's features), so text and the clock take the width they have in the design's reference renders
    (Geist kerns about 11,000 Latin-1 pairs, and its clock digits by up to 5 px at 136 px). Stored as LVGL kerning
    classes: glyphs with identical kerning rows share a left class, identical columns a right class, so the class
    matrix reproduces every pair exactly in about 2 KB per text set (a pair list would take some 34 KB). Pairs of two
    digits must not kern in a tabular set (checked). The design's flash budget does not count kerning;
  * line_height is the token's line box and base_line puts the baseline where a browser puts it in that box (the
    font's hhea ascent and descent, each rounded to a pixel, centred in the line: half-leading on both sides,
    floored on the ascent side), so text sits in the line box exactly as in the design's reference renders;
  * tracking (letter spacing) is not baked in: it is a style, applied by the firmware's role API (ui_type.h).

cmaps: a run of 12 or more consecutive code points gets its own FORMAT0_TINY entry; shorter runs share one
SPARSE_TINY entry (a uint16 list), when that is smaller -- the cost model of design/tools/m80design/fontsize.py. The
dense entries come first: LVGL takes the first cmap whose range contains a code point.

fonts.json (next to the C files) records, per asset, the parameters, every glyph's metrics [adv_w (1/16 px), box_w,
box_h, ofs_x, ofs_y] and the kerning classes: the tests read it (tests/test_m80fw_fonts.py, test_m80fw_type.py).
measure_fonts.py reports what the assets take in a linked image.
"""
import argparse
import hashlib
import json
import os
import struct
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, '..', '..', '..', '..'))
CORE = 'design/tokens/core.json'
FONT_FILES = {  # family -> (vendored file, licence, face id used in names)
    'Geist': ('design/assets/fonts/geist/Geist-Variable.ttf', 'design/assets/fonts/geist/OFL.txt', 'geist'),
    'Geist Mono': ('design/assets/fonts/geistmono/GeistMono-Variable.ttf', 'design/assets/fonts/geistmono/OFL.txt',
                   'geistmono'),
    'Alexandria': ('design/assets/fonts/alexandria/Alexandria-Variable.ttf', 'design/assets/fonts/alexandria/OFL.txt',
                   'alexandria'),
}
TNUM_SETS = ('latin1',)          # shaped with tnum (in faces that have it): digits in running text
EMPTY_OK = {0x00AD: 'soft hyphen'}
DIGITS = tuple(range(0x30, 0x3A))
BPP = 4
LONG_RUN = 12
CMAP_ENTRY = 24
MANIFEST = 'fonts.json'


class GenError(Exception):
    pass


# ------------------------------------------------------------------------------------------------ sfnt reading
class Sfnt:
    """The few tables this needs: head (upem), hhea (ascent, descent), post (underline), cmap (coverage), GSUB
    (feature tags), fvar (axes)."""

    def __init__(self, path):
        with open(path, 'rb') as f:
            self.data = f.read()
        n = struct.unpack('>H', self.data[4:6])[0]
        self.tables = {}
        for i in range(n):
            tag, _, off, ln = struct.unpack('>4sIII', self.data[12 + 16 * i:28 + 16 * i])
            self.tables[tag.decode('latin-1')] = (off, ln)

    def table(self, tag):
        if tag not in self.tables:
            raise GenError('font has no %s table' % tag)
        off, ln = self.tables[tag]
        return self.data[off:off + ln]

    def upem(self):
        return struct.unpack('>H', self.table('head')[18:20])[0]

    def hhea(self):
        asc, desc = struct.unpack('>hh', self.table('hhea')[4:8])
        return asc, desc

    def underline(self):
        pos, thick = struct.unpack('>hh', self.table('post')[8:12])
        return pos, thick

    def axes(self):
        if 'fvar' not in self.tables:
            return []
        t = self.table('fvar')
        off, _, count, size = struct.unpack('>HHHH', t[4:12])
        out = []
        for i in range(count):
            tag, lo, dflt, hi = struct.unpack('>4siii', t[off + i * size:off + i * size + 16])
            out.append((tag.decode('latin-1'), lo / 65536, dflt / 65536, hi / 65536))
        return out

    def features(self):
        if 'GSUB' not in self.tables:
            return set()
        t = self.table('GSUB')
        flist = struct.unpack('>H', t[6:8])[0]
        n = struct.unpack('>H', t[flist:flist + 2])[0]
        return {t[flist + 2 + 6 * i:flist + 6 + 6 * i].decode('latin-1') for i in range(n)}

    def codepoints(self):
        t = self.table('cmap')
        n = struct.unpack('>H', t[2:4])[0]
        subs = {}
        for i in range(n):
            pid, eid, off = struct.unpack('>HHI', t[4 + 8 * i:12 + 8 * i])
            subs[(pid, eid)] = off
        for key in ((3, 10), (0, 4), (0, 6), (3, 1), (0, 3)):
            if key in subs:
                return self._cmap(t, subs[key])
        raise GenError('no Unicode cmap')

    @staticmethod
    def _cmap(t, at):
        fmt = struct.unpack('>H', t[at:at + 2])[0]
        cps = set()
        if fmt == 4:
            segx2 = struct.unpack('>H', t[at + 6:at + 8])[0]
            ends = struct.unpack('>%dH' % (segx2 // 2), t[at + 14:at + 14 + segx2])
            starts = struct.unpack('>%dH' % (segx2 // 2), t[at + 16 + segx2:at + 16 + 2 * segx2])
            deltas = struct.unpack('>%dh' % (segx2 // 2), t[at + 16 + 2 * segx2:at + 16 + 3 * segx2])
            ro_at = at + 16 + 3 * segx2
            ros = struct.unpack('>%dH' % (segx2 // 2), t[ro_at:ro_at + segx2])
            for i, (s, e) in enumerate(zip(starts, ends)):
                for c in range(s, e + 1):
                    if c == 0xFFFF:
                        continue
                    if ros[i] == 0:
                        g = (c + deltas[i]) & 0xFFFF
                    else:
                        p = ro_at + 2 * i + ros[i] + 2 * (c - s)
                        g = struct.unpack('>H', t[p:p + 2])[0]
                        g = (g + deltas[i]) & 0xFFFF if g else 0
                    if g:
                        cps.add(c)
        elif fmt == 12:
            n = struct.unpack('>I', t[at + 12:at + 16])[0]
            for i in range(n):
                s, e, g = struct.unpack('>III', t[at + 16 + 12 * i:at + 28 + 12 * i])
                cps.update(c for c in range(s, e + 1) if g + (c - s))
        else:
            raise GenError('cmap format %d not supported' % fmt)
        return cps


# ------------------------------------------------------------------------------------------------ assets
def parse_glyph_set(spec):
    out = set()
    for item in spec.split(','):
        item = item.strip()
        if not item.startswith('U+'):
            raise GenError('bad glyph set item %r' % item)
        lo, _, hi = item[2:].partition('-')
        lo = int(lo, 16)
        hi = int(hi, 16) if hi else lo
        out.update(range(lo, hi + 1))
    return sorted(out)


def assets(core):
    """[{'id', 'symbol', 'token', 'family', ...}]: every type token in its family (core.json order), then each
    typeface switch value's substitutions (core.json order) -- the order of design/tools/m80design/fontsize.py."""
    out = []

    def add(token, t, family):
        if family not in FONT_FILES:
            raise GenError('no font file for family %r' % family)
        face = FONT_FILES[family][2]
        out.append({'id': '%s %s' % (face, token), 'symbol': 'm80_font_%s_%s' % (face, token.replace('-', '_')),
                    'token': token, 'family': family, 'weight': t['weight'], 'size': t['size'], 'line': t['line'],
                    'tracking': t['tracking'], 'glyphs': t['glyphs'],
                    'codepoints': parse_glyph_set(core['glyph-sets'][t['glyphs']])})

    for token, t in core['type'].items():
        add(token, t, t['family'])
    for _switch, subs in core['typeface'].items():
        for token, t in core['type'].items():
            if t['family'] in subs:
                add(token, t, subs[t['family']])
    return out


def open_face(family, size, weight):
    from PIL import ImageFont
    path = os.path.join(ROOT, FONT_FILES[family][0])
    sf = Sfnt(path)
    axes = sf.axes()
    font = ImageFont.truetype(path, size, layout_engine=ImageFont.Layout.RAQM)
    if axes:
        if [a[0] for a in axes] != ['wght']:
            raise GenError('%s: expected a single wght axis, found %s' % (family, [a[0] for a in axes]))
        if not axes[0][1] <= weight <= axes[0][3]:
            raise GenError('%s: weight %d outside the wght axis' % (family, weight))
        font.set_variation_by_axes([weight])
    return sf, font


def render_glyph(font, cp, size, features):
    """(adv16, w, h, ofs_x, ofs_y, 4-bpp pixels row-major)."""
    from PIL import Image, ImageDraw
    ch = chr(cp)
    adv16 = round(font.getlength(ch, features=features) * 16)
    pad = size
    canvas = Image.new('L', (3 * size, 3 * size), 0)
    ImageDraw.Draw(canvas).text((pad, 2 * size), ch, font=font, fill=255, anchor='ls', features=features)
    box = canvas.getbbox()
    if not box:
        return adv16, 0, 0, 0, 0, []
    x0, y0, x1, y1 = box
    if x0 == 0 or y0 == 0 or x1 == 3 * size or y1 == 3 * size:
        raise GenError('U+%04X at %d px touches the edge of the render canvas' % (cp, size))
    px = [(v * 15 + 127) // 255 for v in canvas.crop(box).tobytes()]   # 8-bit coverage -> nearest 4-bit level
    return adv16, x1 - x0, y1 - y0, x0 - pad, 2 * size - y1, px


def cmap_plan(cps):
    """[(kind, [code points])] in table order: FORMAT0_TINY runs first, then at most one SPARSE_TINY list."""
    runs = []
    for cp in cps:
        if runs and cp == runs[-1][-1] + 1:
            runs[-1].append(cp)
        else:
            runs.append([cp])
    short = [r for r in runs if len(r) < LONG_RUN]
    every_run = CMAP_ENTRY * len(runs)
    mixed = CMAP_ENTRY * (len(runs) - len(short) + 1) + 2 * sum(len(r) for r in short)
    if not short or every_run <= mixed:
        return [('format0', r) for r in runs]
    return [('format0', r) for r in runs if len(r) >= LONG_RUN] + [('sparse', [c for r in short for c in r])]


def kern_classes(order, kern, what):
    """LVGL kerning classes for pair values {(left cp, right cp): 1/16 px}; order = code points by glyph id - 1.
    Glyphs with identical rows (as left glyph) share a left class, identical columns a right class: exact."""
    if not kern:
        return None
    left, right = {}, {}
    left_map, right_map = [0], [0]  # glyph id 0 is reserved
    for a in order:
        row = tuple(kern.get((a, b), 0) for b in order)
        left_map.append(left.setdefault(row, len(left) + 1) if any(row) else 0)
    for b in order:
        col = tuple(kern.get((a, b), 0) for a in order)
        right_map.append(right.setdefault(col, len(right) + 1) if any(col) else 0)
    if len(left) > 255 or len(right) > 255:
        raise GenError('%s: more than 255 kerning classes' % what)
    rep_left = {}
    for i, c in enumerate(left_map):
        if c:
            rep_left.setdefault(c, order[i - 1])
    rep_right = {}
    for i, c in enumerate(right_map):
        if c:
            rep_right.setdefault(c, order[i - 1])
    scale = max(16, -(-max(abs(v) for v in kern.values()) * 16 // 127))
    values = [round(kern.get((rep_left[lc], rep_right[rc]), 0) * 16 / scale)
              for lc in range(1, len(left) + 1) for rc in range(1, len(right) + 1)]
    return {'left_map': left_map, 'right_map': right_map, 'left_cnt': len(left), 'right_cnt': len(right),
            'values': values, 'scale': scale}


def build(asset):
    """Rasterise one asset: {'glyphs': [(cp, adv16, w, h, ox, oy, bitmap_index)], 'bitmap': bytes, ...}."""
    family, size, weight = asset['family'], asset['size'], asset['weight']
    sf, font = open_face(family, size, weight)
    have = sf.codepoints()
    tnum = asset['glyphs'] in TNUM_SETS and 'tnum' in sf.features()
    features = ['tnum'] if tnum else None
    missing = [cp for cp in asset['codepoints'] if cp not in have and cp not in EMPTY_OK]
    if missing:
        raise GenError('%s: %s lacks %s' % (asset['id'], family, ', '.join('U+%04X' % c for c in missing)))
    plan = cmap_plan(asset['codepoints'])
    order = [cp for _, cps in plan for cp in cps]
    bitmap = bytearray()
    glyphs, empty = [], []
    for cp in order:
        if cp not in have:
            empty.append(cp)
            glyphs.append((cp, 0, 0, 0, 0, 0, len(bitmap)))
            continue
        adv16, w, h, ox, oy, px = render_glyph(font, cp, size, features)
        if w > 255 or h > 255 or adv16 > 4095 or not (-128 <= ox <= 127 and -128 <= oy <= 127):
            raise GenError('%s: U+%04X does not fit an LVGL glyph descriptor' % (asset['id'], cp))
        start = len(bitmap)
        if len(px) % 2:
            px.append(0)
        bitmap += bytes((px[i] << 4) | px[i + 1] for i in range(0, len(px), 2))
        glyphs.append((cp, adv16, w, h, ox, oy, start))
    digit_adv = {g[1] for g in glyphs if g[0] in DIGITS}
    if asset['glyphs'] in TNUM_SETS or family == 'Geist Mono':
        if len(digit_adv) > 1:
            raise GenError('%s: digits do not share one advance (%s)' % (asset['id'], sorted(digit_adv)))
    # pair kerning: {(left cp, right cp): 1/16 px}, non-zero only
    kern = {}
    adv = {g[0]: font.getlength(chr(g[0]), features=features) for g in glyphs if g[0] in have}
    for a in adv:
        for b in adv:
            k16 = round((font.getlength(chr(a) + chr(b), features=features) - adv[a] - adv[b]) * 16)
            if k16:
                kern[(a, b)] = k16
    if tnum or family == 'Geist Mono':
        bad = sorted((a, b) for a, b in kern if a in DIGITS and b in DIGITS)
        if bad:
            raise GenError('%s: digit pairs kern in a tabular set: %s' % (asset['id'], bad[:4]))
    upem = sf.upem()
    asc, desc = sf.hhea()
    a, d = round(asc * size / upem), round(-desc * size / upem)
    line = asset['line']
    base_from_top = (line + a - d) // 2          # = a + floor((line - a - d) / 2): half-leading, floored on top
    ul_pos, ul_thick = sf.underline()
    return {'plan': plan, 'glyphs': glyphs, 'bitmap': bytes(bitmap), 'empty': empty, 'tnum': tnum, 'kern': kern,
            'kern_classes': kern_classes([g[0] for g in glyphs], kern, asset['id']),
            'base_line': line - base_from_top, 'ascent': a, 'descent': d,
            'underline_position': round(ul_pos * size / upem), 'underline_thickness': max(1, round(ul_thick * size / upem))}


# ------------------------------------------------------------------------------------------------ emitting
def c_char(cp):
    if cp in (0x2A, 0x2F, 0x5C) or cp < 0x20 or 0x7F <= cp < 0xA0:  # nothing that could end a comment or escape
        return ''
    if cp == 0x20:
        return " ' '"
    if cp == 0xAD:
        return ' (soft hyphen)'
    return " '%s'" % chr(cp)


def emit_c(asset, r):
    family = asset['family']
    lic = FONT_FILES[family][1]
    sym = asset['symbol']
    n = len(asset['codepoints'])
    feats = 'OpenType tnum (tabular digits)' if r['tnum'] else 'no OpenType features'
    if asset['glyphs'] == 'clock' and not r['tnum']:
        feats += ' (proportional clock figures)'
    head = [
        '/*',
        ' * Generated by firmware/components/ui/fonts/gen_fonts.py from %s -- do not edit.' % FONT_FILES[family][0],
        ' * type.%s: %s %d, %d px, line %d (base line %d), glyph set %s (%d glyphs), %s.' % (
            asset['token'], family, asset['weight'], asset['size'], asset['line'], r['base_line'], asset['glyphs'],
            n, feats),
        ' * 4 bpp, uncompressed, %s. Tracking (%d px) is a style (ui_type.h), not part of the font.' % (
            '%d kerning pairs in %d x %d classes' % (len(r['kern']), r['kern_classes']['left_cnt'],
                                                     r['kern_classes']['right_cnt'])
            if r['kern'] else 'no kerning', asset['tracking']),
    ]
    if r['empty']:
        head.append(' * Not in the face, emitted empty with zero advance: %s.' % ', '.join(
            'U+%04X %s' % (c, EMPTY_OK[c]) for c in r['empty']))
    head += [' * %s: SIL Open Font License 1.1, %s.' % (family, lic), ' */', '#include "lvgl.h"', '']
    bm = r['bitmap']
    rows = [', '.join('0x%02x' % b for b in bm[i:i + 20]) for i in range(0, len(bm), 20)]
    out = head + ['static LV_ATTRIBUTE_LARGE_CONST const uint8_t glyph_bitmap[] = {']
    out += ['    %s,' % row for row in rows] if rows else ['    0x00,']
    out += ['};', '', 'static const lv_font_fmt_txt_glyph_dsc_t glyph_dsc[] = {',
            '    {.bitmap_index = 0, .adv_w = 0, .box_w = 0, .box_h = 0, .ofs_x = 0, .ofs_y = 0}, /* id 0: reserved */']
    for cp, adv, w, h, ox, oy, start in r['glyphs']:
        out.append('    {.bitmap_index = %d, .adv_w = %d, .box_w = %d, .box_h = %d, .ofs_x = %d, .ofs_y = %d}, '
                   '/* U+%04X%s */' % (start, adv, w, h, ox, oy, cp, c_char(cp)))
    out += ['};', '']
    cmaps = []
    gid = 1
    for i, (kind, cps) in enumerate(r['plan']):
        if kind == 'format0':
            cmaps.append('    {.range_start = 0x%04X, .range_length = %d, .glyph_id_start = %d, .unicode_list = NULL, '
                         '.glyph_id_ofs_list = NULL, .list_length = 0, .type = LV_FONT_FMT_TXT_CMAP_FORMAT0_TINY},' % (
                             cps[0], len(cps), gid))
        else:
            name = 'unicode_list_%d' % i
            out.append('static const uint16_t %s[] = {%s};' % (name, ', '.join('0x%04X' % (c - cps[0]) for c in cps)))
            out.append('')
            cmaps.append('    {.range_start = 0x%04X, .range_length = %d, .glyph_id_start = %d, .unicode_list = %s, '
                         '.glyph_id_ofs_list = NULL, .list_length = %d, .type = LV_FONT_FMT_TXT_CMAP_SPARSE_TINY},' % (
                             cps[0], cps[-1] - cps[0] + 1, gid, name, len(cps)))
        gid += len(cps)
    out += ['static const lv_font_fmt_txt_cmap_t cmaps[] = {'] + cmaps + ['};', '']
    kern_dsc, kern_scale, kern_classes = 'NULL', 0, 0
    k = r['kern_classes']
    if k:
        # values are int8, scaled by kern_scale (12.4): LVGL adds value * kern_scale / 16 (1/16 px) to the advance
        kern_scale = k['scale']

        def rows(vals, width):
            return ['    %s,' % ', '.join(str(v) for v in vals[i:i + width]) for i in range(0, len(vals), width)]

        out += ['/* kerning classes: glyph id -> class (0: none); value [left - 1][right - 1] x kern_scale / 16, 1/16 px */',
                'static const uint8_t kern_left_class_mapping[] = {'] + rows(k['left_map'], 32) + ['};',
                'static const uint8_t kern_right_class_mapping[] = {'] + rows(k['right_map'], 32) + ['};',
                'static const int8_t kern_class_values[] = {'] + rows(k['values'], max(1, k['right_cnt'])) + ['};', '',
                'static const lv_font_fmt_txt_kern_classes_t kern_classes = {',
                '    .class_pair_values = kern_class_values,',
                '    .left_class_mapping = kern_left_class_mapping,',
                '    .right_class_mapping = kern_right_class_mapping,',
                '    .left_class_cnt = %d,' % k['left_cnt'],
                '    .right_class_cnt = %d,' % k['right_cnt'],
                '};', '']
        kern_dsc, kern_classes = '&kern_classes', 1
    out += ['static const lv_font_fmt_txt_dsc_t font_dsc = {',
            '    .glyph_bitmap = glyph_bitmap,',
            '    .glyph_dsc = glyph_dsc,',
            '    .cmaps = cmaps,',
            '    .kern_dsc = %s,' % kern_dsc,
            '    .kern_scale = %d,' % kern_scale,
            '    .cmap_num = %d,' % len(r['plan']),
            '    .bpp = %d,' % BPP,
            '    .kern_classes = %d,' % kern_classes,
            '    .bitmap_format = 0,',
            '};', '',
            'const lv_font_t %s = {' % sym,
            '    .get_glyph_dsc = lv_font_get_glyph_dsc_fmt_txt,',
            '    .get_glyph_bitmap = lv_font_get_bitmap_fmt_txt,',
            '    .line_height = %d,' % asset['line'],
            '    .base_line = %d,' % r['base_line'],
            '    .subpx = LV_FONT_SUBPX_NONE,',
            '    .underline_position = %d,' % r['underline_position'],
            '    .underline_thickness = %d,' % r['underline_thickness'],
            '    .dsc = &font_dsc,',
            '    .fallback = NULL,',
            '    .user_data = NULL,',
            '};', '']
    return '\n'.join(out)


def rasteriser():
    from PIL import __version__ as pil, features
    return 'Pillow %s, FreeType %s, raqm %s, HarfBuzz %s' % (pil, features.version('freetype2'),
                                                             features.version('raqm'), features.version('harfbuzz'))


def sha256(rel):
    with open(os.path.join(ROOT, rel), 'rb') as f:
        return hashlib.sha256(f.read()).hexdigest()


def emit_manifest(items):
    doc = {
        'format': 1,
        'generator': 'firmware/components/ui/fonts/gen_fonts.py',
        'rasteriser': rasteriser(),
        'sources': {fam: {'file': f, 'sha256': sha256(f)} for fam, (f, _lic, _id) in FONT_FILES.items()},
        'assets': {},
    }
    for asset, r in items:
        k = r['kern_classes']
        kern = None
        if k:
            cls = {'%04X' % g[0]: [k['left_map'][i + 1], k['right_map'][i + 1]] for i, g in enumerate(r['glyphs'])
                   if k['left_map'][i + 1] or k['right_map'][i + 1]}
            kern = {'pairs': len(r['kern']), 'scale': k['scale'], 'left_cnt': k['left_cnt'],
                    'right_cnt': k['right_cnt'], 'classes': dict(sorted(cls.items())), 'values': k['values']}
        doc['assets'][asset['id']] = {
            'symbol': asset['symbol'], 'token': asset['token'], 'family': asset['family'],
            'weight': asset['weight'], 'size': asset['size'], 'line': asset['line'], 'base_line': r['base_line'],
            'ascent': r['ascent'], 'descent': r['descent'], 'tracking': asset['tracking'], 'glyphs': asset['glyphs'],
            'tnum': r['tnum'], 'count': len(r['glyphs']), 'bitmap': len(r['bitmap']),
            'empty': ['U+%04X' % c for c in r['empty']],
            'metrics': {'%04X' % g[0]: list(g[1:6]) for g in sorted(r['glyphs'])},
            'kern': kern,
        }
    return dump_manifest(doc)


def dump_manifest(doc):
    """JSON with one glyph (metrics, kerning classes) per line and the kerning matrix one left class per line."""
    def compact(v):
        return json.dumps(v, separators=(', ', ': '))

    def emit(v, ind, key=None):
        pad = ' ' * ind
        if isinstance(v, dict) and key in ('metrics', 'classes'):
            inner = [' ' * (ind + 2) + '%s: %s' % (json.dumps(k), compact(x)) for k, x in v.items()]
            return '{\n' + ',\n'.join(inner) + '\n' + pad + '}'
        if isinstance(v, list) and key == 'values':
            w = doc_right_cnt[0] or 1
            rows = [' ' * (ind + 2) + ', '.join(str(x) for x in v[i:i + w]) for i in range(0, len(v), w)]
            return '[\n' + ',\n'.join(rows) + '\n' + pad + ']'
        if isinstance(v, dict) and v:
            if key == 'kern':
                doc_right_cnt[0] = v['right_cnt']
            inner = [' ' * (ind + 2) + '%s: %s' % (json.dumps(k), emit(x, ind + 2, k)) for k, x in v.items()]
            return '{\n' + ',\n'.join(inner) + '\n' + pad + '}'
        return compact(v)

    doc_right_cnt = [0]
    return emit(doc, 0) + '\n'


def generate(out_dir):
    """Write every asset and the manifest into out_dir; returns {file name: content}."""
    from PIL import features
    if not features.check('raqm'):
        raise GenError('Pillow has no libraqm: the OpenType tnum feature of the text sets cannot be applied '
                       '(see the requirements at the top of this file)')
    with open(os.path.join(ROOT, CORE), encoding='utf-8') as f:
        core = json.load(f)
    items = [(a, build(a)) for a in assets(core)]
    files = {a['symbol'] + '.c': emit_c(a, r) for a, r in items}
    files[MANIFEST] = emit_manifest(items)
    for name, text in files.items():
        with open(os.path.join(out_dir, name), 'w', encoding='utf-8', newline='\n') as f:
            f.write(text)
    return files, items


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split('\n')[0])
    ap.add_argument('--check', action='store_true', help='compare with the committed files, write nothing')
    args = ap.parse_args(argv)
    try:
        if args.check:
            with tempfile.TemporaryDirectory() as tmp:
                files, _ = generate(tmp)
                bad = []
                for name, text in sorted(files.items()):
                    try:
                        with open(os.path.join(HERE, name), encoding='utf-8') as f:
                            if f.read() != text:
                                bad.append(name)
                    except FileNotFoundError:
                        bad.append(name + ' (missing)')
            if bad:
                print('out of date: ' + ', '.join(bad))
                return 1
            print('fonts up to date (%d files)' % len(files))
            return 0
        files, items = generate(HERE)
        for a, r in items:
            print('%-24s %-10s %3d px  %3d glyphs  bitmap %6d bytes  line %3d  base %3d%s' % (
                a['symbol'], a['family'], a['size'], len(r['glyphs']), len(r['bitmap']), a['line'], r['base_line'],
                '  tnum' if r['tnum'] else ''))
        print('wrote %d files to %s' % (len(files), os.path.relpath(HERE, ROOT)))
        return 0
    except GenError as e:
        print('error: %s' % e, file=sys.stderr)
        return 2


if __name__ == '__main__':
    sys.exit(main())
