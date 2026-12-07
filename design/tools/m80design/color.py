"""Colour arithmetic for the design tokens.

Colours are written "#rrggbb" in lowercase and handled as (r, g, b) tuples of 8-bit sRGB values. Every function that
takes a colour accepts either form and returns tuples (fmt() turns a tuple back into text).

* mix: per-channel linear interpolation of the 8-bit values, rounded half up (what CSS color-mix(in srgb) does).
* snap565 / to565: the panel's RGB565 format. r5 = round(r*31/255), expanded as (r5<<3)|(r5>>2); green uses 6 bits,
  (g6<<2)|(g6>>4). No 8-bit value lies exactly half-way between two 5- or 6-bit steps, so the rounding is unambiguous.
* contrast: WCAG 2 contrast ratio from relative luminance.
* lstar: CIE L* (D65) from the same relative luminance, used for "visibly different" lightness steps.
"""
import re

_HEX = re.compile(r'^#[0-9a-f]{6}$')


def parse(hex_str):
    """'#rrggbb' (lowercase) -> (r, g, b). Raises ValueError for anything else."""
    if not isinstance(hex_str, str) or not _HEX.fullmatch(hex_str):
        raise ValueError('not a lowercase #rrggbb colour: %r' % (hex_str,))
    return int(hex_str[1:3], 16), int(hex_str[3:5], 16), int(hex_str[5:7], 16)


def _rgb(c):
    if isinstance(c, str):
        return parse(c)
    if (isinstance(c, (tuple, list)) and len(c) == 3
            and all(isinstance(v, int) and not isinstance(v, bool) and 0 <= v <= 255 for v in c)):
        return tuple(c)
    raise ValueError('not a colour: %r' % (c,))


def fmt(rgb):
    """(r, g, b) -> '#rrggbb'."""
    r, g, b = _rgb(rgb)
    return '#%02x%02x%02x' % (r, g, b)


def mix(a, b, pct):
    """pct percent of a mixed into b (pct=100 gives a, 0 gives b), per channel, rounded half up."""
    if not isinstance(pct, int) or isinstance(pct, bool) or not 0 <= pct <= 100:
        raise ValueError('mix percentage must be an integer 0..100: %r' % (pct,))
    a, b = _rgb(a), _rgb(b)
    return tuple((x * pct + y * (100 - pct) + 50) // 100 for x, y in zip(a, b))


def _q(v, bits):
    """8-bit value -> nearest n-bit value (half up; ties cannot occur for 5 or 6 bits)."""
    top = (1 << bits) - 1
    return (v * top * 2 + 255) // (255 * 2)


def to565(rgb):
    """The RGB565 word for a colour (rounded to the nearest panel colour)."""
    r, g, b = _rgb(rgb)
    return (_q(r, 5) << 11) | (_q(g, 6) << 5) | _q(b, 5)


def from565(word):
    """RGB565 word -> expanded 8-bit (r, g, b)."""
    r5, g6, b5 = (word >> 11) & 0x1F, (word >> 5) & 0x3F, word & 0x1F
    return (r5 << 3) | (r5 >> 2), (g6 << 2) | (g6 >> 4), (b5 << 3) | (b5 >> 2)


def snap565(rgb):
    """The colour the panel actually shows: snapped to RGB565 and expanded back to 8 bits."""
    return from565(to565(rgb))


def _lin(v):
    c = v / 255.0
    return c / 12.92 if c <= 0.03928 else ((c + 0.055) / 1.055) ** 2.4


def luminance(rgb):
    """WCAG 2 relative luminance, 0..1."""
    r, g, b = _rgb(rgb)
    return 0.2126 * _lin(r) + 0.7152 * _lin(g) + 0.0722 * _lin(b)


def contrast(a, b):
    """WCAG 2 contrast ratio between two colours, 1.0..21.0 (order does not matter)."""
    la, lb = luminance(a), luminance(b)
    hi, lo = max(la, lb), min(la, lb)
    return (hi + 0.05) / (lo + 0.05)


def lstar(rgb):
    """CIE L* (0..100) of a colour."""
    y = luminance(rgb)
    f = y ** (1.0 / 3.0) if y > 216.0 / 24389.0 else (24389.0 / 27.0 * y + 16.0) / 116.0
    return 116.0 * f - 16.0
