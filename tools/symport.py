#!/usr/bin/env python3
"""Carry recovered function names from one stripped build to a newer one of the same project.

    symport.py --new <0.13.4 app.bin> --manual re/symbols-0.13.4.manual.json --out re/symbols-0.13.4.json
               [--old smartKeyboard_260302.bin --old-syms re/symbols.json]

There is no reference build for ESP-IDF v5.5.3 (tools/symmatch.py needs one), and the vendor's 0.13.4 build was compiled
with different code generation than the March build (instructions are scheduled differently), so byte signatures rarely
carry over. Anchors that survive a recompile are used instead:
  1. strings   - the set of string literals a function references (log formats, ESP_RETURN_ON_FALSE messages, the
                 __func__ names those macros embed, assert expressions). A function in the new image whose string set
                 equals that of exactly one named old function, and no other new function's, gets its name.
  2. funcname  - a function that references a string equal to its own old name (__func__ in ESP_RETURN_ON_FALSE /
                 ESP_LOGx(__func__)) when no other unnamed function references it.
  3. exact     - position-independent token streams (tools/symmatch.tokenize) equal and unique on both sides.
  4. callgraph - for every named pair with the same number of direct calls, the calls are paired in order; consistent
                 votes name the new callees. Iterated to a fixpoint.
Function boundaries in the new image are approximated by candidate starts (call/jump targets and code pointers).
Output: {"0x4...": {"name", "method", "conf", "old": "0x4..." }}. Names are hints for reading code, verify before relying
on one. Read-only analysis helper.
"""
import argparse, bisect, collections, difflib, json, os, re, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import fwimage, xref
from symmatch import Mem, tokenize, dec_xfer, dec_pair  # noqa: E402

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..')


def code_chunks(img):
    out = []
    for s in img.segments:
        if (s.vaddr >> 24 == 0x40 and s.vaddr < 0x40080000) or (s.vaddr >> 24 == 0x4F and len(s.data) > 0x1000):
            out.append((s.vaddr, s.data))
    return out


def in_code(chunks, a):
    return any(b <= a < b + len(d) for b, d in chunks)


def candidates(mem, chunks):
    """Likely function starts: direct call/jump targets and lui/auipc-formed addresses that land in code."""
    starts = set()
    for base, d in chunks:
        pc = base; end = base + len(d); hi = {}
        while pc + 2 <= end:
            lo = d[pc - base] | d[pc - base + 1] << 8
            n = 4 if lo & 3 == 3 else 2
            x = dec_xfer(mem, pc)
            if x and x[1] and in_code(chunks, x[0]): starts.add(x[0])      # calls only (jumps land mid-function)
            if n == 4 and pc + 4 <= end:
                w = int.from_bytes(d[pc - base:pc - base + 4], 'little')
                if w & 0x7f in (0x37, 0x17): hi[(w >> 7) & 31] = pc
                elif w & 0x7f == 0x13 and (w >> 12) & 7 == 0 and (w >> 15) & 31 in hi:
                    t = dec_pair(mem, hi[(w >> 15) & 31], pc)
                    if t is not None and in_code(chunks, t) and t % 2 == 0: starts.add(t)
            pc += n
    return starts


def calls(mem, start, end):
    out = []; pc = start
    while pc + 2 <= end:
        lo = mem.u16(pc)
        if lo is None: break
        x = dec_xfer(mem, pc)
        if x:
            if x[1]: out.append(x[0])
            pc += x[2]; continue
        pc += 4 if lo & 3 == 3 else 2
    return out


def string_at(img, a):
    b = img.read(a, 200)
    if not b: return None
    i = b.find(b'\0')
    if i < 3: return None
    s = b[:i]
    if any(c < 0x20 and c not in (9, 10, 13) for c in s): return None
    return s.decode('utf-8', 'replace')


class View:
    """Functions of one image: starts, ends, string sets, call lists."""
    def __init__(self, img, starts, sizes=None):
        self.img = img; self.chunks = code_chunks(img); self.mem = Mem(self.chunks)
        self.starts = sorted(starts)
        self.sizes = sizes or {}
        self.strs = collections.defaultdict(set)
        self.strcount = collections.defaultdict(collections.Counter)   # function -> string -> number of references
        for tgt, refs in sorted(xref.scan(img).items()):
            s = string_at(img, tgt) if not in_code(self.chunks, tgt) else None
            if s is None: continue
            for r in refs:
                f = self.func_of(r)
                if f is not None: self.strs[f].add(s); self.strcount[f][s] += 1
    def end(self, f):
        if f in self.sizes: return f + self.sizes[f]
        i = bisect.bisect_right(self.starts, f)
        return self.starts[i] if i < len(self.starts) else f + 0x400
    def func_of(self, a):
        i = bisect.bisect_right(self.starts, a) - 1
        if i < 0: return None
        f = self.starts[i]
        return f if a < self.end(f) else None


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--old', default=os.path.join(ROOT, 'smartKeyboard_260302.bin'))
    ap.add_argument('--old-syms', default=os.path.join(ROOT, 're/symbols.json'))
    ap.add_argument('--new', required=True)
    ap.add_argument('--out', required=True)
    ap.add_argument('--manual', default=None, help='JSON {"0x4...": "name" | {"name": ..., "note": ...}} of hand-verified '
                    'names (vendor code, functions the methods miss); they take precedence')
    a = ap.parse_args()
    old_img, new_img = fwimage.load(a.old), fwimage.load(a.new)
    osyms = {int(k, 16): v for k, v in json.load(open(a.old_syms)).items()}
    oc = code_chunks(old_img)
    ofun = {ad: v for ad, v in osyms.items() if v.get('size') and in_code(oc, ad)}
    old = View(old_img, ofun.keys(), {ad: v['size'] for ad, v in ofun.items()})
    nmem = Mem(code_chunks(new_img))
    new = View(new_img, candidates(nmem, code_chunks(new_img)))
    print(f'old named functions: {len(ofun)}, new candidate starts: {len(new.starts)}', file=sys.stderr)

    names = {}; claimed = {}
    def accept(o, n, method, conf):
        if n in names or o in claimed: return False
        names[n] = {'name': ofun[o]['name'], 'method': method, 'conf': conf, 'old': f'{o:#x}'}
        claimed[o] = n; return True

    # 1. identical string sets, unique on both sides
    def sigs(view, keys):
        d = collections.defaultdict(list)
        for f in keys:
            s = view.strs.get(f)
            if s: d[frozenset(s)].append(f)
        return d
    os_, ns_ = sigs(old, ofun), sigs(new, new.starts)
    for sig, olds in sorted(os_.items(), key=lambda kv: sorted(kv[0])):
        news = ns_.get(sig, [])
        if len(olds) == 1 and len(news) == 1:
            accept(olds[0], news[0], 'strings', 'high' if len(sig) > 1 or len(next(iter(sig))) > 12 else 'medium')
    print(f'strings: {len(names)}', file=sys.stderr)

    # 2. own-name string (__func__)
    byname = {}
    for o, v in ofun.items(): byname.setdefault(v['name'], o)
    refs = collections.defaultdict(list)
    for f in new.starts:
        own = [s for s in new.strs.get(f, ()) if s in byname]
        if not own: continue
        # several __func__ strings: inlined helpers (HAL_ASSERT in *_ll_* / *_hal_*) contribute theirs too; the
        # function's own name is the one its ESP_RETURN_ON_FALSE / log calls reference most
        own.sort(key=lambda s: (-new.strcount[f][s], ('_ll_' in s or '_hal_' in s), s))
        refs[own[0]].append(f)
    n0 = len(names)
    for s in sorted(refs):
        fs = [f for f in refs[s] if f not in names]
        if len(fs) == 1: accept(byname[s], fs[0], 'funcname', 'medium')
    print(f'funcname: +{len(names) - n0}', file=sys.stderr)

    # 3. exact token streams
    n0 = len(names)
    K = 8
    index = collections.defaultdict(list)
    for st in new.starts:
        t = tokenize(nmem, st, new.end(st))[0]
        if len(t) >= K: index[tuple(map(str, t))].append(st)
    osig = collections.defaultdict(list)
    for ad, v in ofun.items():
        t = tokenize(old.mem, ad, ad + v['size'])[0]
        if len(t) >= K: osig[tuple(map(str, t))].append(ad)
    for sig, olds in sorted(osig.items(), key=lambda kv: kv[1]):
        news = index.get(sig, [])
        if len(olds) == 1 and len(news) == 1: accept(olds[0], news[0], 'exact', 'high')
    print(f'exact: +{len(names) - n0}', file=sys.stderr)

    def similar_shape(o, n):
        """Callee sanity check: comparable size and instruction mix (votes alone mis-pair when lists drift)."""
        osz, nsz = ofun[o]['size'], new.end(n) - n
        if not (0.6 <= nsz / osz <= 1.7): return False
        ot = [str(t) for t in tokenize(old.mem, o, o + osz)[0]]
        nt = [str(t) for t in tokenize(nmem, n, n + nsz)[0]]
        return difflib.SequenceMatcher(None, ot, nt, autojunk=False).ratio() >= 0.35

    # 4. callgraph: pairs whose call lists have the same length and agree wherever both callees are already named
    for rnd in range(8):
        votes = collections.defaultdict(collections.Counter)
        for n, e in list(names.items()):
            o = int(e['old'], 16)
            oc_ = calls(old.mem, o, old.end(o)); nc_ = calls(nmem, n, new.end(n))
            if len(oc_) != len(nc_) or not oc_: continue
            agree = sum(1 for x, y in zip(oc_, nc_) if x in claimed and claimed[x] == y)
            clash = any(x in claimed and claimed[x] != y or (y in names and names[y]['old'] != f'{x:#x}')
                        for x, y in zip(oc_, nc_))
            if clash: continue
            for x, y in zip(oc_, nc_):
                if x in ofun: votes[x][y] += 2 if agree else 1
        added = 0
        for o, cnt in sorted(votes.items()):
            if o in claimed: continue
            (n, k), = cnt.most_common(1)
            if len(cnt) == 1 and k >= 2 and similar_shape(o, n) and accept(o, n, 'callgraph', 'high' if k > 2 else 'medium'):
                added += 1
        print(f'callgraph round {rnd}: +{added}', file=sys.stderr)
        if not added: break
    if a.manual:
        for k, v in json.load(open(a.manual)).items():
            if k.startswith('_'): continue
            v = {'name': v} if isinstance(v, str) else dict(v)
            v.update(method='manual', conf='high')
            names[int(k, 16)] = v
    print(f'total {len(names)}', file=sys.stderr)
    json.dump({f'{k:#x}': v for k, v in sorted(names.items())}, open(a.out, 'w'), indent=0)


if __name__ == '__main__':
    main()
