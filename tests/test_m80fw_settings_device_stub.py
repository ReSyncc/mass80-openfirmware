"""settings_device on the custom firmware in the emulator: dbg.settings as the contract specifies it
(docs/contracts/settings-device/README.md "Seams", "dbg.settings"). Written against the maintainer's wave-2 stub
for the consumer lanes; every check holds for the finished feature. The feature itself: test_m80fw_settings_device.py
(the page, Brightness, About, Restart, reporting) and test_m80fw_settings_device_rows.py (contributed rows and keys,
test build)."""
import pytest
from m80fw_util import requires_fw, boot, hello, assert_healthy, LinkError

pytestmark = requires_fw


@pytest.fixture(scope='module')
def kb():
    kb = boot()
    hello(kb)
    return kb


def test_dbg_settings_get_has_the_contract_shape(kb):
    s = kb.link_get('dbg.settings')
    assert {'rows', 'open', 'attached', 'pending', 'sent', 'toast'} <= set(s)
    assert isinstance(s['rows'], list) and all(isinstance(r, str) for r in s['rows'])
    assert len(set(s['rows'])) == len(s['rows'])
    assert s['open'] is None
    assert isinstance(s['attached'], bool)
    assert s['pending'] == [] and s['sent'] == 0     # nothing was changed on the keyboard
    assert s['toast'] is None


def test_dbg_settings_set_unknown_row_and_close(kb):
    for unknown in ('no_such_row', 'x' * 100):
        with pytest.raises(LinkError) as e:
            kb.link_set('dbg.settings', {'open': unknown})
        assert e.value.code == 4
    with pytest.raises(LinkError) as e:
        kb.link_set('dbg.settings', {'open': 7})
    assert e.value.code == 2
    assert kb.link_set('dbg.settings', {'close': True}) == {}   # nothing open: still fine
    assert kb.link_get('dbg.settings')['open'] is None
    assert_healthy(kb)
