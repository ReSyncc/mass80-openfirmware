"""Cross-stack, time: TIME_SET with the host's POSIX TZ rule reaches the device clock and the rendered clock."""
from harness import HOST_TZ, check_time, now_ms


def test_time_set_from_host_with_posix_rule(stack):
    check_time(stack, 'device A')
    assert any(f'TZ={HOST_TZ}' in l for l in stack.device.uart_lines('time set:'))
    # an explicit sync through IPC works too and reports what was sent
    r = stack.m80d.ctl('time-sync')
    assert r['tz'] == HOST_TZ and abs(r['unix_ms'] - now_ms()) < 5000
    assert r['tz_min'] in (60, 120)
