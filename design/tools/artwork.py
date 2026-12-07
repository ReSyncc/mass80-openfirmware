#!/usr/bin/env python3
"""Starter wallpapers, the app icon and the menu-bar icon: SVG sources, PNG renders and contact sheets.

    .venv/bin/python design/tools/artwork.py                    # everything
    .venv/bin/python design/tools/artwork.py --only wallpapers  # or: icons

Writes design/assets/wallpapers/ and design/assets/app-icon/. The SVGs are the sources and are written by this
script; the PNGs are rendered from them with headless Chrome ($CHROME, else the macOS default location); the
contact sheets are composed with Pillow from those renders. Geometry is computed, and the only pseudo-random
choices use fixed seeds, so a re-run reproduces the same files. Exits 77 when Chrome is not found.
"""
import argparse
import json
import math
import os
import random
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFont

ROOT = Path(__file__).resolve().parents[1]          # design/
WALL_DIR = ROOT / 'assets' / 'wallpapers'
ICON_DIR = ROOT / 'assets' / 'app-icon'
DEFAULT_CHROME = '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome'
SIDE = 480


# ---------------------------------------------------------------------------------------------------------------
# small helpers

def num(v):
    """A coordinate for SVG: at most one decimal, no trailing zero."""
    s = '%.1f' % v
    if s.endswith('.0'):
        s = s[:-2]
    return '0' if s == '-0' else s


def rgb(h):
    h = h.lstrip('#')
    return tuple(int(h[i:i + 2], 16) for i in (0, 2, 4))


def hexc(c):
    return '#%02x%02x%02x' % tuple(int(round(max(0, min(255, v)))) for v in c)


def mix(a, b, t):
    """a mixed toward b by t (0..1), 8-bit sRGB channels, like color-mix(in srgb)."""
    ca, cb = rgb(a), rgb(b)
    return hexc([ca[i] + (cb[i] - ca[i]) * t for i in range(3)])


def svg_doc(w, h, body, title):
    return ('<svg xmlns="http://www.w3.org/2000/svg" width="%d" height="%d" viewBox="0 0 %d %d">'
            '<title>%s</title>%s</svg>\n' % (w, h, w, h, title, ''.join(body)))


def poly(points, fill, extra=''):
    d = 'M' + 'L'.join('%s %s' % (num(x), num(y)) for x, y in points) + 'Z'
    return '<path d="%s" fill="%s"%s/>' % (d, fill, extra)


def rect(x, y, w, h, fill, extra=''):
    return '<rect x="%s" y="%s" width="%s" height="%s" fill="%s"%s/>' % (num(x), num(y), num(w), num(h), fill, extra)


def circle(cx, cy, r, fill, extra=''):
    return '<circle cx="%s" cy="%s" r="%s" fill="%s"%s/>' % (num(cx), num(cy), num(r), fill, extra)


def stepped_bands(top, bottom, stops):
    """Horizontal flat bands from y=top to y=bottom. stops: list of (height, colour) from the top; the first band
    takes whatever height the others leave."""
    rest = (bottom - top) - sum(h for h, _ in stops[1:])
    out, y = [], top
    for i, (h, c) in enumerate(stops):
        hh = rest if i == 0 else h
        out.append(rect(0, y, SIDE, hh + 0.5, c))  # +0.5 hides seams between bands
        y += hh
    return out


# ---------------------------------------------------------------------------------------------------------------
# contours: marching squares over a sampled field, linked into closed loops

def _rdp(points, eps):
    if len(points) < 3:
        return points
    a, b = np.array(points[0]), np.array(points[-1])
    ab = b - a
    L = np.hypot(*ab)
    pts = np.array(points)
    if L == 0:
        d = np.hypot(*(pts - a).T)
    else:
        q = pts - a
        d = np.abs(ab[0] * q[:, 1] - ab[1] * q[:, 0]) / L
    i = int(np.argmax(d))
    if d[i] > eps:
        return _rdp(points[:i + 1], eps)[:-1] + _rdp(points[i:], eps)
    return [points[0], points[-1]]


def contour_loops(field, level, step, origin, eps=1.2):
    """Closed contour loops of `field` at `level`. The field is sampled every `step` px starting at (origin,
    origin), and its outermost ring is set low so every loop closes. Returns lists of (x, y) in px."""
    v = field
    ny, nx = v.shape
    above = v > level
    adj = {}

    def pt(key):
        kind, j, i = key
        if kind == 'h':
            a, b = v[j, i], v[j, i + 1]
            t = (level - a) / (b - a)
            return (origin + (i + t) * step, origin + j * step)
        a, b = v[j, i], v[j + 1, i]
        t = (level - a) / (b - a)
        return (origin + i * step, origin + (j + t) * step)

    def link(a, b):
        adj.setdefault(a, []).append(b)
        adj.setdefault(b, []).append(a)

    for j in range(ny - 1):
        for i in range(nx - 1):
            c = (above[j, i] * 1) | (above[j, i + 1] * 2) | (above[j + 1, i + 1] * 4) | (above[j + 1, i] * 8)
            if c in (0, 15):
                continue
            T, R, B, Lf = ('h', j, i), ('v', j, i + 1), ('h', j + 1, i), ('v', j, i)
            centre = (v[j, i] + v[j, i + 1] + v[j + 1, i] + v[j + 1, i + 1]) / 4 > level
            segs = {1: [(Lf, T)], 2: [(T, R)], 3: [(Lf, R)], 4: [(R, B)], 6: [(T, B)], 7: [(Lf, B)],
                    8: [(Lf, B)], 9: [(T, B)], 11: [(R, B)], 12: [(Lf, R)], 13: [(T, R)], 14: [(Lf, T)],
                    5: [(T, R), (Lf, B)] if centre else [(Lf, T), (R, B)],
                    10: [(Lf, T), (R, B)] if centre else [(T, R), (Lf, B)]}[c]
            for a, b in segs:
                link(a, b)
    loops, seen = [], set()
    for start in adj:
        if start in seen:
            continue
        loop, prev, cur = [], None, start
        while True:
            seen.add(cur)
            loop.append(pt(cur))
            nxt = [k for k in adj[cur] if k != prev]
            if not nxt:
                break
            prev, cur = cur, nxt[0]
            if cur == start:
                break
        if len(loop) > 3:
            simp = _rdp(loop + [loop[0]], eps)[:-1]
            loops.append(simp if len(simp) >= 3 else loop)
    return loops


def smooth_loop(points):
    """Closed path through the midpoints of a polygon, with the vertices as quadratic control points."""
    n = len(points)
    mids = [((points[i][0] + points[(i + 1) % n][0]) / 2, (points[i][1] + points[(i + 1) % n][1]) / 2)
            for i in range(n)]
    d = ['M%s %s' % (num(mids[-1][0]), num(mids[-1][1]))]
    for i in range(n):
        d.append('Q%s %s %s %s' % (num(points[i][0]), num(points[i][1]), num(mids[i][0]), num(mids[i][1])))
    return ''.join(d) + 'Z'


# ---------------------------------------------------------------------------------------------------------------
# wallpapers. Shared grammar: flat fills and visible tone steps (no smooth gradient, so RGB565 cannot band),
# 1 px line work, one accent body in the paired theme's accent, structure kept to the lower third and the edges
# so the clock (y 140-276), the date (y 288-308) and the chip (y 16-40) sit on a calm field. Colours are set
# brighter than the final look, since the computer darkens a wallpaper by about 40 % before sending it.

def wp_contour():
    """Graphite: a topographic sheet. Hypsometric tints in flat steps, contour hairlines with heavier index
    lines every fifth level, the summit ring in amber."""
    step, origin = 3, -15
    xs = origin + np.arange(0, (SIDE - 2 * origin) // step + 1) * step
    X, Y = np.meshgrid(xs, xs)

    def g(cx, cy, sx, sy, a, deg=0):
        c, s = math.cos(math.radians(deg)), math.sin(math.radians(deg))
        u, v = (X - cx) * c + (Y - cy) * s, -(X - cx) * s + (Y - cy) * c
        return a * np.exp(-((u / sx) ** 2 + (v / sy) ** 2) / 2)

    f = (g(30, 570, 210, 170, 1.30)            # massif, summit off the bottom-left corner
         + g(250, 468, 170, 34, 0.32, -12)     # spur running from it toward the peak
         + g(392, 402, 58, 46, 0.95, 20)       # the peak, lower right
         + g(545, 300, 100, 150, 0.55)         # right flank
         + g(520, -70, 190, 120, 0.82, -15)    # hill off the top-right corner
         + 0.034 * np.sin(X / 23 + 1.4 * np.sin(Y / 41)) + 0.028 * np.sin(Y / 31 - X / 57)
         + 0.012 * np.sin((X + Y) / 13))
    f[0, :] = f[-1, :] = f[:, 0] = f[:, -1] = -1
    bg = '#151a20'
    levels = [0.15 + 0.07 * k for k in range(20)]
    body = [rect(0, 0, SIDE, SIDE, bg)]
    top_closed = None
    for k, lv in enumerate(levels):
        loops = contour_loops(f, lv, step, origin, eps=0.8)
        if not loops:
            break
        t = k / 15
        fill = mix(bg, '#2c3440', min(1, t))
        line = mix('#252c36', '#6b7787', min(1, t))
        index = k % 5 == 4
        d = ''.join(smooth_loop(lp) for lp in loops)
        body.append('<path d="%s" fill="%s" fill-rule="evenodd" stroke="%s" stroke-width="%s"/>'
                    % (d, fill, mix(line, '#8d99a8', 0.35) if index else line, '1.75' if index else '1'))
        inside = [lp for lp in loops if all(2 < x < SIDE - 2 and 2 < y < SIDE - 2 for x, y in lp)]
        if inside:
            top_closed = inside
    if top_closed:
        d = ''.join(smooth_loop(lp) for lp in top_closed)
        body.append('<path d="%s" fill="none" stroke="#ffae31" stroke-width="2"/>' % d)
    return body


def wp_orbit():
    """Midnight: a planet's limb at the bottom, lit in stepped rings, a faint survey grid of dots in the sky with
    a few brighter stars on it, and one blue moon on a hairline orbit."""
    body = [rect(0, 0, SIDE, SIDE, '#121a36')]
    cx, cy, r = 240, 1240, 880
    grid = []
    for j in range(20):
        for i in range(20):
            x, y = 12 + i * 24, 12 + j * 24
            if math.hypot(x - cx, y - cy) > r + 30:
                grid.append('M%d %dh0' % (x, y))
    body.append('<path d="%s" stroke="#2a3866" stroke-width="2" stroke-linecap="round"/>' % ''.join(grid))
    # stars on grid points, kept clear of both clock layouts (idle x 64-416 y 120-324; widgets x 120-360 y 8-124)
    stars = [(1, 3, 1.9), (4, 1, 1.2), (3, 4, 1.2), (2, 8, 1.2), (0, 11, 1.2), (1, 12, 1.2),
             (16, 1, 1.2), (15, 4, 1.2), (18, 4, 1.9), (18, 7, 1.2), (19, 9, 1.2), (17, 12, 1.2)]
    for i, j, s in stars:
        body.append(circle(12 + i * 24, 12 + j * 24, s, '#93a6da'))
    for dr, c in ((28, '#152043'), (15, '#18254d'), (6, '#1c2b59')):
        body.append(circle(cx, cy, r + dr, c))
    for dr, c in ((0, '#4569b8'), (-3, '#24376c'), (-9, '#1a274f'), (-22, '#131c3c'), (-46, '#0e152e')):
        body.append(circle(cx, cy, r + dr, c))
    rot = -7
    ex, ey, rx, ry = 240, 372, 330, 56
    body.append('<ellipse cx="%d" cy="%d" rx="%d" ry="%d" transform="rotate(%d %d %d)" fill="none" '
                'stroke="#34488a" stroke-width="1"/>' % (ex, ey, rx, ry, rot, ex, ey))
    a, ca, sa = math.radians(-50), math.cos(math.radians(rot)), math.sin(math.radians(rot))
    px, py = rx * math.cos(a), ry * math.sin(a)
    mx, my = ex + px * ca - py * sa, ey + px * sa + py * ca
    body.append(circle(mx, my, 13, '#121a36'))
    body.append(circle(mx, my, 8, '#5ab2ff'))
    return body


def wp_tide():
    """Ember: a coral sun on the horizon over a dark sea, a low headland on the left; the sun's reflection is a
    column of segmented dashes that widen toward the viewer; the sky warms in narrowing bands."""
    hz = 362
    body = ['<defs><clipPath id="sky"><rect width="480" height="%d"/></clipPath></defs>' % hz]
    body += stepped_bands(0, hz, [(0, '#1e1512'), (30, '#231713'), (22, '#291a15'), (16, '#301d16'),
                                  (12, '#382018'), (9, '#412419'), (6, '#4b281a')])
    sx = 318
    for rr, c in ((70, '#36201a'), (55, '#43251b'), (40, '#ff7d4a')):
        body.append(circle(sx, hz, rr, c, ' clip-path="url(#sky)"'))
    body.append(poly([(-4, hz), (-4, hz - 18), (34, hz - 18), (52, hz - 11), (118, hz - 11), (150, hz)], '#170f0c'))
    body.append(rect(0, hz, SIDE, SIDE - hz, '#1a120f'))
    rnd = random.Random(7)
    dashes, swell = [], []
    for k in range(11):
        y = hz + 4 + 4 * k + 1.25 * k * k
        if y > 474:
            break
        th = 1.5 + 0.32 * k
        half = 12 + 6.5 * k
        seg, gap = 9 + 2.2 * k, 4 + 1.1 * k
        col = mix('#ff7d4a', '#1a120f', 0.10 + 0.075 * k)
        x = sx - half + rnd.uniform(0, gap)
        while x < sx + half:
            w = min(seg * rnd.uniform(0.6, 1.25), sx + half - x)
            if w > 2:
                dashes.append(rect(x, y, w, th, col))
            x += w + gap
        if k % 2 == 1:
            swell.append(rect(0, y + th / 2, SIDE, 1, '#24180f'))
    return body + swell + dashes


def _pleats(C, ds, light, shade):
    """Nested diamonds about C, each split down the middle: a pleated paper peak, lit and shaded faces swapping
    at every fold."""
    out = []
    for k, dd in enumerate(ds):
        top, right, bottom, left = (C[0], C[1] - dd), (C[0] + dd, C[1]), (C[0], C[1] + dd), (C[0] - dd, C[1])
        a, b = (light[k % len(light)], shade[k % len(shade)])
        if k % 2:
            a, b = b, a
        out.append(poly([top, bottom, left], a))
        out.append(poly([top, right, bottom], b))
    return out


def wp_fold():
    """Paper: graph paper folded into a range of pleated peaks, flat cool greys with the faces swapping light and
    shade at every fold; the tip of the tallest peak is folded back to show the orange underside."""
    body = [rect(0, 0, SIDE, SIDE, '#606a76')]
    grid = ''.join('M%d 0V480' % x for x in range(24, 480, 24)) + ''.join('M0 %dH480' % y for y in range(24, 480, 24))
    body.append('<path d="%s" stroke="#68727e" stroke-width="1"/>' % grid)
    back_l, back_s = ['#7d8793', '#88929e'], ['#6a7480', '#727c88']
    body += _pleats((92, 522), [178, 150, 124, 100, 78, 58], back_l, back_s)
    body += _pleats((498, 530), [160, 134, 110, 88, 68], back_l, back_s)
    A, ds = (318, 548), [228, 196, 166, 138, 112, 88, 66, 46]
    tip = 28
    fold_y = A[1] - ds[0] + tip
    body.append('<defs><clipPath id="cut"><rect y="%d" width="480" height="%d"/></clipPath></defs>'
                % (fold_y, SIDE - fold_y))
    body.append('<g clip-path="url(#cut)">%s</g>'
                % ''.join(_pleats(A, ds, ['#aab3be', '#bcc4cd', '#c9d0d8'], ['#6f7985', '#77818d', '#7e8894'])))
    # the folded-down tip: the underside, mirrored below the fold line
    body.append(poly([(A[0] - tip, fold_y), (A[0], fold_y), (A[0], fold_y + tip)], '#a84508'))
    body.append(poly([(A[0], fold_y), (A[0] + tip, fold_y), (A[0], fold_y + tip)], '#d65a0e'))
    return body


def wp_phase():
    """Slate: a moon in halftone. Silver dots on a 10 px grid, in seven fixed sizes, shade a sphere lit from the
    upper right, so the crescent's soft terminator is made of hard dots and cannot band."""
    body = [rect(0, 0, SIDE, SIDE, '#1a1a1a')]
    C, R = (372, 500), 196
    L = np.array([0.55, -0.62, 0.56])
    L = L / np.linalg.norm(L)
    sizes = {}
    pitch = 10
    for j in range(SIDE // pitch):
        for i in range(SIDE // pitch):
            x, y = pitch / 2 + i * pitch, pitch / 2 + j * pitch
            dx, dy = (x - C[0]) / R, (y - C[1]) / R
            rr = dx * dx + dy * dy
            if rr >= 1:
                continue
            n = np.array([dx, dy, math.sqrt(1 - rr)])
            s = float(n @ L)
            lvl = int(max(0.0, s) * 8)
            if lvl < 1:
                continue
            sizes.setdefault(min(lvl, 7), []).append((x, y))
    body.append(circle(C[0], C[1], R + 0.5, '#1e1e1e'))
    for lvl in sorted(sizes):
        d = ''.join('M%s %sh0' % (num(x), num(y)) for x, y in sizes[lvl])
        body.append('<path d="%s" stroke="%s" stroke-width="%s" stroke-linecap="round"/>'
                    % (d, mix('#808386', '#d4d7d4', (lvl - 1) / 6), num(1.4 + lvl * 1.0)))
    body.append(circle(C[0], C[1], R + 14, 'none', ' stroke="#2a2a2a" stroke-width="1"'))
    return body


HUES = ['#ff5d5a', '#ff9a39', '#ffd342', '#4adb7b', '#39d7c6', '#5aa6ff', '#ad8eff', '#ff75b5']


def wp_lanes():
    """Free choice: the eight named hues as a bundle of parallel lanes. They enter from the left, run level
    under the date, and turn down off the bottom edge on concentric bends, like a ribbon cable or a transit map."""
    body = [rect(0, 0, SIDE, SIDE, '#13171c')]
    grid = ''.join('M%d %dh0' % (x, y) for y in range(12, 480, 24) for x in range(12, 480, 24))
    body.append('<path d="%s" stroke="#1f252d" stroke-width="2" stroke-linecap="round"/>' % grid)
    s, w = 9, 3
    cx, cy = 300, 470          # shared centre of the bends
    for i, hue in enumerate(HUES):
        R = 44 + s * (7 - i)
        y0 = cy - R            # level run
        turn = math.radians(50)
        ax, ay = cx + R * math.sin(turn), cy - R * math.cos(turn)
        # after the bend, straight on at the bend's exit angle until past the bottom edge
        dx, dy = math.cos(turn), math.sin(turn)
        tlen = (500 - ay) / dy
        ex, ey = ax + dx * tlen, ay + dy * tlen
        d = 'M-8 %sH%sA%s %s 0 0 1 %s %sL%s %s' % (num(y0), num(cx), num(R), num(R), num(ax), num(ay), num(ex), num(ey))
        body.append('<path d="%s" fill="none" stroke="%s" stroke-width="%d"/>' % (d, hue, w))
    return body


WALLPAPERS = [
    # id, name, builder, suits, accent for the sheet's page mark, one-line description
    ('contour', 'Contour', wp_contour, ['graphite'], '#ffae31',
     'A topographic sheet: stepped elevation tints, contour hairlines with heavier index lines, an amber summit ring.'),
    ('phase', 'Phase', wp_phase, ['slate', 'graphite'], '#dee3de',
     'A moon in halftone: silver dots in seven fixed sizes shade a gibbous moon lit from the upper right.'),
    ('orbit', 'Orbit', wp_orbit, ['midnight'], '#5ab2ff',
     'A planet limb lit in stepped rings, a faint dot grid of sky, one blue moon on a hairline orbit.'),
    ('tide', 'Tide', wp_tide, ['ember'], '#ff7d4a',
     'A coral sun on the horizon over a dark sea; its reflection is a column of segmented dashes.'),
    ('fold', 'Fold', wp_fold, ['paper'], '#c64d08',
     'Graph paper pleated into a square pyramid in the lower corner: lit and shaded faces, an orange apex.'),
    ('lanes', 'Lanes', wp_lanes, ['graphite', 'midnight', 'slate', 'ember'], '#ffae31',
     'The eight named hues as parallel lanes that run level under the date and bend away off the bottom edge.'),
]


# ---------------------------------------------------------------------------------------------------------------
# rendering with headless Chrome

def find_chrome():
    c = os.environ.get('CHROME') or DEFAULT_CHROME
    path = c if os.path.sep in c else shutil.which(c)
    return path if path and os.path.isfile(path) and os.access(path, os.X_OK) else None


def chrome_shot(chrome, html, w, h):
    """Screenshot an HTML string (transparent page background) at w x h CSS px, scale 1. Returns an RGBA image."""
    with tempfile.TemporaryDirectory(prefix='m80-art-') as tmp:
        page = Path(tmp) / 'page.html'
        page.write_text(html)
        out = Path(tmp) / 'out.png'
        for _ in range(3):
            subprocess.run([chrome, '--headless=new', '--disable-gpu', '--hide-scrollbars', '--no-first-run',
                            '--no-default-browser-check', '--disable-extensions', '--force-device-scale-factor=1',
                            '--default-background-color=00000000', '--user-data-dir=' + str(Path(tmp) / 'p'),
                            '--window-size=%d,%d' % (w, h), '--screenshot=' + str(out), page.as_uri()],
                           stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=120)
            if out.exists() and out.stat().st_size:
                return Image.open(out).convert('RGBA').copy()
    raise RuntimeError('chrome did not produce a screenshot')


def render_svgs(chrome, items, max_w=3000):
    """items: list of (svg_path, size). Renders every SVG at size x size in one Chrome screenshot (rows wrap at
    max_w) and returns the images in order."""
    x = y = row_h = 0
    cells, tags = [], []
    for path, s in items:
        if x and x + s > max_w:
            x, y, row_h = 0, y + row_h + 8, 0
        cells.append((x, y, s))
        tags.append('<img src="%s" width="%d" height="%d" style="position:absolute;left:%dpx;top:%dpx">'
                    % (Path(path).resolve().as_uri(), s, s, x, y))
        x += s + 8
        row_h = max(row_h, s)
    html = ('<!doctype html><html><head><meta charset="utf-8"><style>html,body{margin:0;background:transparent}'
            '</style></head><body>%s</body></html>' % ''.join(tags))
    shot = chrome_shot(chrome, html, max_w, max(y + row_h, 200))
    return [shot.crop((cx, cy, cx + s, cy + s)) for cx, cy, s in cells]


# ---------------------------------------------------------------------------------------------------------------
# app icon and menu-bar glyphs. Each app icon is a full-bleed 1024 square (macOS applies its own mask; everything
# that matters sits inside the central 80 %, x and y 102-922); the PNGs get rounded corners drawn in (radius
# 22.5 % of the side), for Windows and for previews. Each menu-bar glyph is pure black on transparent, drawn in
# the central 16 x 16 of a 22 x 22 canvas on whole pixels, so it is crisp at 1x (22 px) and 2x (44 px).

ICON = 1024
PLATE = '#181c21'
AMBER = '#ffae31'
UNLIT = '#353d49'


def rrect(x, y, w, h, r, fill, extra=''):
    return '<rect x="%s" y="%s" width="%s" height="%s" rx="%s" fill="%s"%s/>' % (
        num(x), num(y), num(w), num(h), num(r), fill, extra)


def icon_tiles():
    """A 2 x 2 grid of Quick Actions tiles, one on: the solid amber block of a toggle that is on."""
    s, gap = 300, 44
    x0 = (ICON - (2 * s + gap)) / 2
    body = [rect(0, 0, ICON, ICON, PLATE)]
    for j in range(2):
        for i in range(2):
            on = (i, j) == (1, 0)
            body.append(rrect(x0 + i * (s + gap), x0 + j * (s + gap), s, s, 64, AMBER if on else UNLIT))
    return body


def icon_gauge():
    """The segmented bar bent around the square screen: twelve segments, nine lit, reading clockwise."""
    c, gap = 136, 28
    x0 = (ICON - (4 * c + 3 * gap)) / 2
    order = [(0, 0), (1, 0), (2, 0), (3, 0), (3, 1), (3, 2), (3, 3), (2, 3), (1, 3), (0, 3), (0, 2), (0, 1)]
    body = [rect(0, 0, ICON, ICON, PLATE)]
    for k, (i, j) in enumerate(order):
        body.append(rrect(x0 + i * (c + gap), x0 + j * (c + gap), c, c, 20, AMBER if k < 9 else UNLIT))
    return body


def icon_keycap():
    """An amber keycap from above: the skirt, and the top face set high on it, catching one highlight edge."""
    body = [rect(0, 0, ICON, ICON, PLATE)]
    body.append(rrect(196, 212, 632, 616, 120, '#b8731a'))
    body.append(rrect(276, 236, 472, 452, 84, AMBER))
    body.append('<path d="M%d 244H%d" stroke="#ffcf7a" stroke-width="10" stroke-linecap="round"/>' % (360, 664))
    return body


# Menu-bar glyphs, 22 x 22, glyph inside x and y 3-19, on whole pixels: 'on' parts filled, 'off' parts
# outlined with a 1 px line (2 px at 2x).
G = '#000000'


def g_outline(x, y, w, h, r, sw=1):
    i = sw / 2
    return rrect(x + i, y + i, w - sw, h - sw, max(0, r - i), 'none', ' stroke="%s" stroke-width="%s"' % (G, num(sw)))


def glyph_tiles():
    body = []
    for j in range(2):
        for i in range(2):
            x, y = 3 + i * 9, 3 + j * 9
            body.append(rrect(x, y, 7, 7, 1.5, G) if (i, j) == (1, 0) else g_outline(x, y, 7, 7, 1.5))
    return body


def glyph_gauge():
    body = []
    order = [(0, 0), (1, 0), (2, 0), (2, 1), (2, 2), (1, 2), (0, 2), (0, 1)]
    for k, (i, j) in enumerate(order):
        x, y = 3 + i * 6, 3 + j * 6
        body.append(rrect(x, y, 4, 4, 0.75, G) if k < 6 else g_outline(x, y, 4, 4, 0.75))
    return body


def glyph_keycap():
    return [g_outline(3, 3, 16, 16, 4), rrect(6, 5, 10, 8, 2, G)]


ICONS = [
    # letter, name, app icon, menu-bar glyph, the idea in one line
    ('a', 'Tiles', icon_tiles, glyph_tiles,
     'Four Quick Actions tiles, one switched on: the solid amber block a toggle shows when it is on.'),
    ('b', 'Gauge', icon_gauge, glyph_gauge,
     'The segmented bar bent around the square screen, nine of twelve segments lit: a square instrument.'),
    ('c', 'Keycap', icon_keycap, glyph_keycap,
     'An amber keycap seen from above, the top face set high on the skirt, one highlight edge.'),
]
ICON_SIZES = [1024, 128, 64, 32, 16]


def round_mask(img, radius_frac=0.225, ss=8):
    """Draw rounded corners into a square image: an anti-aliased rounded-rectangle alpha mask."""
    n = img.width
    m = Image.new('L', (n * ss, n * ss), 0)
    ImageDraw.Draw(m).rounded_rectangle((0, 0, n * ss - 1, n * ss - 1), radius=radius_frac * n * ss, fill=255)
    m = m.resize((n, n), Image.LANCZOS)
    out = img.convert('RGBA')
    a = np.minimum(np.asarray(out.getchannel('A')), np.asarray(m))
    out.putalpha(Image.fromarray(a.astype(np.uint8), 'L'))
    return out


# ---------------------------------------------------------------------------------------------------------------
# the chosen icon: B, Gauge (owner's decision, 2026-11-13), finalised into final/
#
# Scaled down from 1024, the gauge's 28-unit gaps fall to a blurred pixel or less at 64 px and below, and the
# segments run together at 16 and 24. So 16, 24, 32, 48 and 64 are drawn again for their own pixel grid:
# whole-pixel segments and gaps, the plate corners drawn in, and at 16 and 24 a 3 x 3 ring (eight segments, six
# lit) in place of the 4 x 4 ring (twelve, nine lit). From 128 px up the large artwork is scaled. Spans are
# (start, length) along each axis, in px.

FINAL_DIR = ICON_DIR / 'final'
CHOSEN = 'b'
CORNER = 0.225
FINAL_SIZES = [16, 24, 32, 48, 64, 128, 256, 512, 1024]
SMALL_GAUGE = {
    16: [(2, 3), (6, 4), (11, 3)],
    24: [(3, 5), (9, 6), (16, 5)],
    32: [(3, 5), (10, 5), (17, 5), (24, 5)],
    48: [(7, 7), (16, 7), (25, 7), (34, 7)],
    64: [(11, 9), (22, 9), (33, 9), (44, 9)],
}
TRAY_SIZES = [16, 24, 32]      # Windows tray at 100, 150 and 200 %: the 16 x 16 glyph area filling the canvas
MENUBAR_SIZES = [22, 44]       # macOS menu bar at 1x and 2x: the 22 x 22 canvas


def icon_gauge_rounded():
    """The 1024 artwork with the plate's corners drawn in, transparent outside: for Windows and the web."""
    return [rrect(0, 0, ICON, ICON, ICON * CORNER, PLATE)] + icon_gauge()[1:]


def icon_gauge_small(n):
    """The gauge drawn for an n px grid: whole-pixel segments and gaps, corners drawn in."""
    spans = SMALL_GAUGE[n]
    k = len(spans)
    ring = ([(i, 0) for i in range(k)] + [(k - 1, j) for j in range(1, k)]
            + [(i, k - 1) for i in range(k - 2, -1, -1)] + [(0, j) for j in range(k - 2, 0, -1)])
    lit = len(ring) * 3 // 4
    r = 0 if n <= 32 else 1
    body = [rrect(0, 0, n, n, n * CORNER, PLATE)]
    for idx, (i, j) in enumerate(ring):
        (x, w), (y, h) = spans[i], spans[j]
        body.append(rrect(x, y, w, h, r, AMBER if idx < lit else UNLIT))
    return body


def tray_svg(n):
    """The menu-bar glyph cropped to its 16 x 16 area and redrawn in n px coordinates for a Windows tray, so the
    segments and the 2 px outline of an unlit segment (1 px at 16) stay on whole pixels at 16, 24 and 32."""
    k, sw = n / 16, (1 if n == 16 else 2)
    order = [(0, 0), (1, 0), (2, 0), (2, 1), (2, 2), (1, 2), (0, 2), (0, 1)]
    body = []
    for idx, (i, j) in enumerate(order):
        x, y, c, r = 6 * i * k, 6 * j * k, 4 * k, 0.75 * k
        if idx < 6:
            body.append(rrect(x, y, c, c, r, G))
        else:
            body.append(rrect(x + sw / 2, y + sw / 2, c - sw, c - sw, max(0, r - sw / 2), 'none',
                              ' stroke="%s" stroke-width="%d"' % (G, sw)))
    return '<svg xmlns="http://www.w3.org/2000/svg" width="%d" height="%d" viewBox="0 0 %d %d">%s</svg>\n' % (
        n, n, n, n, ''.join(body))


def write_final(chrome):
    FINAL_DIR.mkdir(parents=True, exist_ok=True)
    name = 'MASS80 Manager'
    letter, label, app, glyph, _ = next(c for c in ICONS if c[0] == CHOSEN)
    # app-icon.svg is byte-for-byte icon-b.svg; menubar.svg byte-for-byte menubar-b.svg
    (FINAL_DIR / 'app-icon.svg').write_text(svg_doc(ICON, ICON, app(), name + ', ' + label))
    (FINAL_DIR / 'app-icon-rounded.svg').write_text(svg_doc(ICON, ICON, icon_gauge_rounded(), name + ', ' + label))
    for n in SMALL_GAUGE:
        (FINAL_DIR / ('app-icon-rounded-%d.svg' % n)).write_text(
            svg_doc(n, n, icon_gauge_small(n), '%s, %s, drawn for %d px' % (name, label, n)))
    (FINAL_DIR / 'menubar.svg').write_text(svg_doc(22, 22, glyph(), name + ' menu bar, ' + label))
    if not chrome:
        return
    with tempfile.TemporaryDirectory(prefix='m80-tray-') as tmp:
        for n in TRAY_SIZES:
            (Path(tmp) / ('tray-%d.svg' % n)).write_text(tray_svg(n))
        items = [(FINAL_DIR / ('app-icon-rounded-%d.svg' % n if n in SMALL_GAUGE else 'app-icon-rounded.svg'), n)
                 for n in FINAL_SIZES]
        items += [(FINAL_DIR / 'app-icon.svg', n) for n in (512, 1024)]
        items += [(FINAL_DIR / 'menubar.svg', n) for n in MENUBAR_SIZES]
        items += [(Path(tmp) / ('tray-%d.svg' % n), n) for n in TRAY_SIZES]
        imgs = iter(render_svgs(chrome, items))
        for n in FINAL_SIZES:
            next(imgs).save(FINAL_DIR / ('app-icon-rounded-%d.png' % n), optimize=True)
        for n in (512, 1024):
            next(imgs).convert('RGB').save(FINAL_DIR / ('app-icon-full-%d.png' % n), optimize=True)
        for n in MENUBAR_SIZES + TRAY_SIZES:
            g = next(imgs)
            tint(g, '#000000').save(FINAL_DIR / ('menubar-%d.png' % n), optimize=True)
            if n in TRAY_SIZES:
                tint(g, '#ffffff').save(FINAL_DIR / ('menubar-white-%d.png' % n), optimize=True)


# ---------------------------------------------------------------------------------------------------------------
# simulation for the contact sheets: the computer's processing and the Home overlay

BAYER4 = np.array([[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]], dtype=np.float64)
DARKEN = 0.6


def darken(img, k=DARKEN):
    a = np.asarray(img.convert('RGB'), dtype=np.float64) * k
    return Image.fromarray(np.clip(np.round(a), 0, 255).astype(np.uint8), 'RGB')


def quantise565(img):
    """RGB565 with a 4 x 4 ordered dither, as design/reference/render.py does for the reference screens."""
    a = np.asarray(img.convert('RGB'), dtype=np.float64)
    h, w, _ = a.shape
    thr = np.tile((BAYER4 + 0.5) / 16.0, (h // 4 + 1, w // 4 + 1))[:h, :w]
    out = np.empty_like(a)
    for c, bits in enumerate((5, 6, 5)):
        lv = np.array([(q << (8 - bits)) | (q >> (2 * bits - 8)) for q in range(1 << bits)], dtype=np.float64)
        v = a[..., c]
        idx = np.clip(np.searchsorted(lv, v, side='right') - 1, 0, len(lv) - 2)
        lo, hi = lv[idx], lv[idx + 1]
        out[..., c] = np.where((v - lo) / (hi - lo) > thr, hi, lo)
    return Image.fromarray(out.astype(np.uint8), 'RGB')


def rel_lum(a):
    a = a / 255.0
    a = np.where(a <= 0.04045, a / 12.92, ((a + 0.055) / 1.055) ** 2.4)
    return 0.2126 * a[..., 0] + 0.7152 * a[..., 1] + 0.0722 * a[..., 2]


def clock_contrast(img):
    """White text on the processed image: contrast against the brightest 2 % of the clock and date boxes."""
    a = np.asarray(img.convert('RGB'), dtype=np.float64)
    box = np.concatenate([a[140:276, 80:400].reshape(-1, 3), a[288:308, 140:340].reshape(-1, 3),
                          a[16:40, 160:320].reshape(-1, 3)])
    L = np.percentile(rel_lum(box), 98)
    return 1.05 / (L + 0.05)


FONT_DIRS = ['/System/Library/Fonts', '/System/Library/Fonts/Supplemental', '/Library/Fonts',
             '/usr/share/fonts', 'C:/Windows/Fonts']


def font(names, size, index=0):
    for d in FONT_DIRS:
        for n in names:
            p = Path(d) / n
            if p.exists():
                try:
                    return ImageFont.truetype(str(p), size, index=index)
                except OSError:
                    continue
    return ImageFont.load_default(size)


def sans(size, bold=False):
    return font(['HelveticaNeue.ttc', 'Helvetica.ttc', 'Arial.ttf', 'DejaVuSans.ttf'], size, 1 if bold else 0)


def mono(size):
    return font(['Menlo.ttc', 'Courier.ttc', 'DejaVuSansMono.ttf'], size)


def tracked(draw, cx, y, text, f, fill, tracking=0.0):
    """Centred text with extra letter spacing (Pillow has none)."""
    widths = [draw.textlength(ch, font=f) for ch in text]
    total = sum(widths) + tracking * (len(text) - 1)
    x = cx - total / 2
    for ch, w in zip(text, widths):
        draw.text((x, y), ch, font=f, fill=fill)
        x += w + tracking


def home_overlay(img, accent):
    """The idle Home screen over a processed wallpaper: chip, clock, date and page indicator in the on-image set."""
    im = img.convert('RGB').copy()
    d = ImageDraw.Draw(im)
    chip_f = mono(14)
    label = 'STUDIO MAC'
    w = sum(d.textlength(ch, font=chip_f) for ch in label) + 1 * (len(label) - 1)
    x0 = 240 - (w + 16) / 2
    d.ellipse((x0, 24, x0 + 8, 32), fill='#39db84')
    tracked(d, x0 + 16 + w / 2, 20, label, chip_f, '#e8eaee', 1)
    clock_f = sans(136, bold=True)
    top, bottom = d.textbbox((0, 0), '10:41', font=clock_f)[1::2]
    tracked(d, 240, 208 - (top + bottom) / 2, '10:41', clock_f, '#ffffff', -6)  # digits centred in y 140-276
    tracked(d, 240, 289, 'THURSDAY 12 NOVEMBER', mono(14), '#e8eaee', 1)
    marks = [24, 8, 8, 8, 8]
    total = sum(marks) + 6 * (len(marks) - 1)
    x = 240 - total / 2
    for i, mw in enumerate(marks):
        d.rounded_rectangle((x, 460, x + mw, 463), radius=2, fill=accent if i == 0 else '#5c5e62')
        x += mw + 6
    return im


# ---------------------------------------------------------------------------------------------------------------
# outputs

def write_wallpapers(chrome):
    WALL_DIR.mkdir(parents=True, exist_ok=True)
    meta = []
    for wid, name, build, suits, _, desc in WALLPAPERS:
        (WALL_DIR / (wid + '.svg')).write_text(svg_doc(SIDE, SIDE, build(), name))
        meta.append({'id': wid, 'name': name, 'file': wid + '.svg', 'suits': suits})
    (WALL_DIR / 'wallpapers.json').write_text('[\n' + ',\n'.join('  ' + json.dumps(m) for m in meta) + '\n]\n')
    if not chrome:
        return
    imgs = render_svgs(chrome, [(WALL_DIR / (w[0] + '.svg'), SIDE) for w in WALLPAPERS])
    for (wid, *_), im in zip(WALLPAPERS, imgs):
        im.convert('RGB').save(WALL_DIR / (wid + '.png'), optimize=True)
    wallpaper_sheet()


def wallpaper_sheet():
    pad, gap, cap = 40, 24, 56
    n = len(WALLPAPERS)
    W = pad * 2 + n * SIDE + (n - 1) * gap
    H = pad + 44 + (SIDE + cap) * 2 + gap + pad
    sheet = Image.new('RGB', (W, H), '#0c0d10')
    d = ImageDraw.Draw(sheet)
    d.text((pad, pad - 4), 'Wallpapers', font=sans(30, bold=True), fill='#eff3f7')
    d.text((pad + 190, pad + 6), 'Top: the source.   Bottom: darkened 40 %, RGB565 with a 4 x 4 dither, idle Home '
           'overlay (system sans stands in for Geist).   Contrast: white against the brightest 2 % of the clock, '
           'date and chip boxes.', font=sans(16), fill='#8c929c')
    report = {}
    for k, (wid, name, _, suits, accent, _) in enumerate(WALLPAPERS):
        src = Image.open(WALL_DIR / (wid + '.png')).convert('RGB')
        proc = quantise565(darken(src))
        cr = clock_contrast(proc)
        report[wid] = cr
        x = pad + k * (SIDE + gap)
        y1 = pad + 44
        sheet.paste(src, (x, y1))
        d.text((x, y1 + SIDE + 10), name, font=sans(18, bold=True), fill='#eff3f7')
        d.text((x, y1 + SIDE + 34), 'suits ' + ', '.join(suits), font=mono(13), fill='#8c929c')
        y2 = y1 + SIDE + cap + gap
        sheet.paste(home_overlay(proc, accent), (x, y2))
        d.text((x, y2 + SIDE + 10), '%s in use' % name, font=sans(18, bold=True), fill='#eff3f7')
        d.text((x, y2 + SIDE + 34), 'text contrast %.1f:1' % cr, font=mono(13), fill='#8c929c')
    sheet.save(WALL_DIR / 'wallpapers-sheet.png', optimize=True)
    for wid, cr in report.items():
        print('%-8s clock contrast after processing %.1f:1' % (wid, cr))


def write_icons(chrome):
    ICON_DIR.mkdir(parents=True, exist_ok=True)
    for letter, name, app, glyph, _ in ICONS:
        (ICON_DIR / ('icon-%s.svg' % letter)).write_text(svg_doc(ICON, ICON, app(), 'MASS80 Manager, ' + name))
        (ICON_DIR / ('menubar-%s.svg' % letter)).write_text(svg_doc(22, 22, glyph(), 'MASS80 Manager menu bar, ' + name))
    if not chrome:
        write_final(None)
        return
    items = []
    for letter, *_ in ICONS:
        items += [(ICON_DIR / ('icon-%s.svg' % letter), s) for s in ICON_SIZES]
        items += [(ICON_DIR / ('menubar-%s.svg' % letter), s) for s in (22, 44)]
    imgs = iter(render_svgs(chrome, items))
    for letter, *_ in ICONS:
        for s in ICON_SIZES:
            round_mask(next(imgs)).save(ICON_DIR / ('icon-%s-%d.png' % (letter, s)), optimize=True)
        for s in (22, 44):
            next(imgs).save(ICON_DIR / ('menubar-%s-%d.png' % (letter, s)), optimize=True)
    write_final(chrome)
    icons_sheet()


def tint(img, colour):
    """A template glyph as the OS draws it: its alpha, filled with one colour."""
    out = Image.new('RGBA', img.size, colour)
    out.putalpha(img.getchannel('A'))
    return out


def _sizes_panel(sheet, d, x, y0, files, bg, fg, h=256):
    """A rounded panel with icons bottom-aligned on one baseline; files: list of (path, label)."""
    ims = [(Image.open(p), lab) for p, lab in files]
    pw = 24 + sum(im.width + 24 for im, _ in ims)
    d.rounded_rectangle((x, y0, x + pw, y0 + h), radius=12, fill=bg)
    base = y0 + h - 64
    cx = x + 24
    for im, lab in ims:
        sheet.paste(im, (cx, base - im.height), im)
        d.text((cx, base + 14), lab, font=mono(13), fill=fg)
        cx += im.width + 24
    return x + pw


def _menubars(sheet, d, x, y0, g1, g2):
    """The glyph as a macOS template image on a dark and a light menu bar, at 1x and 2x."""
    for k, (bar, ink, txt) in enumerate((('#2a2c30', '#ffffff', '#e6e6e6'), ('#f3f3f5', '#1d1d1f', '#1d1d1f'))):
        by = y0 + k * 132
        d.rectangle((x, by + 10, x + 420, by + 10 + 24), fill=bar)       # 1x bar, 24 px
        d.rectangle((x, by + 52, x + 420, by + 52 + 48), fill=bar)       # 2x bar, 48 px
        for scale, top, f in ((1, by + 10, sans(13)), (2, by + 52, sans(26))):
            d.text((x + 16, top + 4 * scale), 'View   Window', font=f, fill=txt)
            d.text((x + 420 - 16 - d.textlength('10:41', font=f), top + 4 * scale), '10:41', font=f, fill=txt)
            g = tint(g1 if scale == 1 else g2, ink)
            sheet.paste(g, (x + 250 - 11 * scale, top + scale), g)


def icons_sheet():
    pad, row_h, final_h = 40, 330, 600
    W = 1780
    H = pad + 50 + final_h + 50 + row_h * len(ICONS) + pad
    sheet = Image.new('RGB', (W, H), '#0c0d10')
    d = ImageDraw.Draw(sheet)
    d.text((pad, pad - 4), 'MASS80 Manager icon', font=sans(30, bold=True), fill='#eff3f7')
    d.text((pad + 360, pad + 6), 'Top: the chosen icon as finalised in final/.   Below: the three concepts as '
           'proposed (each at 256, then 128 to 16 on dark and light, and its menu-bar glyph).', font=sans(16),
           fill='#8c929c')

    # the chosen icon, final files
    y0 = pad + 50
    name = next(c[1] for c in ICONS if c[0] == CHOSEN)
    d.text((pad, y0), '%s, %s: chosen by the owner, 2026-11-13' % (CHOSEN.upper(), name), font=sans(22, bold=True),
           fill='#ffae31')
    y0 += 44
    f = lambda n: FINAL_DIR / ('app-icon-rounded-%d.png' % n)
    big = Image.open(f(256))
    sheet.paste(big, (pad, y0), big)
    d.text((pad, y0 + 266), 'app-icon-rounded, 256', font=mono(13), fill='#8c929c')
    small = [(f(n), str(n) + ('*' if n in SMALL_GAUGE else '')) for n in (128, 64, 48, 32, 24, 16)]
    x = _sizes_panel(sheet, d, pad + 300, y0, small, '#1b1e23', '#8c929c') + 24
    x = _sizes_panel(sheet, d, x, y0, small, '#eceef1', '#5a6573') + 24
    d.rounded_rectangle((x, y0, x + 384, y0 + 256), radius=12, fill='#1b1e23')
    zx = x + 24
    for n, z in ((16, 6), (24, 4), (32, 3)):
        im = Image.open(f(n)).resize((n * z, n * z), Image.NEAREST)
        sheet.paste(im, (zx, y0 + 192 - im.height), im)
        d.text((zx, y0 + 206), '%d x%d' % (n, z), font=mono(13), fill='#8c929c')
        zx += im.width + 24
    d.text((pad + 300, y0 + 268), '* drawn for its own pixel grid (16 and 24: eight segments; 32, 48 and 64: twelve; '
           'whole-pixel gaps). 128 and up are scaled from the 1024 artwork.', font=sans(15), fill='#8c929c')

    # tray and menu bar
    ty = y0 + 300
    tx = pad
    for bar, kind, label in (('#202020', 'white', 'Windows tray, dark taskbar: menubar-white-16/24/32'),
                             ('#f3f3f3', 'black', 'Windows tray, light taskbar: menubar-16/24/32')):
        d.rectangle((tx, ty + 10, tx + 560, ty + 10 + 56), fill=bar)
        gx = tx + 40
        for n in TRAY_SIZES:
            p = FINAL_DIR / (('menubar-white-%d.png' if kind == 'white' else 'menubar-%d.png') % n)
            g = Image.open(p)
            sheet.paste(g, (gx, ty + 10 + 28 - n // 2), g)
            d.text((gx + n + 8, ty + 10 + 20), str(n), font=mono(13),
                   fill='#c8c8c8' if kind == 'white' else '#3a3a3a')
            gx += n + 120
        d.text((tx, ty + 74), label, font=mono(13), fill='#8c929c')
        ty += 132
    _menubars(sheet, d, pad + 640, y0 + 300, Image.open(FINAL_DIR / 'menubar-22.png'),
              Image.open(FINAL_DIR / 'menubar-44.png'))
    d.text((pad + 1090, y0 + 330), 'macOS menu bar: menubar-22 and\nmenubar-44 as one template image,\n'
           'tinted by the system', font=mono(13), fill='#8c929c', spacing=6)

    # the concepts as proposed
    yc = pad + 50 + final_h
    d.line((pad, yc + 10, W - pad, yc + 10), fill='#292c39', width=1)
    d.text((pad, yc + 20), 'Concepts as proposed', font=sans(22, bold=True), fill='#eff3f7')
    for r, (letter, cname, *_rest) in enumerate(ICONS):
        y0 = yc + 70 + r * row_h
        bigc = Image.open(ICON_DIR / ('icon-%s-1024.png' % letter)).resize((256, 256), Image.LANCZOS)
        sheet.paste(bigc, (pad, y0), bigc)
        chosen = letter == CHOSEN
        d.text((pad, y0 + 266), '%s  ·  icon-%s%s' % (cname, letter, '  ·  chosen' if chosen else ''),
               font=sans(18, bold=True), fill='#ffae31' if chosen else '#eff3f7')
        files = [(ICON_DIR / ('icon-%s-%d.png' % (letter, s)), str(s)) for s in (128, 64, 32, 16)]
        x = _sizes_panel(sheet, d, pad + 300, y0, files, '#1b1e23', '#8c929c') + 24
        x = _sizes_panel(sheet, d, x, y0, files, '#eceef1', '#5a6573') + 24
        _menubars(sheet, d, x, y0, Image.open(ICON_DIR / ('menubar-%s-22.png' % letter)),
                  Image.open(ICON_DIR / ('menubar-%s-44.png' % letter)))
    sheet.save(ICON_DIR / 'icons-sheet.png', optimize=True)


def main():
    ap = argparse.ArgumentParser(description=__doc__.split('\n')[0])
    ap.add_argument('--only', choices=['wallpapers', 'icons'])
    ap.add_argument('--svg-only', action='store_true', help='write the SVG sources and JSON, skip renders')
    args = ap.parse_args()
    chrome = None if args.svg_only else find_chrome()
    if not args.svg_only and not chrome:
        print('Chrome not found; set CHROME', file=sys.stderr)
        return 77
    if args.only in (None, 'wallpapers'):
        write_wallpapers(chrome)
    if args.only in (None, 'icons'):
        write_icons(chrome)
    return 0


if __name__ == '__main__':
    sys.exit(main())
