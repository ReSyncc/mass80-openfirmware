import pytest

from m80design import color


def test_parse_and_fmt_round_trip():
    assert color.parse('#07080a') == (7, 8, 10)
    assert color.fmt((7, 8, 10)) == '#07080a'
    assert color.fmt('#ffb02e') == '#ffb02e'


@pytest.mark.parametrize('bad', ['07080a', '#fff', '#FFB02E', '#ffb02', '#ffb02e0', '#gg0000', '', None, 7])
def test_parse_rejects_malformed(bad):
    with pytest.raises(ValueError):
        color.parse(bad)


def test_fmt_rejects_out_of_range():
    with pytest.raises(ValueError):
        color.fmt((256, 0, 0))


def test_snap565_known_value():
    assert color.fmt(color.snap565('#07080a')) == '#080808'


def test_snap565_extremes_and_primaries():
    assert color.fmt(color.snap565('#000000')) == '#000000'
    assert color.fmt(color.snap565('#ffffff')) == '#ffffff'
    assert color.to565('#ffffff') == 0xFFFF
    assert color.to565('#ff0000') == 0xF800
    assert color.to565('#00ff00') == 0x07E0
    assert color.to565('#0000ff') == 0x001F


def test_snap565_is_idempotent_and_matches_to565():
    for v in range(256):
        rgb = (v, v, v)
        s = color.snap565(rgb)
        assert color.snap565(s) == s
        assert color.to565(s) == color.to565(rgb)
        # expansion of the 565 word gives back the snapped colour
        w = color.to565(rgb)
        r5, g6, b5 = w >> 11, (w >> 5) & 0x3F, w & 0x1F
        assert s == ((r5 << 3) | (r5 >> 2), (g6 << 2) | (g6 >> 4), (b5 << 3) | (b5 >> 2))


def test_mix_known_value():
    assert color.fmt(color.mix('#ffffff', '#000000', 19)) == '#303030'


def test_mix_endpoints_and_direction():
    assert color.mix('#ff0000', '#0000ff', 100) == (255, 0, 0)
    assert color.mix('#ff0000', '#0000ff', 0) == (0, 0, 255)
    # pct is the share of the first colour
    assert color.mix('#c80000', '#000000', 25) == (50, 0, 0)


def test_mix_rounds_half_up():
    # 1 * 50 / 100 = 0.5 rounds up to 1 (Python's round() would give 0)
    assert color.mix('#010101', '#000000', 50) == (1, 1, 1)
    # 3 * 50 / 100 = 1.5 -> 2, 5 * 50 / 100 = 2.5 -> 3
    assert color.mix('#030503', '#000000', 50) == (2, 3, 2)


@pytest.mark.parametrize('pct', [-1, 101, 19.5])
def test_mix_rejects_bad_pct(pct):
    with pytest.raises(ValueError):
        color.mix('#ffffff', '#000000', pct)


def test_contrast_black_white():
    assert color.contrast('#000000', '#ffffff') == 21.0
    assert color.contrast('#ffffff', '#000000') == 21.0
    assert color.contrast('#777777', '#777777') == 1.0


def test_contrast_known_mid_value():
    # #767676 on white is the classic 4.54:1 grey
    assert color.contrast('#767676', '#ffffff') == pytest.approx(4.54, abs=0.01)


def test_lstar():
    assert color.lstar('#000000') == pytest.approx(0.0)
    assert color.lstar('#ffffff') == pytest.approx(100.0)
    assert color.lstar('#777777') == pytest.approx(50.0, abs=0.5)
    # monotonic over the grey ramp
    vals = [color.lstar((v, v, v)) for v in range(256)]
    assert all(b > a for a, b in zip(vals, vals[1:]))


def test_parse_rejects_trailing_newline():
    import pytest
    from m80design import color
    with pytest.raises(Exception):
        color.parse('#ffffff\n')
