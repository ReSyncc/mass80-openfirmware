"""A minimal read-only OpenType reader: enough to verify the vendored fonts without fontTools.

Reads the table directory, the character map (cmap formats 4 and 12), the name table, the variation axes and
named instances (fvar), and the feature tags of GSUB or GPOS. Stdlib only; every offset is bounds-checked, so a
damaged or hostile file raises FontError instead of reading out of range.
"""
import struct


class FontError(ValueError):
    pass


def _fixed(v):
    return v / 65536.0


class Font:
    def __init__(self, path):
        with open(path, 'rb') as f:
            self.data = f.read()
        self.path = path
        if self.data[:4] not in (b'\x00\x01\x00\x00', b'OTTO', b'true'):
            raise FontError('%s: not a TrueType/OpenType font' % path)
        (n,) = self._unpack('>H', 4)
        self.tables = {}
        for i in range(n):
            tag, _, off, length = self._unpack('>4sIII', 12 + 16 * i)
            if off + length > len(self.data):
                raise FontError('%s: table %r runs past the end of the file' % (path, tag))
            self.tables[tag.decode('latin-1')] = (off, length)

    def _unpack(self, fmt, off):
        size = struct.calcsize(fmt)
        if off < 0 or off + size > len(self.data):
            raise FontError('%s: read past the end of the file at %d' % (self.path, off))
        return struct.unpack_from(fmt, self.data, off)

    def _table(self, tag):
        if tag not in self.tables:
            return None
        return self.tables[tag][0]

    # ---- cmap -----------------------------------------------------------------------------------------------

    def codepoints(self):
        """Every code point the font maps to a glyph other than .notdef."""
        base = self._table('cmap')
        if base is None:
            raise FontError('%s: no cmap table' % self.path)
        _, n = self._unpack('>HH', base)
        subs = {}
        for i in range(n):
            pid, eid, off = self._unpack('>HHI', base + 4 + 8 * i)
            subs[(pid, eid)] = base + off
        for key in ((3, 10), (0, 6), (0, 4), (3, 1), (0, 3)):
            if key in subs:
                (fmt,) = self._unpack('>H', subs[key])
                if fmt == 12:
                    return self._cmap12(subs[key])
                if fmt == 4:
                    return self._cmap4(subs[key])
        raise FontError('%s: no Unicode cmap subtable in format 4 or 12' % self.path)

    def _cmap4(self, at):
        seg2 = self._unpack('>H', at + 6)[0]
        seg = seg2 // 2
        ends = self._unpack('>%dH' % seg, at + 14)
        starts = self._unpack('>%dH' % seg, at + 16 + seg2)
        deltas = self._unpack('>%dh' % seg, at + 16 + 2 * seg2)
        ro_at = at + 16 + 3 * seg2
        ros = self._unpack('>%dH' % seg, ro_at)
        out = set()
        for i in range(seg):
            for cp in range(starts[i], ends[i] + 1):
                if cp == 0xFFFF:
                    continue
                if ros[i] == 0:
                    gid = (cp + deltas[i]) & 0xFFFF
                else:
                    gid = self._unpack('>H', ro_at + 2 * i + ros[i] + 2 * (cp - starts[i]))[0]
                    if gid:
                        gid = (gid + deltas[i]) & 0xFFFF
                if gid:
                    out.add(cp)
        return out

    def _cmap12(self, at):
        (n,) = self._unpack('>I', at + 12)
        out = set()
        for i in range(n):
            start, end, gid = self._unpack('>III', at + 16 + 12 * i)
            if end < start or end - start > 0x10FFFF:
                raise FontError('%s: bad cmap group' % self.path)
            for cp in range(start, end + 1):
                if gid + (cp - start):
                    out.add(cp)
        return out

    # ---- name -----------------------------------------------------------------------------------------------

    def name(self, name_id):
        """A name record as text: Windows English first, then Macintosh Roman; None when absent."""
        base = self._table('name')
        if base is None:
            return None
        _, count, strings = self._unpack('>HHH', base)
        found = {}
        for i in range(count):
            pid, eid, lang, nid, length, off = self._unpack('>6H', base + 6 + 12 * i)
            if nid != name_id:
                continue
            raw = self.data[base + strings + off: base + strings + off + length]
            if (pid, eid, lang) == (3, 1, 0x409):
                found[0] = raw.decode('utf-16-be', 'replace')
            elif (pid, eid, lang) == (1, 0, 0):
                found[1] = raw.decode('latin-1')
        return found.get(0, found.get(1))

    # ---- fvar -----------------------------------------------------------------------------------------------

    def axes(self):
        """[(tag, minimum, default, maximum)] for a variable font, [] for a static one."""
        base = self._table('fvar')
        if base is None:
            return []
        _, _, axes_off, _, n, size, _, _ = self._unpack('>8H', base)
        out = []
        for i in range(n):
            tag, lo, df, hi = self._unpack('>4siii', base + axes_off + size * i)
            out.append((tag.decode('latin-1'), _fixed(lo), _fixed(df), _fixed(hi)))
        return out

    def instances(self):
        """[(name, {axis tag: value})] for the named instances of a variable font."""
        base = self._table('fvar')
        if base is None:
            return []
        _, _, axes_off, _, n_axes, axis_size, n_inst, inst_size = self._unpack('>8H', base)
        tags = [a[0] for a in self.axes()]
        out = []
        at = base + axes_off + axis_size * n_axes
        for i in range(n_inst):
            nid, _ = self._unpack('>HH', at + inst_size * i)
            coords = self._unpack('>%di' % n_axes, at + inst_size * i + 4)
            out.append((self.name(nid), {t: _fixed(c) for t, c in zip(tags, coords)}))
        return out

    # ---- layout features ------------------------------------------------------------------------------------

    def features(self, table='GSUB'):
        """The feature tags listed in GSUB (or GPOS): {'tnum', 'liga', ...}."""
        base = self._table(table)
        if base is None:
            return set()
        (feat_off,) = self._unpack('>H', base + 6)
        (n,) = self._unpack('>H', base + feat_off)
        return {self._unpack('>4s', base + feat_off + 2 + 6 * i)[0].decode('latin-1') for i in range(n)}
