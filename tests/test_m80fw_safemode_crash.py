"""Safe mode with real crashes and hangs (docs/contracts/safemode acceptance): the test profile
(firmware/build.sh test = the hw profile + CONFIG_M80_SAFEMODE_DEBUG) aborts or hangs at a chosen start-up stage on
request (Mass80.inject: armed through RTC memory, so it survives the resets it causes). Panics run the firmware's own
panic handler (faults='firmware'), which restarts the chip; a hang trips the task watchdog (panic profile).

Skipped when firmware/build-test/m80fw.bin is not built -- this image must never be flashed, and its build directory
is not kept around."""
import os, re, sys
import pytest

sys.path.insert(0, os.path.dirname(__file__))
from m80fw_util import ROOT, Mass80, CONTROL, INFO, REBOOT, hello  # noqa: E402
from usb_util import LP_SYS_USB_CTRL, usj_conf0  # noqa: E402
from test_m80fw_safemode import decision, in_safe_mode, touch_ready, START_NORMALLY  # noqa: E402

TEST_FW = os.path.join(ROOT, 'firmware', 'build-test', 'm80fw.bin')
pytestmark = pytest.mark.skipif(not os.path.exists(TEST_FW),
                                reason='firmware/build-test/m80fw.bin not built (firmware/build.sh test)')


def machine():
    return Mass80(TEST_FW, sdcard='', faults='firmware')


def decisions(kb):
    """Every boot's decision so far, in order."""
    from test_m80fw_safemode import BOOT_LINE
    return [m.groups() for m in (re.search(BOOT_LINE, l) for l in kb.lines) if m]


@pytest.mark.parametrize('stage', ['before_display', 'sd_mount', 'after_usb'])
def test_three_crashes_then_safe_mode(stage):
    kb = machine().inject(stage, 'abort', count=3)
    in_safe_mode(kb, '3 failed starts', timeout_ms=30_000)
    assert kb.reset_count == 3 and all(r['kind'] == 'cpu' and r['reason'] == 0x0C for r in kb.resets)
    boots = decisions(kb)
    assert [(b[0], int(b[2]), b[4]) for b in boots] == [
        ('poweron', 0, 'none'), ('panic', 1, 'none'), ('panic', 2, 'none'), ('panic', 3, 'boot_loop')]
    assert sum('abort() was called' in l for l in kb.lines) == 3
    if stage == 'after_usb':
        # the crashed boots had moved the connector to USB_OTG11; a CPU reset keeps that routing (and USB_OTG11
        # running), so the next boot releases the connector before anything else and attaches the USB-Serial-JTAG
        # after a visible disconnect -- and safe mode leaves it there
        assert sum('USB at start-up: link_port' in l for l in kb.lines) == 3
    kb.run_ms(3000)
    assert kb.usb.usj_present and kb.usb.dev is None
    assert kb.m.bus.shadow.get(LP_SYS_USB_CTRL, 0) & 2 == 0 and usj_conf0(kb) & (1 << 14)
    assert kb.reset_count == 3                                                # and stays in safe mode


def test_confirmed_boot_resets_the_count():
    kb = machine().inject('before_display', 'abort', count=2)
    kb.wait_log(r'main_task: Returned from app_main', timeout_ms=30_000)    # boot 3 runs
    hello(kb)
    assert kb.link_request(CONTROL, INFO)['boot_count'] == 3                 # 2 failed + this one, unconfirmed
    kb.wait_log(r'safemode: boot confirmed', timeout_ms=40_000)
    assert kb.link_request(CONTROL, INFO)['boot_count'] == 0
    kb.inject('before_display', 'abort', count=1)                            # one more crash later on ...
    assert kb.link_request(CONTROL, REBOOT, {'mode': 'normal'}) == {}
    kb.wait_log(r'debug hook: abort at stage 1', timeout_ms=5000)
    kb.wait_log(r'main_task: Returned from app_main', timeout_ms=30_000)
    last = decisions(kb)[-1]
    assert (last[0], int(last[2]), last[4]) == ('panic', 1, 'none')          # ... counts from zero again


def test_hung_task_becomes_a_counted_watchdog_reset():
    kb = machine().inject('link_task', 'hang', count=1)
    kb.wait_log(r'debug hook: hang at stage 4', timeout_ms=30_000)
    t = kb.ms
    r = kb.wait_reset(timeout_ms=15_000)
    assert 4500 <= kb.ms - t <= 6500, kb.ms - t                              # the 5 s task watchdog, panicking
    assert r['kind'] == 'cpu'
    assert any('task_wdt: Task watchdog got triggered' in l for l in kb.lines)
    assert any('- m80link' in l for l in kb.lines)
    kb.wait_log(r'main_task: Returned from app_main', timeout_ms=30_000)
    last = decisions(kb)[-1]
    assert (last[0], int(last[2]), last[4]) == ('task_wdt', 1, 'none')       # seen, and counted
    hello(kb)
    info = kb.link_request(CONTROL, INFO)
    assert info['reset_reason'] == 'task_wdt' and info['boot_count'] == 2


def test_hung_ui_task_becomes_a_watchdog_reset():
    kb = machine().inject('ui_task', 'hang', count=1)
    kb.wait_log(r'debug hook: hang at stage 5', timeout_ms=30_000)
    kb.wait_reset(timeout_ms=15_000)
    kb.wait_log(r'main_task: Returned from app_main', timeout_ms=30_000)
    last = decisions(kb)[-1]
    assert (last[0], int(last[2])) == ('task_wdt', 1)


def test_hang_with_interrupts_off_is_caught_too():
    kb = machine().inject('link_task', 'hang_irq_off', count=1)
    kb.wait_log(r'debug hook: hang, interrupts off at stage 4', timeout_ms=30_000)
    kb.wait_reset(timeout_ms=15_000)
    kb.wait_log(r'main_task: Returned from app_main', timeout_ms=30_000)
    last = decisions(kb)[-1]
    assert last[0] in ('int_wdt', 'wdt') and int(last[2]) == 1              # interrupt watchdog (or its reset stage)


def test_start_normally_resumes_and_a_crashing_firmware_returns():
    """"Start normally" resumes with the counter at 1, so crashing boots bring safe mode back."""
    kb = machine().inject('before_display', 'abort', count=6)
    in_safe_mode(kb, '3 failed starts', timeout_ms=30_000)
    kb.wait_log(r'safemode: safe mode screen up')
    touch_ready(kb)
    kb.run_ms(300)
    n = len(decisions(kb))
    kb.tap(*START_NORMALLY)
    kb.wait_log(re.escape('SAFE MODE (3 failed starts)'), timeout_ms=30_000)
    boots = decisions(kb)[n:]
    assert [(b[0], int(b[2]), 'checks skipped' in b[3], b[4]) for b in boots] == [
        ('sw', 0, True, 'none'),        # resumed boot: counter 1 ... crashes
        ('panic', 1, False, 'none'),    # ... 2, crashes
        ('panic', 2, False, 'none'),    # ... 3, crashes
        ('panic', 3, False, 'boot_loop')]
