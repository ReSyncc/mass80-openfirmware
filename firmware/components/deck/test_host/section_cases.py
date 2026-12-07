"""The decoder cases of the host tests (docs/contracts/deck/README.md "Device behaviour when reading the section",
"Acceptance tests" firmware: one case per row and per listed example), each a deck.cbor and the layout the device must
decode from it. Imported by gen_deck_fixtures.py, which writes them into deck_fixtures.h; test_deck_section.c decodes
every input and compares the whole result. Standard library only (a small canonical CBOR encoder below)."""
import struct

FOLDER_TARGET_NONE = None


# ------------------------------------------------------------------------------------------------ canonical CBOR
def _head(mt, n):
    if n < 24:
        return bytes([mt << 5 | n])
    if n < 0x100:
        return bytes([mt << 5 | 24, n])
    if n < 0x10000:
        return bytes([mt << 5 | 25]) + struct.pack('>H', n)
    if n < 0x100000000:
        return bytes([mt << 5 | 26]) + struct.pack('>I', n)
    return bytes([mt << 5 | 27]) + struct.pack('>Q', n)


def cbor(v):
    """RFC 8949 4.2.1 deterministic encoding (cbor2.dumps(v, canonical=True) for these types)."""
    if v is None:
        return b'\xf6'
    if v is True:
        return b'\xf5'
    if v is False:
        return b'\xf4'
    if isinstance(v, int):
        return _head(0, v) if v >= 0 else _head(1, -1 - v)
    if isinstance(v, bytes):
        return _head(2, len(v)) + v
    if isinstance(v, str):
        b = v.encode('utf-8')
        return _head(3, len(b)) + b
    if isinstance(v, (list, tuple)):
        return _head(4, len(v)) + b''.join(cbor(x) for x in v)
    if isinstance(v, dict):
        items = sorted((cbor(k), cbor(x)) for k, x in v.items())
        return _head(5, len(items)) + b''.join(k + x for k, x in items)
    raise TypeError(type(v))


class Raw(bytes):
    """Bytes taken as the whole file, not encoded."""


# ------------------------------------------------------------------------------------------------ builders
def btn(id_, x, y, kind='push', **kw):
    d = {'id': id_, 'x': x, 'y': y, 'kind': kind}
    d.update(kw)
    return d


def page(id_, buttons, cols=4, rows=4, **kw):
    d = {'id': id_, 'cols': cols, 'rows': rows, 'buttons': buttons}
    d.update(kw)
    return d


def sec(pages, v=1, **kw):
    d = {'v': v, 'pages': pages}
    d.update(kw)
    return d


def want_b(id_, x, y, kind='push', w=1, h=1, label='', hue=0, icon=None, bg=-1, fg=-1, fill=0, target=-1):
    """An expected decoded button; target is the page index (-1: none)."""
    return dict(id=id_, x=x, y=y, w=w, h=h, kind=kind, label=label, hue=hue, icon=icon, bg=bg, fg=fg, fill=fill,
                target=target)


def want_p(id_, cols, rows, buttons):
    return dict(id=id_, cols=cols, rows=rows, buttons=buttons)


ICON = bytes(range(32))
A = btn('a', 0, 0)
WA = want_b('a', 0, 0)

CASES = []


def case(name, section, why='none', pages=()):
    data = bytes(section) if isinstance(section, Raw) else cbor(section)
    CASES.append(dict(name=name, data=data, why=why, pages=list(pages)))


# the first six rows, in order
case('empty file', Raw(b''), 'malformed')
case('truncated', Raw(cbor(sec([page('main', [A])]))[:-3]), 'malformed')
case('trailing bytes', Raw(cbor(sec([page('main', [A])])) + b'\x00'), 'malformed')
case('top level array', [1, 2], 'malformed')
case('top level text', 'deck', 'malformed')
case('v absent', {'pages': [page('main', [A])]}, 'malformed')
case('v text', sec([page('main', [A])], v='1'), 'malformed')
case('v negative', sec([page('main', [A])], v=-1), 'malformed')
case('v 0', sec([page('main', [A])], v=0), 'version')
case('v 2', sec([page('main', [A])], v=2), 'version')
case('v 2 without pages', {'v': 2}, 'version')
case('pages absent', {'v': 1}, 'malformed')
case('pages not an array', sec({'main': 1}), 'malformed')
case('pages empty', sec([]), 'malformed')
case('no usable page', sec([1, page('bad id', [A]), page('x', [], cols=0)]), 'malformed')

# pages
case('17 pages', sec([page(f'p{i}', [btn(f'b{i}', 1, 1)], cols=2, rows=2) for i in range(17)]),
     pages=[want_p(f'p{i}', 2, 2, [want_b(f'b{i}', 1, 1)]) for i in range(16)])
case('page not a map, then the root', sec(['main', page('main', [A])]), pages=[want_p('main', 4, 4, [WA])])
case('duplicate page id', sec([page('main', [A]), page('main', [btn('b', 1, 1)]), page('two', [btn('c', 1, 1)])]),
     pages=[want_p('main', 4, 4, [WA]), want_p('two', 4, 4, [want_b('c', 1, 1)])])
case('page ids', sec([page('', [A]), page('a' * 33, [A]), page('sp ace', [A]), page('é', [A]), page(7, [A]),
                      page('A-z_09', [A]), page('b' * 32, [btn('b', 1, 1)])]),
     pages=[want_p('A-z_09', 4, 4, [WA]), want_p('b' * 32, 4, 4, [want_b('b', 1, 1)])])
case('cols and rows', sec([page('c0', [A], cols=0), page('c7', [A], cols=7), page('r0', [A], rows=0),
                           page('r7', [A], rows=7), page('ct', [A], cols='4'), page('ok', [A], cols=1, rows=6),
                           page('nocols', [A], cols=None)]),
     pages=[want_p('ok', 1, 6, [WA])])
case('buttons absent / not an array', sec([page('main', [A]), {'id': 'f1', 'cols': 2, 'rows': 2},
                                           page('f2', {'x': 1}, cols=2, rows=2)]),
     pages=[want_p('main', 4, 4, [WA]), want_p('f1', 2, 2, []), want_p('f2', 2, 2, [])])
case('the first usable page is the root', sec([page('bad id', [A]), page('main', [A, btn('m', 1, 0)])]),
     pages=[want_p('main', 4, 4, [WA, want_b('m', 1, 0)])])

# buttons, item by item
case('37 buttons', sec([page('main', ['not a map'] + [btn(f'b{y}{x}', x, y) for y in range(6) for x in range(6)],
                             cols=6, rows=6)]),
     pages=[want_p('main', 6, 6, [want_b(f'b{y}{x}', x, y) for y in range(6) for x in range(6)][:35])])
case('button not a map', sec([page('main', [1, 'b', [A], A])]), pages=[want_p('main', 4, 4, [WA])])
case('button ids', sec([page('main', [btn('', 0, 0), btn('a' * 33, 1, 0), btn('a b', 2, 0), btn(5, 3, 0),
                                      {'x': 0, 'y': 1, 'kind': 'push'}, btn('Z-9_z', 1, 1)])]),
     pages=[want_p('main', 4, 4, [want_b('Z-9_z', 1, 1)])])
case('duplicate button id across pages',
     sec([page('main', [A, btn('a', 1, 0), btn('b', 2, 0)]), page('f', [btn('b', 1, 1), btn('c', 2, 2)])]),
     pages=[want_p('main', 4, 4, [WA, want_b('b', 2, 0)]), want_p('f', 4, 4, [want_b('c', 2, 2)])])
case('coordinates not unsigned', sec([page('main', [btn('a', -1, 0), btn('b', '1', 0), btn('c', 0, None),
                                                    btn('d', 1, 1, w='2'), btn('e', 2, 2, h=-1), btn('f', 3, 3, w=1, h=1),
                                                    {'id': 'g', 'y': 0, 'kind': 'push'}])]),
     pages=[want_p('main', 4, 4, [want_b('f', 3, 3)])])
case('footprint outside the grid', sec([page('main', [btn('a', 4, 0), btn('b', 0, 4), btn('c', 3, 0, w=2),
                                                      btn('d', 0, 3, h=2), btn('e', 0, 0, w=0), btn('f', 1, 1, h=0),
                                                      btn('g', 0, 0, w=5), btn('h', 2, 2, w=2, h=2),
                                                      btn('i', 300, 0), btn('j', 0, 0, w=2 ** 40)])]),
     pages=[want_p('main', 4, 4, [want_b('h', 2, 2, w=2, h=2)])])
case('overlap', sec([page('main', [btn('a', 0, 0, w=2, h=2), btn('b', 1, 1), btn('c', 2, 0), btn('d', 1, 2, w=2),
                                   btn('e', 0, 1)])]),
     pages=[want_p('main', 4, 4, [want_b('a', 0, 0, w=2, h=2), want_b('c', 2, 0), want_b('d', 1, 2, w=2)])])
case('folder page cell 0 0', sec([page('main', [A]), page('f', [btn('b', 0, 0), btn('c', 0, 0, w=2), btn('d', 1, 0),
                                                                btn('e', 0, 1)], cols=2, rows=2)]),
     pages=[want_p('main', 4, 4, [WA]), want_p('f', 2, 2, [want_b('d', 1, 0), want_b('e', 0, 1)])])
case('kind', sec([page('main', [btn('a', 0, 0, kind='knob'), btn('b', 1, 0, kind='toggle'),
                                btn('c', 2, 0, kind='folder'), btn('d', 3, 0, kind=''), btn('e', 0, 1, kind=None),
                                btn('f', 1, 1, kind=1), {'id': 'g', 'x': 2, 'y': 1}, btn('h', 3, 1, kind='PUSH')])]),
     pages=[want_p('main', 4, 4, [want_b('a', 0, 0), want_b('b', 1, 0, kind='toggle'),
                                  want_b('c', 2, 0, kind='folder'), want_b('d', 3, 0), want_b('h', 3, 1)])])
case('label', sec([page('main', [btn('a', 0, 0, label='a' * 47 + 'é'), btn('b', 1, 0, label='Mute'),
                                 btn('c', 2, 0, label=7), btn('d', 3, 0, label='x' * 48), btn('e', 0, 1, label='y' * 60),
                                 btn('f', 1, 1, label='€' * 17), btn('g', 2, 1, label='')])]),
     pages=[want_p('main', 4, 4, [want_b('a', 0, 0, label='a' * 47), want_b('b', 1, 0, label='Mute'),
                                  want_b('c', 2, 0), want_b('d', 3, 0, label='x' * 48),
                                  want_b('e', 0, 1, label='y' * 48), want_b('f', 1, 1, label='€' * 16),
                                  want_b('g', 2, 1)])])
case('icon', sec([page('main', [btn('a', 0, 0, icon=ICON[:31]), btn('b', 1, 0, icon=ICON),
                                btn('c', 2, 0, icon=ICON + b'x'), btn('d', 3, 0, icon=ICON.hex()), btn('e', 0, 1, icon=None)])]),
     pages=[want_p('main', 4, 4, [want_b('a', 0, 0), want_b('b', 1, 0, icon=ICON.hex()), want_b('c', 2, 0),
                                  want_b('d', 3, 0), want_b('e', 0, 1)])])
case('fill', sec([page('main', [btn('a', 0, 0, fill=True), btn('b', 1, 0, fill=False), btn('c', 2, 0, fill=1),
                                btn('d', 3, 0, fill='true')])]),
     pages=[want_p('main', 4, 4, [want_b('a', 0, 0, fill=1), want_b('b', 1, 0), want_b('c', 2, 0), want_b('d', 3, 0)])])
case('hue', sec([page('main', [btn('a', 0, 0, hue=9), btn('b', 1, 0, hue=8), btn('c', 2, 0, hue=0), btn('d', 3, 0, hue=-1),
                               btn('e', 0, 1, hue='3'), btn('f', 1, 1, hue=1)])]),
     pages=[want_p('main', 4, 4, [want_b('a', 0, 0), want_b('b', 1, 0, hue=8), want_b('c', 2, 0), want_b('d', 3, 0),
                                  want_b('e', 0, 1), want_b('f', 1, 1, hue=1)])])
case('bg and fg', sec([page('main', [btn('a', 0, 0, bg=0x1000000), btn('b', 1, 0, bg=0xFFFFFF, fg=0),
                                     btn('c', 2, 0, fg=0x1000000, bg=0x1F2A37), btn('d', 3, 0, bg=-5, fg='x')])]),
     pages=[want_p('main', 4, 4, [want_b('a', 0, 0), want_b('b', 1, 0, bg=0xFFFFFF, fg=0),
                                  want_b('c', 2, 0, bg=0x1F2A37), want_b('d', 3, 0)])])
case('folder targets', sec([page('main', [btn('a', 0, 0, kind='folder', target='main'),
                                          btn('b', 1, 0, kind='folder', target='f'),
                                          btn('c', 2, 0, kind='folder', target='nope'),
                                          btn('d', 3, 0, kind='folder'), btn('e', 0, 1, kind='folder', target=3),
                                          btn('g', 1, 1, target='f'), btn('h', 2, 1, kind='folder', target='later')]),
                            page('f', [btn('i', 1, 1, kind='folder', target='f')], cols=2, rows=2),
                            page('later', [], cols=1, rows=1)]),
     pages=[want_p('main', 4, 4, [want_b('a', 0, 0, kind='folder'), want_b('b', 1, 0, kind='folder', target=1),
                                  want_b('c', 2, 0, kind='folder'), want_b('d', 3, 0, kind='folder'),
                                  want_b('e', 0, 1, kind='folder'), want_b('g', 1, 1),
                                  want_b('h', 2, 1, kind='folder', target=2)]),
            want_p('f', 2, 2, [want_b('i', 1, 1, kind='folder', target=1)]),
            want_p('later', 1, 1, [])])
case('unknown keys at every level', sec([page('main', [btn('a', 0, 0, wobble=[1, {'x': 2}], label='A')], name='Main',
                                              extra={'z': None})], name='Studio', future=[1, 2, 3]),
     pages=[want_p('main', 4, 4, [want_b('a', 0, 0, label='A')])])
case('buttons sorted by (y, x)', sec([page('main', [btn('d', 3, 3), btn('b', 1, 0), btn('c', 0, 2), btn('a', 0, 0)])]),
     pages=[want_p('main', 4, 4, [want_b('a', 0, 0), want_b('b', 1, 0), want_b('c', 0, 2), want_b('d', 3, 3)])])
# "The device's decoder accepts any valid CBOR encoding": keys out of canonical order, a long-form integer
case('non-canonical encoding', Raw(bytes.fromhex('a2') + cbor('pages') + cbor([page('main', [A])]) + cbor('v') +
                            bytes.fromhex('1b0000000000000001')),
     pages=[want_p('main', 4, 4, [WA])])
