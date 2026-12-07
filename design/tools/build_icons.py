#!/usr/bin/env python3
"""Build design/assets/icons/lucide-icons.js from design/assets/icons/map.json and the vendored Lucide SVGs.

    python -I design/tools/build_icons.py            write lucide-icons.js
    python -I design/tools/build_icons.py --check    exit 1 if lucide-icons.js is missing or stale, a mapped icon
                                                     is not vendored, or a vendored SVG is not mapped

The output has the shape of design/reference/keyboard/icons.js: a global ICONS object of reference glyph name to
the inner markup of a 24 x 24 icon (2 px stroke, round caps and joins; the <svg> attributes come from ic()), and
the same ic(name, size) helper, so a reference page can load it in place of icons.js. The media transport glyphs
(play, pause, prev, next) get class "f" on their closed shapes, the parts kb.css fills (.m-ctl .ic .f).

Every SVG is checked before use: a 24 x 24 viewBox, fill none, stroke currentColor, stroke width 2, round caps
and joins, and only path, circle, rect, line, polyline, polygon and ellipse elements with geometry attributes
(plus fill="currentColor" or fill="none").
Anything else (scripts, styles, links, entities) is refused. Deterministic and offline.
Reference glyph names that map.json does not cover are listed as warnings (they are not an error).
"""
import argparse
import json
import os
import re
import sys
import xml.etree.ElementTree as ET

ROOT = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', '..'))
ICONS_DIR = 'design/assets/icons'
MAP = ICONS_DIR + '/map.json'
SVG_DIR = ICONS_DIR + '/lucide'
OUT = ICONS_DIR + '/lucide-icons.js'
REFERENCE = (('design/reference/keyboard/icons.js', 'const ICONS = {'), ('design/reference/desktop/pages.js', 'const DI = {'))

SVG_NS = '{http://www.w3.org/2000/svg}'
ROOT_ATTRS = {'viewBox': '0 0 24 24', 'fill': 'none', 'stroke': 'currentColor', 'stroke-width': '2',
              'stroke-linecap': 'round', 'stroke-linejoin': 'round'}
SHAPES = {
    'path': ('d',),
    'circle': ('cx', 'cy', 'r'),
    'ellipse': ('cx', 'cy', 'rx', 'ry'),
    'rect': ('x', 'y', 'width', 'height', 'rx', 'ry'),
    'line': ('x1', 'y1', 'x2', 'y2'),
    'polyline': ('points',),
    'polygon': ('points',),
}
_VALUE = re.compile(r'[0-9A-Za-z .,\-]*')  # numbers, path commands, separators
FILL = ('currentColor', 'none')  # the only fill values a shape may carry (Lucide fills dots, e.g. palette)
FILLED = ('play', 'pause', 'prev', 'next')  # reference names drawn filled on the media transport


class IconError(ValueError):
    pass


def load_map(root):
    with open(os.path.join(root, MAP), encoding='utf-8') as f:
        m = json.load(f)
    if not isinstance(m, dict) or not m:
        raise IconError('%s: expected a non-empty object of reference name to Lucide name' % MAP)
    for k, v in m.items():
        if not re.fullmatch(r'[a-z0-9]+', k) or not isinstance(v, str) or not re.fullmatch(r'[a-z0-9]+(-[a-z0-9]+)*', v):
            raise IconError('%s: bad entry %r: %r' % (MAP, k, v))
    return m


def shapes(path):
    """[(tag, [(attr, value)])] of one vendored SVG, after checking it is a plain Lucide stroke icon."""
    with open(path, encoding='utf-8') as f:
        text = f.read()
    if '<!DOCTYPE' in text or '<!ENTITY' in text:
        raise IconError('%s: DOCTYPE or ENTITY declarations are not allowed' % path)
    try:
        svg = ET.fromstring(text)
    except ET.ParseError as e:
        raise IconError('%s: not well-formed XML (%s)' % (path, e)) from None
    if svg.tag != SVG_NS + 'svg':
        raise IconError('%s: the root element is not <svg>' % path)
    for k, v in ROOT_ATTRS.items():
        if svg.get(k) != v:
            raise IconError('%s: <svg %s="%s"> expected, found %r' % (path, k, v, svg.get(k)))
    out = []
    for el in svg:
        tag = el.tag[len(SVG_NS):] if el.tag.startswith(SVG_NS) else el.tag
        if tag not in SHAPES or len(el):
            raise IconError('%s: element <%s> is not allowed' % (path, tag))
        attrs = list(el.attrib.items())
        for k, v in attrs:
            if k == 'fill' and v in FILL:
                continue
            if k not in SHAPES[tag] or not _VALUE.fullmatch(v):
                raise IconError('%s: attribute %s="%s" on <%s> is not allowed' % (path, k, v, tag))
        out.append((tag, attrs))
    if not out:
        raise IconError('%s: no shapes' % path)
    return out


def _closed(tag, attrs):
    if tag in ('rect', 'circle', 'ellipse', 'polygon'):
        return True
    return tag == 'path' and dict(attrs).get('d', '').rstrip().endswith(('z', 'Z'))


def markup(name, parts):
    """Inner SVG markup in the style of icons.js: <path class="f" d="..."/>."""
    out = []
    for tag, attrs in parts:
        cls = ' class="f"' if name in FILLED and _closed(tag, attrs) else ''
        out.append('<%s%s%s/>' % (tag, cls, ''.join(' %s="%s"' % kv for kv in attrs)))
    return ''.join(out)


def version(root):
    """The lucide-static version stamped in the vendored SVGs' licence comments (all must agree)."""
    seen = set()
    d = os.path.join(root, SVG_DIR)
    for f in sorted(os.listdir(d)):
        if f.endswith('.svg'):
            with open(os.path.join(d, f), encoding='utf-8') as fh:
                m = re.search(r'@license lucide-static v([0-9][0-9A-Za-z.+-]*) - ISC', fh.read(400))
            seen.add(m.group(1) if m else None)
    if len(seen) != 1 or None in seen:
        raise IconError('%s: the SVGs do not all carry one lucide-static version (%s)' % (SVG_DIR, sorted(map(str, seen))))
    return seen.pop()


def build(root):
    """The content of lucide-icons.js."""
    m = load_map(root)
    ver = version(root)
    lines = []
    for name, lucide in m.items():
        path = os.path.join(root, SVG_DIR, lucide + '.svg')
        if not os.path.isfile(path):
            raise IconError('%s maps %r to %r, but %s/%s.svg is not vendored' % (MAP, name, lucide, SVG_DIR, lucide))
        body = markup(name, shapes(path)).replace('\\', '\\\\').replace("'", "\\'")
        lines.append("  %s: '%s', // %s" % (name if re.fullmatch(r'[a-z_][a-z0-9_]*', name) else "'%s'" % name,
                                            body, lucide))
    return '''/*
 * Lucide icons: lucide-static %s (ISC; see design/assets/icons/README.md and lucide/LICENSE).
 * GENERATED by design/tools/build_icons.py from design/assets/icons/map.json and lucide/*.svg. Do not edit.
 *
 * Same shape as design/reference/keyboard/icons.js, so a page can load this file in its place: ICONS maps each
 * reference glyph name to the inner markup of a 24 x 24 Lucide icon (2 px stroke, round caps and joins; the
 * comment names the Lucide icon), and ic(name, size) wraps it in an <svg> stroked in currentColor. Shapes with
 * class "f" are the closed parts of the media transport glyphs (play, pause, prev, next), which kb.css fills.
 */
'use strict';

const ICONS = {
%s
};

/* ic(name, size): an inline SVG glyph at `size` px, stroked in currentColor. Keyboard glyph sizes: chrome icons
   20 and 28; Quick Actions glyphs 0.34 x the cell side rounded to even (24, 36, 48 for 6, 4, 3 per side). */
function ic(name, size) {
  const body = ICONS[name];
  if (!body) throw new Error('no icon named ' + name);
  return `<svg class="ic" width="${size}" height="${size}" viewBox="0 0 24 24" fill="none" stroke="currentColor" ` +
    `stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${body}</svg>`;
}
''' % (ver, '\n'.join(lines))


def strays(root):
    """Vendored SVGs that map.json does not use."""
    used = set(load_map(root).values())
    return sorted(f for f in os.listdir(os.path.join(root, SVG_DIR)) if f.endswith('.svg') and f[:-4] not in used)


def unmapped(root):
    """Placeholder glyph names defined in the reference pages that map.json does not cover."""
    m = load_map(root)
    names = []
    for rel, marker in REFERENCE:
        p = os.path.join(root, rel)
        if not os.path.isfile(p):
            continue
        with open(p, encoding='utf-8') as f:
            src = f.read()
        if marker not in src:
            continue
        block = src[src.index(marker):src.index('};', src.index(marker))]
        names += [n for n in re.findall(r"^\s+([A-Za-z0-9_]+): '", block, re.M) if n not in m]
    return names


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split('\n\n')[0])
    ap.add_argument('--check', action='store_true', help='verify lucide-icons.js is up to date; write nothing')
    ap.add_argument('--root', default=ROOT, help='repository root (default: this checkout)')
    args = ap.parse_args(argv)
    root = os.path.abspath(args.root)
    try:
        js = build(root)
        extra = strays(root)
    except (IconError, OSError, ValueError) as e:
        print('error: %s' % e, file=sys.stderr)
        return 1
    for n in unmapped(root):
        print('warning: reference glyph %r has no entry in %s' % (n, MAP))
    out = os.path.join(root, OUT)
    status = 0
    for f in extra:
        print('error: %s/%s is vendored but not used by %s' % (SVG_DIR, f, MAP))
        status = 1
    if args.check:
        try:
            with open(out, encoding='utf-8') as f:
                current = f.read()
        except FileNotFoundError:
            current = None
        if current != js:
            print('stale: %s; run python -I design/tools/build_icons.py' % OUT)
            return 1
        if status == 0:
            print('icons up to date (%d names, %d Lucide icons)' % (js.count("', // "), len(set(load_map(root).values()))))
        return status
    with open(out, 'w', encoding='utf-8') as f:
        f.write(js)
    print('wrote %s (%d names)' % (OUT, js.count("', // ")))
    return status


if __name__ == '__main__':
    sys.exit(main())
