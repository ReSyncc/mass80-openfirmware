"""M80I image files: wallpapers, artwork and icons as the keyboard stores them.

Layout, all little-endian:
    magic "M80I" | w: u16 | h: u16 | fmt: u8 | reserved: u8 | reserved: u16      (12 bytes)
    fmt 0  RGB565         w*h u16 pixel words
    fmt 1  RGB565 + A8    w*h u16 pixel words, then w*h alpha bytes
    fmt 2  A8 only        w*h alpha bytes (an icon, tinted on the keyboard)
Rows run top to bottom, pixels left to right. 1 <= w, h <= 480. The encoder writes the reserved fields as zero; the
decoder ignores them.

In this module an image's colours are rows of colours (h lists of w "#rrggbb" strings or (r, g, b) tuples) and its
alpha is rows of 0..255 ints. Colours are rounded to the nearest RGB565 value, and decode() returns the expanded
8-bit values, so decode(encode(...)) gives back the snapped colours.
"""
import struct

from . import color

MAGIC = b'M80I'
HEADER = struct.Struct('<4sHHBBH')
MAX_SIDE = 480
FORMATS = {0: (True, False), 1: (True, True), 2: (False, True)}  # fmt -> (has RGB565 plane, has A8 plane)


def _check_dims(w, h):
    for name, v in (('w', w), ('h', h)):
        if not isinstance(v, int) or isinstance(v, bool) or not 1 <= v <= MAX_SIDE:
            raise ValueError('%s must be 1..%d, not %r' % (name, MAX_SIDE, v))


def payload_size(w, h, fmt):
    rgb, alpha = FORMATS[fmt]
    return w * h * ((2 if rgb else 0) + (1 if alpha else 0))


def _rows(name, rows, w, h):
    if not isinstance(rows, (list, tuple)) or len(rows) != h or any(
            not isinstance(r, (list, tuple)) or len(r) != w for r in rows):
        raise ValueError('%s must be %d rows of %d values' % (name, h, w))
    return [v for r in rows for v in r]


def encode(w, h, fmt, rgb=None, alpha=None):
    """The bytes of an M80I file. rgb is required for fmt 0 and 1, alpha for fmt 1 and 2; neither may be extra."""
    _check_dims(w, h)
    if fmt not in FORMATS:
        raise ValueError('fmt must be 0 (RGB565), 1 (RGB565 + A8) or 2 (A8), not %r' % (fmt,))
    want_rgb, want_alpha = FORMATS[fmt]
    if (rgb is not None) != want_rgb:
        raise ValueError('fmt %d %s colours' % (fmt, 'needs' if want_rgb else 'takes no'))
    if (alpha is not None) != want_alpha:
        raise ValueError('fmt %d %s alpha' % (fmt, 'needs' if want_alpha else 'takes no'))
    out = bytearray(HEADER.pack(MAGIC, w, h, fmt, 0, 0))
    if want_rgb:
        for c in _rows('rgb', rgb, w, h):
            out += struct.pack('<H', color.to565(c))
    if want_alpha:
        values = _rows('alpha', alpha, w, h)
        if any(not isinstance(a, int) or isinstance(a, bool) or not 0 <= a <= 255 for a in values):
            raise ValueError('alpha values must be integers 0..255')
        out += bytes(values)
    return bytes(out)


def decode(data):
    """{"w", "h", "fmt", "rgb888": rows of "#rrggbb" or None, "alpha": rows of ints or None}. Raises ValueError for a
    wrong magic, an unknown fmt, a zero or oversized dimension or a length that does not match the header."""
    if len(data) < HEADER.size:
        raise ValueError('shorter than the %d-byte header' % HEADER.size)
    magic, w, h, fmt, _, _ = HEADER.unpack_from(data)
    if magic != MAGIC:
        raise ValueError('not an M80I file (magic %r)' % (magic,))
    if fmt not in FORMATS:
        raise ValueError('unknown fmt %d' % fmt)
    _check_dims(w, h)
    want = HEADER.size + payload_size(w, h, fmt)
    if len(data) != want:
        raise ValueError('%d bytes, but a %d x %d fmt %d image is %d' % (len(data), w, h, fmt, want))
    has_rgb, has_alpha = FORMATS[fmt]
    pos = HEADER.size
    rgb = alpha = None
    if has_rgb:
        words = struct.unpack_from('<%dH' % (w * h), data, pos)
        pos += 2 * w * h
        rgb = [[color.fmt(color.from565(words[y * w + x])) for x in range(w)] for y in range(h)]
    if has_alpha:
        alpha = [list(data[pos + y * w:pos + (y + 1) * w]) for y in range(h)]
    return {'w': w, 'h': h, 'fmt': fmt, 'rgb888': rgb, 'alpha': alpha}
