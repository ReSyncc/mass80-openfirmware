#!/usr/bin/env python3
"""Generate the media widget's glyphs (media_icons.c) from the vendored Lucide icons.

    python3 -I firmware/components/media/icons/gen_icons.py           write ../media_icons.c
    python3 -I firmware/components/media/icons/gen_icons.py --check   exit 1 if media_icons.c is stale
    python3 -I firmware/components/media/icons/gen_icons.py --png DIR also write each glyph as a PNG (review)

docs/contracts/media/README.md "Glyphs": prev, play, pause, next (filled) and note at 28 px, rasterised to A8 bitmaps
and tinted at draw time. design/foundations/icons.md: the transport glyphs are the filled variant -- "the filled
variant fills the closed shapes (the bar of skip-back and skip-forward stays a stroke)" -- and the reference renders
them as one flat shape, the union of the strokes and the filled closed parts (design/reference/keyboard/screens.js
flatIc, design/tools/build_icons.py `_closed`): a closed shape is a rect, circle, ellipse, polygon, or a path whose data
ends with z. The cover placeholder's `note` (Lucide music) is the plain stroke icon. Names are design/assets/icons/
map.json's reference names; the shapes come from design/assets/icons/lucide/ (lucide-static 1.72.0, ISC; the licence
travels in design/assets/icons/lucide/LICENSE).

Rasteriser (the same method as firmware/components/settings_device/icons/gen_icons.py, with fills): Lucide icons are
24 x 24 strokes, 2 px wide, round caps and joins -- every point within 1 unit of the flattened path -- plus, for a
filled glyph, the inside of each closed shape (even-odd over its flattened outline). Each output pixel is the fraction
of a 16 x 16 grid of samples inside, as 0..255. Deterministic, offline; Python 3 and numpy.
"""
import argparse
import json
import math
import os
import re
import sys
import xml.etree.ElementTree as ET

import numpy as np

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, '..', '..', '..', '..'))
MAP = os.path.join(ROOT, 'design', 'assets', 'icons', 'map.json')
SVG_DIR = os.path.join(ROOT, 'design', 'assets', 'icons', 'lucide')
OUT = os.path.join(HERE, '..', 'media_icons.c')

# (reference name, px, filled): every glyph the media widget draws (design/components/keyboard/media-widget.md).
GLYPHS = [
    ('prev', 28, True), ('play', 28, True), ('pause', 28, True), ('next', 28, True),
    ('note', 28, False),
]
SS = 16            # samples per pixel along each axis
HALF_W = 1.0       # half the stroke width, in the 24-unit icon space
SVG_NS = '{http://www.w3.org/2000/svg}'

# ------------------------------------------------------------------------------------------------ SVG geometry
_TOKEN = re.compile(r'[MmLlHhVvCcSsQqTtAaZz]|[-+]?(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?')


def _arc_points(p0, rx, ry, phi_deg, large, sweep, p1):
    """SVG elliptical arc (endpoint form, SVG 1.1 F.6.5) flattened to points after p0."""
    x1, y1 = p0
    x2, y2 = p1
    if rx == 0 or ry == 0:
        return [p1]
    rx, ry = abs(rx), abs(ry)
    phi = math.radians(phi_deg)
    c, s = math.cos(phi), math.sin(phi)
    dx, dy = (x1 - x2) / 2, (y1 - y2) / 2
    x1p, y1p = c * dx + s * dy, -s * dx + c * dy
    lam = (x1p / rx) ** 2 + (y1p / ry) ** 2
    if lam > 1:
        rx, ry = rx * math.sqrt(lam), ry * math.sqrt(lam)
    num = rx * rx * ry * ry - rx * rx * y1p * y1p - ry * ry * x1p * x1p
    den = rx * rx * y1p * y1p + ry * ry * x1p * x1p
    k = math.sqrt(max(0.0, num / den)) if den else 0.0
    if large == sweep:
        k = -k
    cxp, cyp = k * rx * y1p / ry, -k * ry * x1p / rx
    cx, cy = c * cxp - s * cyp + (x1 + x2) / 2, s * cxp + c * cyp + (y1 + y2) / 2

    def ang(ux, uy, vx, vy):
        return math.atan2(ux * vy - uy * vx, ux * vx + uy * vy)

    t1 = ang(1, 0, (x1p - cxp) / rx, (y1p - cyp) / ry)
    dt = ang((x1p - cxp) / rx, (y1p - cyp) / ry, (-x1p - cxp) / rx, (-y1p - cyp) / ry)
    if not sweep and dt > 0:
        dt -= 2 * math.pi
    elif sweep and dt < 0:
        dt += 2 * math.pi
    n = max(8, int(math.ceil(abs(dt) * max(rx, ry) / 0.05)))
    pts = []
    for i in range(1, n + 1):
        t = t1 + dt * i / n
        ex, ey = rx * math.cos(t), ry * math.sin(t)
        pts.append((c * ex - s * ey + cx, s * ex + c * ey + cy))
    pts[-1] = p1
    return pts


def _bezier(p0, ctrl, p1, n=48):
    pts = []
    for i in range(1, n + 1):
        t = i / n
        if len(ctrl) == 1:
            (qx, qy), = ctrl
            x = (1 - t) ** 2 * p0[0] + 2 * (1 - t) * t * qx + t * t * p1[0]
            y = (1 - t) ** 2 * p0[1] + 2 * (1 - t) * t * qy + t * t * p1[1]
        else:
            (ax, ay), (bx, by) = ctrl
            x = (1 - t) ** 3 * p0[0] + 3 * (1 - t) ** 2 * t * ax + 3 * (1 - t) * t * t * bx + t ** 3 * p1[0]
            y = (1 - t) ** 3 * p0[1] + 3 * (1 - t) ** 2 * t * ay + 3 * (1 - t) * t * t * by + t ** 3 * p1[1]
        pts.append((x, y))
    return pts


def path_polylines(d):
    """The subpaths of an SVG path as lists of points (a closed subpath repeats its first point)."""
    toks = _TOKEN.findall(d)
    i, cmd = 0, None
    out, cur = [], []
    x = y = sx = sy = 0.0
    last_c = last_q = None  # reflected control points for S / T

    def num():
        nonlocal i
        v = float(toks[i])
        i += 1
        return v

    def flag():
        # arc flags may be written without separators ("a1 1 0 01-4 4"): take one digit
        nonlocal i
        t = toks[i]
        if t in ('0', '1'):
            i += 1
            return int(t)
        if t[0] in '01' and len(t) > 1 and not t.startswith(('0.', '1.')):
            toks[i] = t[1:]
            return int(t[0])
        i += 1
        return int(float(t))

    while i < len(toks):
        if re.match(r'[A-Za-z]', toks[i]):
            cmd = toks[i]
            i += 1
            if cmd in 'Zz':
                if cur:
                    cur.append((sx, sy))
                    out.append(cur)
                cur = []
                x, y = sx, sy
                last_c = last_q = None
                continue
        if cmd is None:
            raise ValueError('path data does not start with a command: %r' % d)
        rel = cmd.islower()
        C = cmd.upper()
        ox, oy = (x, y) if rel else (0.0, 0.0)
        if C == 'M':
            if cur:
                out.append(cur)
            x, y = ox + num(), oy + num()
            sx, sy = x, y
            cur = [(x, y)]
            cmd = 'l' if rel else 'L'  # further pairs are line-tos
            last_c = last_q = None
        elif C == 'L':
            x, y = ox + num(), oy + num()
            cur.append((x, y))
            last_c = last_q = None
        elif C == 'H':
            x = (x if rel else 0.0) + num()
            cur.append((x, y))
            last_c = last_q = None
        elif C == 'V':
            y = (y if rel else 0.0) + num()
            cur.append((x, y))
            last_c = last_q = None
        elif C == 'C':
            a = (ox + num(), oy + num())
            b = (ox + num(), oy + num())
            p1 = (ox + num(), oy + num())
            cur += _bezier((x, y), (a, b), p1)
            last_c, last_q = b, None
            x, y = p1
        elif C == 'S':
            a = (2 * x - last_c[0], 2 * y - last_c[1]) if last_c else (x, y)
            b = (ox + num(), oy + num())
            p1 = (ox + num(), oy + num())
            cur += _bezier((x, y), (a, b), p1)
            last_c, last_q = b, None
            x, y = p1
        elif C == 'Q':
            q = (ox + num(), oy + num())
            p1 = (ox + num(), oy + num())
            cur += _bezier((x, y), (q,), p1)
            last_q, last_c = q, None
            x, y = p1
        elif C == 'T':
            q = (2 * x - last_q[0], 2 * y - last_q[1]) if last_q else (x, y)
            p1 = (ox + num(), oy + num())
            cur += _bezier((x, y), (q,), p1)
            last_q, last_c = q, None
            x, y = p1
        elif C == 'A':
            rx, ry, rot = num(), num(), num()
            large, sweep = flag(), flag()
            p1 = (ox + num(), oy + num())
            cur += _arc_points((x, y), rx, ry, rot, large, sweep, p1)
            x, y = p1
            last_c = last_q = None
        else:
            raise ValueError('unsupported path command %r' % cmd)
    if cur:
        out.append(cur)
    return out


def _f(el, name, default=None):
    v = el.get(name)
    if v is None:
        if default is None:
            raise ValueError('<%s> without %s' % (el.tag, name))
        return default
    return float(v)


def shapes(svg_path, filled):
    """(polylines to stroke, closed outlines to fill) of one Lucide SVG. With filled, every closed shape (rect, circle,
    ellipse, polygon, a path ending with z) is also filled; otherwise only shapes that say fill="currentColor"."""
    root = ET.parse(svg_path).getroot()
    expect = {'viewBox': '0 0 24 24', 'fill': 'none', 'stroke': 'currentColor', 'stroke-width': '2',
              'stroke-linecap': 'round', 'stroke-linejoin': 'round'}
    for k, v in expect.items():
        if root.get(k) != v:
            raise ValueError('%s: <svg %s="%s"> expected, found %r' % (svg_path, k, v, root.get(k)))
    lines, fills = [], []
    for el in root:
        tag = el.tag.replace(SVG_NS, '')
        fill = el.get('fill', 'none')
        if fill not in ('none', 'currentColor'):
            raise ValueError('%s: fill %r' % (svg_path, fill))
        if tag == 'path':
            d = el.get('d')
            closed = d.rstrip().endswith(('z', 'Z'))
            sub = path_polylines(d)
            lines += sub
            if (filled and closed) or fill == 'currentColor':
                fills.append(sub)
        elif tag in ('circle', 'ellipse'):
            cx, cy = _f(el, 'cx', 0.0), _f(el, 'cy', 0.0)
            rx = _f(el, 'r') if tag == 'circle' else _f(el, 'rx')
            ry = rx if tag == 'circle' else _f(el, 'ry')
            n = max(16, int(math.ceil(2 * math.pi * max(rx, ry) / 0.05)))
            ring = [(cx + rx * math.cos(2 * math.pi * k / n), cy + ry * math.sin(2 * math.pi * k / n))
                    for k in range(n + 1)]
            lines.append(ring)
            if filled or fill == 'currentColor':
                fills.append([ring])
        elif tag == 'line':
            lines.append([(_f(el, 'x1', 0.0), _f(el, 'y1', 0.0)), (_f(el, 'x2', 0.0), _f(el, 'y2', 0.0))])
        elif tag in ('polyline', 'polygon'):
            v = [float(t) for t in re.findall(r'[-+]?(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?', el.get('points'))]
            pts = list(zip(v[0::2], v[1::2]))
            if tag == 'polygon':
                pts.append(pts[0])
                if filled or fill == 'currentColor':
                    fills.append([pts])
            lines.append(pts)
        elif tag == 'rect':
            x, y, w, h = _f(el, 'x', 0.0), _f(el, 'y', 0.0), _f(el, 'width'), _f(el, 'height')
            rx = el.get('rx', el.get('ry'))
            r = min(float(rx), w / 2, h / 2) if rx is not None else 0.0
            if r:
                d = ('M%g %gH%gA%g %g 0 0 1 %g %gV%gA%g %g 0 0 1 %g %gH%gA%g %g 0 0 1 %g %gV%gA%g %g 0 0 1 %g %gZ'
                     % (x + r, y, x + w - r, r, r, x + w, y + r, y + h - r, r, r, x + w - r, y + h, x + r, r, r,
                        x, y + h - r, y + r, r, r, x + r, y))
                sub = path_polylines(d)
            else:
                sub = [[(x, y), (x + w, y), (x + w, y + h), (x, y + h), (x, y)]]
            lines += sub
            if filled or fill == 'currentColor':
                fills.append(sub)
        else:
            raise ValueError('%s: unsupported element <%s>' % (svg_path, tag))
    return lines, fills


# ------------------------------------------------------------------------------------------------ rasteriser
def _inside_even_odd(subpaths, px, py):
    """Sample points inside one closed shape (its subpaths together, even-odd)."""
    inside = np.zeros(px.shape, dtype=bool)
    for pts in subpaths:
        if pts[0] != pts[-1]:
            pts = pts + [pts[0]]
        for (ax, ay), (bx, by) in zip(pts, pts[1:]):
            if ay == by:
                continue
            crosses = (ay > py) != (by > py)
            xi = ax + (py - ay) * (bx - ax) / (by - ay)
            inside ^= crosses & (px < xi)
    return inside


def rasterize(svg_path, size, filled):
    """size x size alpha (uint8) of one icon."""
    lines, fills = shapes(svg_path, filled)
    n = size * SS
    c = (np.arange(n) + 0.5) * (24.0 / n)            # sample centres in icon units
    px, py = np.meshgrid(c, c)                       # [row, col] -> (x, y)
    best = np.full((n, n), np.inf)
    for pts in lines:
        if len(pts) == 1:
            pts = pts * 2
        for (ax, ay), (bx, by) in zip(pts, pts[1:]):
            dx, dy = bx - ax, by - ay
            ll = dx * dx + dy * dy
            if ll == 0:
                d2 = (px - ax) ** 2 + (py - ay) ** 2
            else:
                t = np.clip(((px - ax) * dx + (py - ay) * dy) / ll, 0.0, 1.0)
                d2 = (px - ax - t * dx) ** 2 + (py - ay - t * dy) ** 2
            np.minimum(best, d2, out=best)
    inside = best <= HALF_W * HALF_W
    for shape in fills:
        inside |= _inside_even_odd(shape, px, py)
    cov = inside.reshape(size, SS, size, SS).mean(axis=(1, 3))
    return np.rint(cov * 255).astype(np.uint8)


# ------------------------------------------------------------------------------------------------ output
def build():
    with open(MAP, encoding='utf-8') as f:
        m = json.load(f)
    out = [
        '/* generated by icons/gen_icons.py from design/assets/icons (Lucide 1.72.0, ISC: design/assets/icons/lucide/'
        'LICENSE) -- do not edit.\n'
        ' * The media widget\'s glyphs as alpha-only bitmaps (A8), tinted at draw time (media_icons.h). */\n',
        '#include "media_icons.h"\n\n',
    ]
    rows, pngs, total = [], {}, 0
    for name, size, filled in GLYPHS:
        lucide = m[name]
        a = rasterize(os.path.join(SVG_DIR, lucide + '.svg'), size, filled)
        sym = 'MEDIA_ICON_%s_%d' % (name.upper(), size)
        body = ',\n'.join('    ' + ', '.join('0x%02x' % v for v in a[r]) for r in range(size))
        out.append('/* %s (lucide %s%s), %d x %d */\nstatic const uint8_t %s[%d] = {\n%s,\n};\n\n'
                   % (name, lucide, ', filled' if filled else '', size, size, sym, size * size, body))
        rows.append('    {"%s", %d, %s},\n' % (name, size, sym))
        pngs['%s_%d' % (name, size)] = a
        total += size * size
    out.append('const media_icon_t MEDIA_ICONS[] = {\n%s};\nconst size_t MEDIA_ICON_COUNT = %d; /* %d bytes of pixels */'
               '\n' % (''.join(rows), len(rows), total))
    return ''.join(out), pngs


def main():
    ap = argparse.ArgumentParser(description=__doc__.split('\n')[0])
    ap.add_argument('--check', action='store_true', help='exit 1 if media_icons.c differs from what would be generated')
    ap.add_argument('--png', metavar='DIR', help='also write every glyph as a grey-scale PNG into DIR (review)')
    a = ap.parse_args()
    text, pngs = build()
    if a.png:
        from PIL import Image
        os.makedirs(a.png, exist_ok=True)
        for k, v in pngs.items():
            Image.fromarray(255 - v, 'L').resize((v.shape[1] * 8, v.shape[0] * 8), Image.NEAREST).save(
                os.path.join(a.png, k + '.png'))
    if a.check:
        try:
            with open(OUT, encoding='utf-8') as f:
                same = f.read() == text
        except OSError:
            same = False
        if not same:
            print('media_icons.c is stale: run %s' % os.path.relpath(__file__, ROOT), file=sys.stderr)
            return 1
        return 0
    with open(OUT, 'w', encoding='utf-8') as f:
        f.write(text)
    print('wrote %s (%d glyphs)' % (os.path.relpath(OUT, ROOT), len(GLYPHS)))
    return 0


if __name__ == '__main__':
    sys.exit(main())
