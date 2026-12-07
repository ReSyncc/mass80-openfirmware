#!/usr/bin/env python3
"""Build and check host/assets/icons/library.json, the Quick Actions icon library (docs/contracts/deck/README.md
"Lanes and ownership", "Icons").

    python -I host/assets/icons/build_library.py --tarball lucide-static-1.72.0.tgz
        write library.json from the lucide-static 1.72.0 tarball (npm registry); refuses any other tarball
    python -I host/assets/icons/build_library.py --check
        offline: library.json and LICENSE are well formed and consistent (no network, no tarball needed)
    python -I host/assets/icons/build_library.py --check --tarball lucide-static-1.72.0.tgz
        also rebuild from the tarball and fail when library.json differs byte for byte

The library is every icon of lucide-static 1.72.0: `id` is lucide/<slug>, `name` the slug with spaces for hyphens
("mic off", the contract's IconInfo), `svg` is the package's icons/<name>.svg byte for byte, `tags`
come from the package's tags.json (an icon without an entry gets []), the packs entry names the LICENSE file.
Every SVG is checked before use (see check_svg): a plain 24 x 24, 2 px, round-capped stroke icon made of a few
geometry elements; anything else (script, style, links, entities, foreign attributes) is refused.
Deterministic and offline; the tarball is read in memory, never unpacked to disk, nothing in it is run.
"""
import argparse
import hashlib
import io
import json
import os
import re
import sys
import tarfile
import xml.etree.ElementTree as ET

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, 'library.json')
LICENSE = os.path.join(HERE, 'LICENSE')

VERSION = '1.72.0'
TARBALL_SHA256 = '3d3b3a42e4c5498d2161c86c9f3e97808b0aa3a1b8e54429890b212096902e0c'
LICENSE_SHA256 = 'b495047bd93a9b06913511076f504daba17d5bbeb3e0650f3bb53a4220329c57'
PACK = {'id': 'lucide', 'name': 'Lucide', 'version': VERSION, 'license': 'ISC', 'notice': 'lucide/LICENSE'}

# What an empty search shows first (deck.icons.search), in this order: common Quick Actions subjects.
SUGGESTED = [
    'square-terminal', 'play', 'mic-off', 'mic', 'volume-2', 'volume-x', 'lock', 'lightbulb', 'folder', 'rocket',
    'globe', 'mail', 'monitor', 'camera', 'music', 'sun', 'moon', 'power', 'refresh-cw', 'house', 'code', 'clock',
    'calendar', 'download', 'upload', 'bell', 'star', 'heart', 'wifi', 'video',
]

SVG_NS = '{http://www.w3.org/2000/svg}'
ROOT_ATTRS = {'viewBox': '0 0 24 24', 'fill': 'none', 'stroke': 'currentColor', 'stroke-width': '2',
              'stroke-linecap': 'round', 'stroke-linejoin': 'round', 'width': '24', 'height': '24'}
SHAPES = {
    'path': ('d',), 'circle': ('cx', 'cy', 'r'), 'ellipse': ('cx', 'cy', 'rx', 'ry'),
    'rect': ('x', 'y', 'width', 'height', 'rx', 'ry'), 'line': ('x1', 'y1', 'x2', 'y2'),
    'polyline': ('points',), 'polygon': ('points',),
}
VALUE = re.compile(r'[0-9A-Za-z .,\-]*')
NAME = re.compile(r'[a-z0-9]+(-[a-z0-9]+)*')
LICENSE_COMMENT = '<!-- @license lucide-static v%s - ISC -->\n' % VERSION


class LibraryError(ValueError):
    pass


def check_svg(name, text):
    """Raise LibraryError unless text is a plain Lucide stroke icon."""
    if not text.startswith(LICENSE_COMMENT + '<svg\n'):
        raise LibraryError('%s: does not start with the lucide-static %s licence comment and <svg' % (name, VERSION))
    if '<!DOCTYPE' in text or '<!ENTITY' in text or '&' in text:
        raise LibraryError('%s: DOCTYPE, entity or character reference' % name)
    try:
        root = ET.fromstring(text)
    except ET.ParseError as e:
        raise LibraryError('%s: not XML (%s)' % (name, e))
    if root.tag != SVG_NS + 'svg':
        raise LibraryError('%s: root is not svg' % name)
    for k, v in root.attrib.items():
        if k == 'class':
            if v != 'lucide lucide-' + name:
                raise LibraryError('%s: class %r' % (name, v))
        elif k not in ROOT_ATTRS or ROOT_ATTRS[k] != v:
            raise LibraryError('%s: svg attribute %s=%r' % (name, k, v))
    for k in ROOT_ATTRS:
        if k not in root.attrib:
            raise LibraryError('%s: svg attribute %s missing' % (name, k))
    shapes = 0
    for el in root:
        tag = el.tag[len(SVG_NS):] if el.tag.startswith(SVG_NS) else el.tag
        if tag not in SHAPES:
            raise LibraryError('%s: element <%s>' % (name, tag))
        if len(el):
            raise LibraryError('%s: <%s> has children' % (name, tag))
        for k, v in el.attrib.items():
            if k == 'fill' and v in ('currentColor', 'none'):
                continue
            if k not in SHAPES[tag] or not VALUE.fullmatch(v):
                raise LibraryError('%s: <%s> attribute %s=%r' % (name, tag, k, v))
        shapes += 1
    if not shapes:
        raise LibraryError('%s: no shapes' % name)


def load_tarball(path):
    with open(path, 'rb') as f:
        data = f.read()
    got = hashlib.sha256(data).hexdigest()
    if got != TARBALL_SHA256:
        raise LibraryError('tarball SHA-256 %s is not the lucide-static %s tarball (%s)' % (got, VERSION, TARBALL_SHA256))
    svgs, tags, lic = {}, {}, None
    with tarfile.open(fileobj=io.BytesIO(data), mode='r:gz') as tf:
        for m in tf.getmembers():
            if not m.isfile():
                continue
            if m.name.startswith('package/icons/') and m.name.endswith('.svg') and m.name.count('/') == 2:
                svgs[m.name[len('package/icons/'):-4]] = tf.extractfile(m).read().decode('utf-8')
            elif m.name == 'package/tags.json':
                tags = json.loads(tf.extractfile(m).read().decode('utf-8'))
            elif m.name == 'package/LICENSE':
                lic = tf.extractfile(m).read()
    if lic is None or hashlib.sha256(lic).hexdigest() != LICENSE_SHA256:
        raise LibraryError('package/LICENSE missing or not the recorded one')
    return svgs, tags, lic


def build(svgs, tags):
    icons = []
    for name in sorted(svgs):
        if not NAME.fullmatch(name):
            raise LibraryError('icon name %r' % name)
        check_svg(name, svgs[name])
        t = tags.get(name, [])
        if not isinstance(t, list) or not all(isinstance(x, str) for x in t):
            raise LibraryError('%s: tags' % name)
        icons.append({'id': 'lucide/' + name, 'name': name.replace('-', ' '), 'pack': 'lucide', 'tags': t, 'svg': svgs[name]})
    ids = {i['id'] for i in icons}
    for s in SUGGESTED:
        if 'lucide/' + s not in ids:
            raise LibraryError('suggested icon %s is not in the library' % s)
    return {'format': 1, 'packs': [PACK], 'icons': icons, 'suggested': ['lucide/' + s for s in SUGGESTED]}


def dump(lib):
    return json.dumps(lib, indent=1, ensure_ascii=False) + '\n'


def check_file():
    """Offline consistency checks of library.json and LICENSE; returns a list of problems."""
    errs = []
    try:
        with open(OUT, 'rb') as f:
            raw = f.read()
        lib = json.loads(raw.decode('utf-8'))
    except (OSError, ValueError) as e:
        return ['library.json unreadable: %s' % e]
    try:
        with open(LICENSE, 'rb') as f:
            if hashlib.sha256(f.read()).hexdigest() != LICENSE_SHA256:
                errs.append('LICENSE is not the lucide-static %s LICENSE' % VERSION)
    except OSError as e:
        errs.append('LICENSE unreadable: %s' % e)
    if set(lib) != {'format', 'packs', 'icons', 'suggested'} or lib['format'] != 1:
        return errs + ['library.json: keys or format']
    if lib['packs'] != [PACK]:
        errs.append('packs differ from the lucide %s pack' % VERSION)
    ids = [i.get('id') for i in lib['icons']]
    if ids != sorted(ids) or len(set(ids)) != len(ids):
        errs.append('icons are not sorted by id without duplicates')
    for i in lib['icons']:
        if set(i) != {'id', 'name', 'pack', 'tags', 'svg'}:
            errs.append('%s: keys' % i.get('id'))
            continue
        slug = i['id'][len('lucide/'):]
        if not i['id'].startswith('lucide/') or not NAME.fullmatch(slug) or i['name'] != slug.replace('-', ' ') \
                or i['pack'] != 'lucide':
            errs.append('%s: id, name or pack' % i['id'])
        if not isinstance(i['tags'], list) or not all(isinstance(x, str) for x in i['tags']):
            errs.append('%s: tags' % i['id'])
        try:
            check_svg(i['id'][len('lucide/'):], i['svg'])
        except LibraryError as e:
            errs.append(str(e))
    if len(lib['suggested']) != len(set(lib['suggested'])) or not set(lib['suggested']) <= set(ids):
        errs.append('suggested has duplicates or an id that is not in the library')
    if dump(lib).encode('utf-8') != raw:
        errs.append('library.json is not in the canonical form (indent 1, one newline at the end)')
    return errs


def main():
    ap = argparse.ArgumentParser(description=__doc__.split('\n')[0])
    ap.add_argument('--tarball')
    ap.add_argument('--check', action='store_true')
    a = ap.parse_args()
    if not a.check and not a.tarball:
        ap.error('give --tarball (write) or --check')
    try:
        if a.check:
            errs = check_file()
            if a.tarball:
                svgs, tags, _ = load_tarball(a.tarball)
                text = dump(build(svgs, tags))
                with open(OUT, 'rb') as f:
                    if f.read() != text.encode('utf-8'):
                        errs.append('library.json differs from a rebuild from the tarball')
            for e in errs[:20]:
                print('FAIL', e, file=sys.stderr)
            if errs:
                return 1
            print('library.json ok')
            return 0
        svgs, tags, lic = load_tarball(a.tarball)
        with open(OUT, 'w', encoding='utf-8', newline='') as f:
            f.write(dump(build(svgs, tags)))
        with open(LICENSE, 'wb') as f:
            f.write(lic)
        print('wrote %d icons' % len(svgs))
        return 0
    except LibraryError as e:
        print('FAIL', e, file=sys.stderr)
        return 1


if __name__ == '__main__':
    sys.exit(main())
