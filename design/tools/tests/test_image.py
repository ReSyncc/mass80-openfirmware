"""M80I image files: 12-byte little-endian header, then an RGB565 plane, an A8 plane, or both."""
import struct

import pytest

from m80design import image


def test_header_layout_and_little_endian_pixels():
    data = image.encode(1, 1, 0, rgb=[['#ff0000']])
    assert data[:4] == b'M80I'
    assert struct.unpack('<4sHHBBH', data[:12]) == (b'M80I', 1, 1, 0, 0, 0)
    assert data[12:] == b'\x00\xf8'  # 0xF800, low byte first
    assert len(data) == 14


def test_dimensions_are_little_endian_u16():
    data = image.encode(300, 2, 2, alpha=[[0] * 300, [255] * 300])
    assert data[4:8] == bytes([0x2C, 0x01, 0x02, 0x00])


def test_rows_top_to_bottom_and_planes_in_order():
    rgb = [['#ff0000', '#00ff00'], ['#0000ff', '#ffffff']]
    alpha = [[0, 128], [255, 7]]
    data = image.encode(2, 2, 1, rgb=rgb, alpha=alpha)
    words = struct.unpack('<4H', data[12:20])
    assert words == (0xF800, 0x07E0, 0x001F, 0xFFFF)
    assert data[20:] == bytes([0, 128, 255, 7])  # the A8 plane follows the RGB565 plane


@pytest.mark.parametrize('fmt', [0, 1, 2])
def test_round_trip(fmt):
    rgb = [['#000000', '#ffffff', '#ffae31'], ['#101418', '#5aa6ff', '#39db84']] if fmt != 2 else None
    alpha = [[0, 1, 2], [128, 254, 255]] if fmt != 0 else None
    data = image.encode(3, 2, fmt, rgb=rgb, alpha=alpha)
    assert len(data) == 12 + 6 * {0: 2, 1: 3, 2: 1}[fmt]
    assert image.decode(data) == {'w': 3, 'h': 2, 'fmt': fmt, 'rgb888': rgb, 'alpha': alpha}


def test_colours_are_rounded_to_rgb565():
    data = image.encode(1, 1, 0, rgb=[['#808080']])
    assert image.decode(data)['rgb888'] == [['#848284']]  # RGB565 has no exact mid grey
    assert image.encode(1, 1, 0, rgb=[[(128, 128, 128)]]) == data


def test_largest_image():
    data = image.encode(480, 480, 2, alpha=[[0] * 480] * 480)
    assert len(data) == 12 + 480 * 480
    assert image.decode(data)['w'] == 480


@pytest.mark.parametrize('args', [
    dict(w=0, h=1, fmt=2, alpha=[[]]),
    dict(w=1, h=481, fmt=2, alpha=[[0]] * 481),
    dict(w=481, h=1, fmt=2, alpha=[[0] * 481]),
    dict(w=1, h=1, fmt=3, alpha=[[0]]),
    dict(w=1, h=1, fmt=0),                                   # rgb missing
    dict(w=1, h=1, fmt=1, rgb=[['#000000']]),                # alpha missing
    dict(w=1, h=1, fmt=2, rgb=[['#000000']], alpha=[[0]]),   # rgb not allowed in A8 only
    dict(w=1, h=1, fmt=0, rgb=[['#000000']], alpha=[[0]]),   # alpha not allowed in RGB565 only
    dict(w=2, h=1, fmt=0, rgb=[['#000000']]),                # row too short
    dict(w=1, h=2, fmt=0, rgb=[['#000000']]),                # too few rows
    dict(w=1, h=1, fmt=2, alpha=[[256]]),
    dict(w=1, h=1, fmt=2, alpha=[[-1]]),
    dict(w=1, h=1, fmt=0, rgb=[['#GG0000']]),
])
def test_encode_rejects(args):
    w, h, fmt = args.pop('w'), args.pop('h'), args.pop('fmt')
    with pytest.raises(ValueError):
        image.encode(w, h, fmt, **args)


def _hdr(w=1, h=1, fmt=0, magic=b'M80I'):
    return struct.pack('<4sHHBBH', magic, w, h, fmt, 0, 0)


@pytest.mark.parametrize('data', [
    b'',
    b'M80I',
    _hdr()[:11],
    _hdr(magic=b'M80J') + b'\x00\x00',
    _hdr(fmt=3) + b'\x00\x00',
    _hdr(w=0) + b'',
    _hdr(h=0) + b'',
    _hdr(w=481, fmt=2) + bytes(481),
    _hdr(h=481, fmt=2) + bytes(481),
    _hdr() + b'\x00',            # one byte short
    _hdr() + b'\x00\x00\x00',    # one byte long
    _hdr(fmt=1) + b'\x00\x00',   # A8 plane missing
])
def test_decode_rejects(data):
    with pytest.raises(ValueError):
        image.decode(data)


def test_decode_ignores_reserved_bytes():
    data = bytearray(image.encode(1, 1, 2, alpha=[[9]]))
    data[9] = 0xAA
    data[10:12] = b'\x01\x02'
    assert image.decode(bytes(data))['alpha'] == [[9]]
