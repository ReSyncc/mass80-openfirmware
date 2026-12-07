"""Cross-stack, link: handshake and session identity, garbage on the stream, and recovery from an m80d crash, a
firmware restart behind a live transport (boot_id) and a new machine on the same port; and the gaps1 rows the link
status carries (docs/contracts/gaps1 "Cross-stack scenarios"): row 30, `status.service.last_time_sync_ms` (kept across
link loss: test_safemode.py, where the link stays down), and row 3, `status.link.device.page`. Row 3's firmware half
(control GET `ui.page` and the PAGE_SHOWN EVT, gaps1-stats-fw) is not built: today the service's GET is refused and the
page is omitted, which is checked; the page following the keyboard waits for that lane (skipped until the firmware has
the key).

The handshake runs first (it checks generation 1 / boot #1); the recovery scenarios are marked `disruptive` and run
after every other feature's scenarios (ordering: tests/crossstack/conftest.py)."""
import os, random, shutil, signal, sys, time
import pytest
import harness
from harness import FW_CAPS, HOST_NAME, M80d, check_time, config_host_id, now_ms, wait_until
sys.path.insert(0, os.path.join(os.path.dirname(__file__), '..'))
from m80fw_util import FW_VERSION  # noqa: E402  (PROJECT_VER, firmware/CMakeLists.txt)


@pytest.mark.first
def test_handshake_links_both_sides(stack):
    d = stack.m80d
    assert d.ctl('status')['link']['state'] == 'linked'       # the CLI sees the same as the IPC API
    link = d.link()
    assert link['state'] == 'linked' and link['generation'] == 1
    dev = link['device']
    assert (dev['fw'], dev['fw_ver'], dev['proto'], dev['max_frame'], sorted(dev['caps'])) == ('m80fw', FW_VERSION, 1, 4096, sorted(FW_CAPS))
    assert len(dev['device_id']) == 12
    assert dev['boot_id'] & 0xFFFF == 1, 'fresh emulator flash = boot #1'
    st = stack.wait(lambda: d.link()['device'].get('status'), 'INFO status')
    assert st['uptime_ms'] > 0 and st['heap_free'] > 100_000 and st['psram_free'] > 16 << 20
    assert st['sd_total'] == 0, 'the suite runs without an SD image'
    # the device side agrees
    dl = stack.wait(lambda: (lambda v: v if v['linked'] else None)(d.get('dbg.link')), 'device reports linked')
    assert dl['host'] == 'm80d' and dl['boot_id'] == dev['boot_id']
    assert stack.device.uart_lines(f'HELLO from m80d'), stack.diagnostics()
    # session identity: m80d generated a host_id, saved it in its config and sent it with its host name
    hid = config_host_id(stack)
    assert hid, open(stack.m80d.config).read()
    assert d.get('link.host_id') == {'$bytes': hid}
    assert d.get('link.host_name') == HOST_NAME
    # Home's chip: the profile's name, else the HELLO name, in upper case (home-fw)
    names = {HOST_NAME.upper(), str(d.ipc.call('profile.get').get('name', '')).upper()}
    stack.wait(lambda: d.get('dbg.ui')['link'] in names, f"Home's chip shows the computer ({names})")


def test_last_time_sync_is_reported(stack, host_bins):
    """gaps1 row 30: `status.service.last_time_sync_ms` is the service's wall clock when the device last answered a
    TIME_SET: set after the handshake's, later after `m80ctl time-sync`; null in a service that never linked."""
    d = stack.m80d
    t0 = stack.wait(lambda: d.status()['service'].get('last_time_sync_ms'), 'last_time_sync_ms after the handshake')
    assert t0 <= now_ms() and d.link()['device']['linked_at_ms'] - 5000 <= t0, (t0, d.link()['device'])
    before = now_ms()
    r = d.ctl('time-sync')
    t1 = d.status()['service']['last_time_sync_ms']
    assert t1 >= before > t0 - 1 and abs(t1 - r['unix_ms']) < 5000, (t0, before, t1, r)
    # a service that never reached a keyboard (nothing listens on its endpoint) reports null
    lone = M80d(host_bins, harness.short_tempdir('m80xn-'), harness.free_port(), host_name='crossstack-lone')
    try:
        lone.start()
        st = wait_until(lambda: lone.status(), 30, 'the lone service answers status', lone.diagnostics)
        assert st['link']['state'] != 'linked' and st['service']['last_time_sync_ms'] is None, st['service']
    finally:
        lone.stop()
        shutil.rmtree(lone.dir, ignore_errors=True)


def ui_page(d):
    """The firmware's control GET `ui.page` through m80d, or None when the firmware refuses it as an unknown key
    (ERR 4: a firmware without gaps1-stats-fw's key)."""
    try:
        return d.get('ui.page')
    except RuntimeError as e:
        assert "'device_code': 4" in str(e), e
        return None


def test_showing_page_is_omitted_without_the_firmware_key(stack):
    """gaps1 row 3 against a firmware without `ui.page`: m80d's GET after the handshake is refused (ERR 4), so
    `status.link.device.page` is omitted ("omitted while unknown (no answer yet, or a firmware without the key)") and
    stays omitted when the keyboard changes page (no PAGE_SHOWN); the session is unaffected."""
    d = stack.m80d
    if ui_page(d) is not None:
        pytest.skip('this firmware has ui.page: test_showing_page_follows_the_keyboard covers it')
    link = d.link()
    assert link['state'] == 'linked' and 'page' not in link['device'], link
    gen = link['generation']
    d.ctl('set', 'dbg.screen', 'stats')
    stack.wait(lambda: d.get('dbg.screen') == 'stats', 'the stats page shows')
    t0 = stack.device.vclock
    stack.wait(lambda: stack.device.vclock - t0 >= 1.5, '1.5 s (PAGE_SHOWN would come within 200 ms)')
    link = d.link()
    assert 'page' not in link['device'] and (link['state'], link['generation']) == ('linked', gen), link
    d.ctl('set', 'dbg.screen', 'home')
    stack.wait(lambda: d.get('dbg.screen') == 'home', 'Home shows again')


def test_showing_page_follows_the_keyboard(stack):
    """gaps1 row 3 with the firmware half: `dbg.screen stats` -> `status.link.device.page == "stats"` within 1 s, and
    back to `home`. (Waits for gaps1-stats-fw; unverified until that firmware exists. The `link.state` notification
    carrying the page is not checked here: the harness's IPC client skips notifications.)"""
    d = stack.m80d
    if ui_page(d) is None:
        pytest.skip('waits for gaps1-stats-fw: this firmware has no control GET ui.page and no PAGE_SHOWN '
                    '(docs/contracts/gaps1 "Row 3")')
    stack.wait(lambda: d.link()['device'].get('page') == d.get('dbg.screen'), 'page known after the handshake')
    for screen in ('stats', 'home'):
        d.ctl('set', 'dbg.screen', screen)
        stack.wait(lambda: d.link()['device'].get('page') == screen, f'status.link.device.page {screen}', timeout=1)


@pytest.mark.disruptive
def test_garbage_on_tcp_stream_does_not_break_session(stack):
    d = stack.m80d
    gen = d.link()['generation']
    dropped0 = d.get('dbg.link')['dropped']
    level = d.get('brightness')
    rng = random.Random(80)                                    # deterministic junk
    for i in range(6):
        junk = bytes(rng.getrandbits(8) for _ in range(rng.randrange(50, 700)))
        stack.device.inject_to_host(junk + b'\x00')            # device -> host direction of the TCP stream
        stack.device.inject_to_device(junk[::-1] + b'\x00')    # host -> device direction
        if i == 3:                                             # an oversize run and a truncated frame, both ways
            stack.device.inject_to_host(b'\x55' * 6000 + b'\x00\x03\x01\x00')
            stack.device.inject_to_device(b'\x55' * 6000 + b'\x00\x03\x01\x00')
        assert d.get('brightness') == level, 'requests keep working between bursts of garbage'
    stack.wait(lambda: d.get('dbg.link')['dropped'] > dropped0, 'device dropped the garbage')
    time.sleep(4)                                              # at least one keepalive after the last burst
    link = d.link()
    assert link['state'] == 'linked' and link['generation'] == gen, f'session survived: {link}'
    assert d.get('dbg.link')['linked'] is True
    assert d.alive()


@pytest.mark.disruptive
def test_m80d_restart_relinks(stack):
    d = stack.m80d
    hid = config_host_id(stack)
    level = d.get('brightness')
    hellos0 = len(stack.device.uart_lines('HELLO from m80d'))
    times0 = len(stack.device.uart_lines('time set:'))
    d.kill(signal.SIGKILL)                                     # crash: stale socket + lock left behind
    assert not d.alive()
    wait_until(lambda: any('client disconnected' in e for e in stack.device.events), 10, 'bridge sees the drop',
               stack.diagnostics)
    d.start()
    link = d.wait_linked(60, diag=stack.diagnostics)
    assert link['generation'] == 1, 'a new process starts counting again'
    stack.wait(lambda: len(stack.device.uart_lines('HELLO from m80d')) > hellos0, 'new HELLO on the device')
    stack.wait(lambda: len(stack.device.uart_lines('time set:')) > times0, 'TIME_SET re-sent')
    assert config_host_id(stack) == hid, 'host_id is stable across restarts'
    assert d.get('link.host_id') == {'$bytes': hid}
    assert d.get('brightness') == level and d.get('dbg.link')['linked'] is True
    # graceful stop/start too (SIGTERM removes the socket)
    d.stop()
    assert not os.path.exists(d.socket)
    d.start()
    d.wait_linked(60, diag=stack.diagnostics)


@pytest.mark.disruptive
def test_firmware_restart_behind_live_transport_is_detected_by_boot_id(stack):
    """The emulator's TCP bridge survives a guest reboot, so m80d only learns about it from the new boot_id."""
    d = stack.m80d
    before = d.link()
    assert before['device']['boot_id'] & 0xFFFF == 1
    disconnects = sum('client disconnected' in e for e in stack.device.events)
    stack.device.swap_machine(stack.spare[0])                  # device A rebooted -> B (boot #2)
    link = d.wait_linked(60, min_generation=before['generation'] + 1, diag=stack.diagnostics)
    assert link['device']['boot_id'] & 0xFFFF == 2 and link['device']['boot_id'] != before['device']['boot_id']
    assert sum('client disconnected' in e for e in stack.device.events) == disconnects, 'transport was kept'
    assert any('boot_id changed' in l for l in d.log_tail(200)), 'detected by boot_id, not by a reconnect'
    stack.wait(lambda: stack.device.uart_lines('HELLO from m80d'), 'B received HELLO')
    check_time(stack, 'device B')                              # TIME_SET re-sent to the new boot
    assert d.get('dbg.link')['linked'] is True
    stack.wait(lambda: d.get('dbg.stats')['gen'] >= 1, 'stats reach B')


@pytest.mark.disruptive
def test_new_machine_on_same_port_relinks(stack):
    d = stack.m80d
    before = d.link()
    stack.device.replace_with_new_listener(stack.spare[1])     # C: boot #3, new TCP listener on the same port
    link = d.wait_linked(60, min_generation=before['generation'] + 1, diag=stack.diagnostics)
    assert link['device']['boot_id'] & 0xFFFF == 3
    check_time(stack, 'device C')
    assert d.get('dbg.link')['linked'] is True
    assert d.get('link.host_name') == HOST_NAME
