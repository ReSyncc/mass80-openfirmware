"""Custom firmware (firmware/) boots cleanly in the emulator and runs deterministically."""
import pytest
from m80fw_util import requires_fw, boot, hello, assert_healthy, Mass80, FW, CONTROL, SYSTEM, TIME_SET, STATS

pytestmark = requires_fw

def scripted_run():
    kb = boot()
    kb.run_ms(200)
    hello(kb)
    kb.link_request(CONTROL, TIME_SET, {'unix_ms': 1_794_500_000_000, 'tz_min': -480})
    kb.link_event(SYSTEM, STATS, {'cpu': 500, 'mem_used': 1, 'mem_total': 2})
    kb.swipe(420, 200, 60, 200)
    kb.run_ms(500)
    return kb

def test_boot_log_and_hardware_bring_up():
    kb = boot()
    assert_healthy(kb)
    text = '\n'.join(kb.lines)
    assert 'esp_psram: Found 32MB PSRAM device' in text
    assert 'board.lcd: ST7701 480x480 up (40 vendor init commands)' in text
    assert 'board.sd: SD card mounted' in text
    assert 'm80fw: ready' in text
    p = kb.m.panel
    # vendor init table reached the panel: 40 vendor commands + driver ID read/page/MADCTL/COLMOD + DISPON
    assert len(p.commands) >= 45 and p.display_on
    assert any(d[:1] == b'\xEF' for _, _, d in p.commands)
    kb.run_ms(300)
    assert p.frames > 3
    # backlight on at the default 80 %
    assert kb.m.ledc.duty(0) == round(8191 * 0.8)

def test_deterministic():
    a, b = scripted_run(), scripted_run()
    assert a.m.insn_count == b.m.insn_count
    assert a.lines == b.lines
    assert a.m.panel.frames == b.m.panel.frames
    assert a.image().tobytes() == b.image().tobytes()
