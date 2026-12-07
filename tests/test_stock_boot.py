"""End-to-end checks that the *stock* firmware boots and renders inside the emulator."""
import os, sys, pytest
sys.path.insert(0, os.path.join(os.path.dirname(__file__), '..'))
from emu.harness import Mass80
from emu import soc

pytestmark = pytest.mark.skipif(not os.path.exists(soc.DEFAULT_FW), reason='stock firmware image not present')

@pytest.fixture(scope='module')
def kb():
    return Mass80().boot()

def test_boot_reaches_app_main_return(kb):
    text = '\n'.join(kb.lines)
    assert 'Project name:     smartKeyboard' in text
    assert 'esp_psram: Found 32MB PSRAM device' in text
    assert 'LCD initialization completed' in text
    assert 'Touch FT5x06 initialized' in text
    assert 'Guru Meditation' not in text

def test_panel_received_vendor_init_and_frames(kb):
    p = kb.m.panel
    assert p.display_on and p.frames > 5
    assert len(p.commands) >= 40           # vendor ST7701 init table
    img = kb.image()
    assert img.size == (480, 480)
    assert len(set(img.getdata())) > 2     # something was actually drawn

def test_touch_is_polled_over_i2c(kb):
    before = len(kb.m.i2c[0].log) + len(kb.m.i2c[1].log)
    kb.tap(240, 240)
    assert len(kb.m.i2c[0].log) + len(kb.m.i2c[1].log) > before

def test_deterministic_boot():
    a = Mass80().wait_log(r'Calling app_main')
    b = Mass80().wait_log(r'Calling app_main')
    assert a.m.insn_count == b.m.insn_count and a.lines == b.lines
