"""Cross-stack, safe mode (docs/contracts/safemode): INFO's boot_count / reset_reason surfaced by m80d, and a REBOOT
sent through m80ctl -> IPC (`devices.reboot`) -> m80d -> link: the emulated chip really restarts behind the live
TCP transport (an in-place chip reset since the emulator models resets), comes back with a new boot_id, and m80d
re-handshakes. Then REBOOT safe: the device sits in safe mode (no link) until it is power-cycled.

The REBOOT scenarios restart the device, so they are `disruptive` (run last, after test_link.py's)."""
import time
import pytest
from harness import check_time, wait_until


def test_info_reports_boot_count_and_reset_reason(stack):
    d = stack.m80d
    st = stack.wait(lambda: d.link()['device'].get('status'), 'INFO status')
    assert st['reset_reason'] == 'poweron'                          # device A: a fresh power-up
    assert st['boot_count'] in (0, 1)                               # 1 until confirmed after 30 s of running
    stack.wait(lambda: d.link()['device']['status']['boot_count'] == 0, 'boot confirmed (boot_count 0)', timeout=90)
    assert d.get('dbg.safemode')['confirmed'] is True


@pytest.mark.disruptive
def test_reboot_through_m80ctl_restarts_the_firmware_and_relinks(stack):
    d = stack.m80d
    before = d.link()
    resets0 = stack.device.kb.reset_count
    disconnects = sum('client disconnected' in e for e in stack.device.events)
    hellos0 = len(stack.device.uart_lines('HELLO from m80d'))
    d.ctl('reboot')                                                 # m80ctl -> devices.reboot -> control.REBOOT
    d.wait_linked(60, min_generation=before['generation'] + 1, diag=stack.diagnostics)
    # m80d repeats the handshake 500 ms (wall) after the REBOOT ack; the firmware resets 200 ms (virtual) after it.
    # An emulator running below ~0.4x real time (a loaded machine) lets that HELLO reach the old boot, and m80d then
    # finds the new boot_id at its next keepalive and handshakes again, on the same transport: wait for that session.
    link = stack.wait(lambda: (lambda l: l if l['state'] == 'linked' and l['device']['boot_id'] != before['device'][
        'boot_id'] else None)(d.link()), 'linked to the new boot', timeout=60)
    with stack.device.locked() as kb:
        assert kb.reset_count == resets0 + 1 and kb.resets[-1]['kind'] == 'cpu', kb.resets
    assert link['device']['boot_id'] != before['device']['boot_id']
    assert link['device']['boot_id'] & 0xFFFF == (before['device']['boot_id'] & 0xFFFF) + 1   # NVS kept, boot #n+1
    assert sum('client disconnected' in e for e in stack.device.events) == disconnects, 'transport was kept'
    stack.wait(lambda: len(stack.device.uart_lines('HELLO from m80d')) > hellos0, 'new HELLO on the device')
    # device C came from a power-up; the INFO of the restarted boot says software reset, unconfirmed
    st = stack.wait(lambda: (lambda s: s if s and s.get('reset_reason') == 'sw' else None)(
        d.link()['device'].get('status')), 'INFO of the new boot (reset_reason sw)')
    assert st['uptime_ms'] < 60_000 and st['boot_count'] in (0, 1)
    check_time(stack, 'device after REBOOT')                        # TIME_SET re-sent to the new boot
    stack.hold_session_power_state()                                # the session's display state again


@pytest.mark.disruptive
def test_reboot_safe_leaves_the_link_down_until_power_cycle(stack):
    d = stack.m80d
    before = d.link()
    synced = d.status()['service']['last_time_sync_ms']
    n = len(stack.device.uart_lines())
    d.ctl('reboot', '--mode', 'safe')
    wait_until(lambda: any('SAFE MODE (requested)' in l for l in stack.device.uart_lines()[n:]), 30,
               'device in safe mode', stack.diagnostics)
    wait_until(lambda: d.link()['state'] != 'linked', 60, 'm80d notices the device is gone', stack.diagnostics)
    # gaps1 row 30: the last clock sync is kept across link loss (not cleared while unlinked). It may be later than
    # `synced`: m80d's handshake after the REBOOT ack can still reach the old boot on a slow emulator (the restart
    # scenario above).
    kept = d.status()['service']['last_time_sync_ms']
    assert synced is not None and kept is not None and kept >= synced, (synced, kept)
    t0 = time.monotonic()
    wait_until(lambda: time.monotonic() - t0 >= 2, 5, '2 s unlinked')
    assert d.link()['state'] != 'linked' and d.status()['service']['last_time_sync_ms'] == kept
    with stack.device.locked() as kb:
        assert not any('m80link: transport' in l for l in kb.lines[n:]), 'safe mode opened the link'
        kb.power_cycle()                                            # the user unplugs and replugs the keyboard
    link = d.wait_linked(90, min_generation=before['generation'] + 1, diag=stack.diagnostics)
    st = stack.wait(lambda: (lambda s: s if s and s.get('reset_reason') == 'poweron' else None)(
        d.link()['device'].get('status')), 'INFO after the power cycle (reset_reason poweron)')
    assert st['uptime_ms'] < 60_000 and link['device']['boot_id'] != before['device']['boot_id']
    check_time(stack, 'device after power cycle')
    stack.hold_session_power_state()
