#!/usr/bin/env python3
"""Linked flash size of the bitmap fonts in a built firmware image, against the design's font budget.

    .venv/bin/python firmware/components/ui/fonts/measure_fonts.py [firmware/build/m80fw.elf] [--json]

For every font compiled into the image -- the twelve generated assets (m80_font_*.c) and any LVGL built-in font
(lv_font_*.c) -- the bytes its source file contributes to the linked image: every data object the file defines
(glyph bitmap, glyph descriptors, cmaps and unicode lists, kerning classes, the lv_font_fmt_txt_dsc_t and the
lv_font_t), read from the ELF symbol table (st_size of each STT_OBJECT; the file's local objects follow its STT_FILE
symbol, its global lv_font_t is found by name). Alignment padding between objects is not counted.

Budget (design/tokens/core.json "font-budget"): the sum of the twelve assets against the 400 KB target and the 600 KB
ceiling; exit status 1 over the ceiling. The design side's own estimate of the same assets is
design/assets/fonts/measured.json (`python tools/gen_tokens.py --font-budget`); its per-asset figures are shown
alongside. Needs pyelftools.
"""
import json
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, '..', '..', '..', '..'))


def measure(elf_path):
    """{source file name: bytes} for every *font*.c file with objects in the image."""
    from elftools.elf.elffile import ELFFile
    sizes = {}
    with open(elf_path, 'rb') as f:
        elf = ELFFile(f)
        symtab = elf.get_section_by_name('.symtab')
        current = None
        globals_ = {}
        for sym in symtab.iter_symbols():
            kind = sym['st_info']['type']
            if kind == 'STT_FILE':
                current = sym.name
                continue
            if kind != 'STT_OBJECT' or sym['st_shndx'] in ('SHN_UNDEF', 'SHN_ABS') or sym['st_size'] == 0:
                continue
            if sym['st_info']['bind'] == 'STB_LOCAL':
                if current and (current.startswith('m80_font_') or current.startswith('lv_font_')):
                    sizes[current] = sizes.get(current, 0) + sym['st_size']
            elif sym.name.startswith('m80_font_') or sym.name.startswith('lv_font_'):
                globals_[sym.name] = sym['st_size']
        for name, size in globals_.items():
            if name + '.c' in sizes or name.startswith('m80_font_'):
                sizes[name + '.c'] = sizes.get(name + '.c', 0) + size
    return sizes


def main(argv):
    args = [a for a in argv if not a.startswith('--')]
    elf = args[0] if args else os.path.join(ROOT, 'firmware', 'build', 'm80fw.elf')
    sizes = measure(elf)
    with open(os.path.join(HERE, 'fonts.json'), encoding='utf-8') as f:
        manifest = json.load(f)
    with open(os.path.join(ROOT, 'design', 'tokens', 'core.json'), encoding='utf-8') as f:
        budget = json.load(f)['font-budget']
    try:
        with open(os.path.join(ROOT, 'design', 'assets', 'fonts', 'measured.json'), encoding='utf-8') as f:
            design = json.load(f)['assets']
    except FileNotFoundError:
        design = {}
    rows = []
    for aid, a in manifest['assets'].items():
        linked = sizes.get(a['symbol'] + '.c', 0)
        face = {'Geist': 'Geist', 'Geist Mono': 'Geist Mono', 'Alexandria': 'Alexandria'}[a['family']]
        est = design.get('%s %s' % (a['token'], face), {}).get('bytes')
        rows.append({'asset': aid, 'symbol': a['symbol'], 'glyphs': a['count'], 'bitmap': a['bitmap'],
                     'linked': linked, 'design': est})
    mine = {a['symbol'] + '.c' for a in manifest['assets'].values()}
    others = {k: v for k, v in sizes.items() if k not in mine}
    total = sum(r['linked'] for r in rows)
    doc = {'elf': os.path.relpath(elf, ROOT), 'assets': rows, 'total': total, 'other_fonts': others,
           'target': budget['target'], 'ceiling': budget['ceiling']}
    if '--json' in argv:
        print(json.dumps(doc, indent=2))
    else:
        print('%-20s %6s %8s %8s %8s %7s' % ('asset', 'glyphs', 'bitmap', 'linked', 'design', 'delta'))
        for r in rows:
            d = r['design']
            print('%-20s %6d %8d %8d %8s %7s' % (r['asset'], r['glyphs'], r['bitmap'], r['linked'],
                                                d if d is not None else '-',
                                                '%+.1f%%' % (100.0 * (r['linked'] - d) / d) if d else '-'))
        dt = sum(r['design'] or 0 for r in rows)
        print('total %d bytes (%.1f KB) linked in %d assets; design estimate %d (%.1f KB); target %d, ceiling %d'
              % (total, total / 1024, len(rows), dt, dt / 1024, budget['target'], budget['ceiling']))
        for k, v in sorted(others.items()):
            print('other font in the image: %s %d bytes' % (k, v))
    missing = [r['asset'] for r in rows if not r['linked']]
    if missing:
        print('error: not in the image: ' + ', '.join(missing), file=sys.stderr)
        return 1
    return 1 if total > budget['ceiling'] else 0


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
