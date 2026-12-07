"""Cross-stack, settings: brightness set through IPC drives the backlight PWM and is validated by the device."""
import pytest
from harness import backlight_duty


def test_brightness_via_ipc_changes_backlight_duty(stack):
    d = stack.m80d
    # the PWM duty is min(user level, power limit) (the firmware's brightness arbiter): in the session's display
    # state the power feature's limit is 100, so the duty is the user's level
    stack.settle_lit()
    level = d.get('brightness')                               # (never talk to m80d while holding the lock)
    with stack.device.locked() as kb: assert kb.m.ledc.duty(0) == backlight_duty(level)
    d.ctl('set', 'brightness', '37')
    with stack.device.locked() as kb: duty = kb.m.ledc.duty(0)
    assert duty == backlight_duty(37)
    assert d.get('brightness') == 37 and d.get('dbg.backlight') == duty
    stack.wait(lambda: d.link()['device']['status']['brightness'] == 37, 'INFO keepalive reports brightness 37')
    with pytest.raises(RuntimeError, match='brightness must be 0..100'):
        d.ctl('set', 'brightness', '101')
    with stack.device.locked() as kb: assert kb.m.ledc.duty(0) == duty
