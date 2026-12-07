"""The clock across crashes and the test hooks of dbg.clock_keep (docs/contracts/clock/README.md "Acceptance tests",
emulator): a panic (an abort), a hung task (the task watchdog) and interrupts off too long (the interrupt watchdog,
through to the core reset the emulator produces) each keep the time; dbg.clock_keep {"reset": "cpu" | "core" | "rtc"}
restarts the chip the three ways hardware check H-2 uses, and each keeps it too (with the LP timer kept on an RTC
reset, as the emulator's board switch says by default).

The test profile (firmware/build.sh test: the hw profile + CONFIG_M80_SAFEMODE_DEBUG) arms its crash and hang hooks
through RTC memory (Mass80.inject); the link task's hook fires at its next tick, so the crash comes while the clock
runs and anchors. Skipped when
firmware/build-test/m80fw.bin is not built -- this image must never be flashed."""
import os
import pytest
from m80fw_util import ROOT, Mass80, CONTROL, INFO, LinkError, assert_healthy
from test_m80fw_clock import time_set, keep, check_kept, newest, settle

TEST_FW = os.path.join(ROOT, 'firmware', 'build-test', 'm80fw.bin')
pytestmark = pytest.mark.skipif(not os.path.exists(TEST_FW),
                                reason='firmware/build-test/m80fw.bin not built (firmware/build.sh test)')


def machine():
    kb = Mass80(TEST_FW, sdcard='', faults='firmware').boot()
    kb.wait_log(r'safemode: boot confirmed', timeout_ms=40_000)          # a confirmed boot: no failed starts yet
    return kb


@pytest.mark.parametrize('action,reason', [('abort', 'panic'), ('hang', 'task_wdt'), ('hang_irq_off', None)])
def test_crash_keeps_the_time(action, reason):
    kb = machine()
    clock = time_set(kb)
    kb.run_ms(1500)
    assert newest(kb) is not None
    n = kb.reset_count
    kb.inject('link_task', action, count=1)                               # the link task's next tick, while running
    r = kb.wait_reset(timeout_ms=30_000, since=n)
    assert any(f'debug hook: {action.split("_")[0]}' in l for l in kb.lines)
    kb.wait_log(r'main_task: Returned from app_main', timeout_ms=60_000)
    got = kb.link_request(CONTROL, INFO)['reset_reason']
    if reason:
        assert got == reason and r['kind'] == 'cpu' and r['reason'] == 0x0C, (r, got)
    else:                                                                  # the interrupt watchdog's reset, whichever
        assert r['reason'] in (0x07, 0x09, 0x0C) and got in ('int_wdt', 'wdt', 'panic'), (r, got)
    check_kept(kb, clock, got)
    assert_healthy_after_crash(kb)


def assert_healthy_after_crash(kb):
    assert kb.m.stop_reason is None
    assert not any('SAFE MODE (' in l for l in kb.lines)


def test_dbg_reset_hooks_keep_the_time():
    kb = machine()
    clock = time_set(kb)
    kb.run_ms(1500)
    for kind, cause, reason in (('cpu', 0x0C, 'sw'), ('core', 0x03, 'sw'), ('rtc', 0x10, 'wdt')):
        n = kb.reset_count
        t = kb.ms
        assert kb.link_set('dbg.clock_keep', {'reset': kind}) == {}
        r = kb.wait_reset(timeout_ms=3000, since=n)
        assert r['reason'] == cause and 200 <= kb.ms - t <= 600, (kind, r, kb.ms - t)
        assert any(f'dbg reset: {kind}' in l for l in kb.lines)
        kb.wait_log(r'main_task: Returned from app_main', timeout_ms=60_000)
        check_kept(kb, clock, reason)
        if kind != 'cpu':
            settle(kb)                                                     # unannounced: a failed start until confirmed
    for bad in ('reboot', 7):
        with pytest.raises(LinkError) as e:
            kb.link_set('dbg.clock_keep', {'reset': bad})
        assert (e.value.code, e.value.msg) == (2, 'reset')
    assert keep(kb)['state'] == 'kept'
    assert not any('SAFE MODE (' in l for l in kb.lines)
    assert_healthy(kb)
