"""@name@ (channel @chan@) on the custom firmware in the emulator: the real m80fw binary, driven over the emulated
host link (tests/m80fw_util.py). Scaffolded; add the contract's firmware acceptance tests here (or in more
tests/test_m80fw_@name@_*.py files)."""
import pytest
from m80fw_util import requires_fw, boot, hello, assert_healthy, LinkError

pytestmark = requires_fw
CHAN = @chan@
UNUSED_METHOD = 0x7FFF   # no contract defines it: stays "unknown method" whatever the channel implements


@pytest.fixture(scope='module')
def kb():
    kb = boot()
    hello(kb)
    return kb


def test_@name@_channel_attached(kb):
    line = next(l for l in kb.lines if 'channels registered:' in l)
    assert '@name@' in line
    with pytest.raises(LinkError) as e:
        kb.link_request(CHAN, UNUSED_METHOD)
    assert (e.value.code, e.value.msg) == (1, 'unknown method')   # an unregistered channel says 'unknown channel'
    assert_healthy(kb)
