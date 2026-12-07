"""imaging on the custom firmware in the emulator: dbg.imaging as the contract specifies it
(docs/contracts/imaging/README.md "Diagnostics and test hook", seam S3). Written against the maintainer's stub for the
consumer lanes (home-fw, media-fw); every check holds for the finished feature. imaging-fw adds the contract's
acceptance tests here (or in more tests/test_m80fw_imaging_*.py files)."""
import pytest
from m80fw_util import requires_fw, boot, hello, assert_healthy, LinkError

pytestmark = requires_fw
KEYS = {'mode', 'sha', 'status', 'shown', 'on_image', 'loads', 'failures', 'commits', 'alloc_failed', 'load_ms'}


@pytest.fixture(scope='module')
def kb():
    kb = boot()
    hello(kb)
    kb.run_ms(500)       # Home asks for its own background once linked (home-fw); the requests below come after
    return kb


def test_dbg_imaging_get_has_the_contract_shape(kb):
    d = kb.link_get('dbg.imaging')
    assert set(d) == KEYS
    assert d['mode'] in ('none', 'wallpaper', 'artwork')
    assert d['status'] in ('idle', 'pending', 'ready', 'failed')
    assert isinstance(d['on_image'], bool) and isinstance(d['alloc_failed'], bool)


def test_dbg_imaging_set_refuses_what_is_not_a_request(kb):
    for bad, key in (({'mode': 'bogus'}, 'mode'), ({'mode': 7}, 'mode'), ({}, 'mode'),
                     ({'mode': 'artwork', 'sha': 'zz'}, 'sha')):
        with pytest.raises(LinkError) as e:
            kb.link_set('dbg.imaging', bad)
        assert e.value.code == 2 and key in (e.value.msg or ''), (bad, e.value.msg)   # ERR 2 naming the key
    with pytest.raises(LinkError) as e:
        kb.link_set('dbg.imaging', 'none')
    assert e.value.code == 2


def test_dbg_imaging_none_is_nothing_to_draw(kb):
    assert kb.link_set('dbg.imaging', {'mode': 'none'}) == {}
    kb.run_ms(300)
    d = kb.link_get('dbg.imaging')
    assert (d['mode'], d['status'], d['shown'], d['on_image']) == ('none', 'failed', None, False)
    assert_healthy(kb)
