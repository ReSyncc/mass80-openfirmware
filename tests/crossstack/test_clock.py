"""Cross-stack, clock (docs/contracts/clock "Acceptance tests", the cross-stack paragraph): the real m80d (clock-host
in the built `time` feature) and the emulated firmware (clock-fw).

The first scenario uses the session-wide `stack`; the others run on a device of their own (`private_card_stack`, A
and B), because they reboot it, stop m80d and restart the chip.

Time in the emulator: the keyboard's clock runs on the emulator's virtual time (its system timer, and the LP timer that
carries it over a restart, emu/periph/lp_timer.py), m80d's on this computer's wall clock. The pump keeps virtual time
from running ahead of the wall clock, but on a loaded machine it falls behind, and the keyboard then truly runs slow
against the computer. So the drift INFO reports (`skew_ms`, the keyboard's clock minus the time a TIME_SET set) is
compared with what the emulated clock implies -- the earlier TIME_SET's time plus the virtual time between the two
TIME_SETs (both taken from the wire, channel 0 recorded by the WireTap, each stamped with the machine's virtual time
as it reaches the firmware) -- within the contract's +-50 ms; the raw value is printed.

R3 (the re-sync when the computer's zone or wall clock changes) cannot be driven from here: m80d's zone is its TZ,
fixed at start, and its wall clock is this computer's. R1 (the handshake) and R2 (`[time] sync_interval_secs`, at its
minimum of 60 s) are checked."""
import re, time
import pytest

import harness
from harness import expected_clock, m80link
from emu import soc

TIME_SET, INFO = 3, 4                                  # control (channel 0) methods, docs/protocol/chan-0-control.md
FLOOR_MS = 1767225600000                               # 2026-01-01T00:00:00Z (clock README "TIME_SET")


def test_clock_is_known_after_the_handshake(stack):
    """The handshake's TIME_SET makes the device's clock known; Home shows it as 24-hour HH:MM in the host's zone
    (test_time.py checks the POSIX rule and the exact minute)."""
    d = stack.m80d
    t = stack.wait(lambda: (lambda v: v if v['valid'] else None)(d.get('dbg.time')),
                   'dbg.time valid after the handshake TIME_SET')
    def shown():
        s = d.get('dbg.clock')
        return s if re.fullmatch(r'([01]\d|2[0-3]):[0-5]\d', s) else None
    s = stack.wait(shown, "Home's clock shows HH:MM")
    want = expected_clock(d.get('dbg.time')['unix_ms'])
    assert want is None or s == want or s == expected_clock(t['unix_ms']), (s, want)


# ------------------------------------------------------------------------------------------------ the clock stack
class Stamps:
    """Virtual time (machine ns) and wall time of the recorded frames, by tap log index."""
    def __init__(self, cs):
        self.cs, self.v, self.wall = cs, {}, {}

    def __call__(self, d, f):                          # TapLog.on_frame (pump thread, lock held)
        i = len(self.cs.tap.log) - 1
        self.v[i] = self.cs.device.kb.m.time_ns
        self.wall[i] = time.monotonic()


@pytest.fixture(scope='module')
def cks(private_card_stack):
    with private_card_stack(prefix='m80xk-', b_config='[time]\nsync_interval_secs = 60\n') as cs:
        cs.tap.chans.add(0)
        cs.stamps = Stamps(cs)
        cs.tap.on_frame = cs.stamps
        cs.use(cs.a)
        cs.a.ipc.call('power.set_policy', {'policy': harness.SESSION_POLICY})
        cs.a.ipc.call('power.override', {'mode': 'awake'})
        yield cs


def now_ns(cs):
    return cs.device.kb.m.time_ns


def time_sets(cs, mark=0):
    """The TIME_SETs the service sent since mark, once each (a link-level retry is the same request):
    [(log index, unix_ms, virtual ns, wall s)]."""
    return [(e[0], e[6]['unix_ms'], cs.stamps.v[e[0]], cs.stamps.wall[e[0]])
            for e in cs.tap.requests(mark, 0, TIME_SET)]


def infos(cs, mark=0):
    """The device's INFO answers since mark: [(log index, session, clock entry or None)]."""
    return [(e[0], e[7], (e[6] or {}).get('clock')) for e in cs.tap.since(mark, 'd2h', 0, m80link.RSP, INFO)]


def expected_skew(cs):
    """(skew_ms, span_s) INFO should report, by the contract's rule applied to the emulated clock: the last TIME_SET
    that followed at least 60 s of the keyboard keeping time alone since the one before it; None if there is none."""
    ts = time_sets(cs)
    out = None
    for (_, ua, va, _), (_, ub, vb, _) in zip(ts, ts[1:]):
        before = ua + (vb - va) / 1e6                  # the keyboard's clock just before the later TIME_SET
        if ua >= FLOOR_MS and (before - ua) >= 60_000:
            out = (before - ub, int((before - ua) // 1000))
    return out


def clock_info(svc):
    st = svc.link()['device'].get('status') or {}
    return (st.get('extra') or {}).get('clock')


def check_skew(cs, svc, what):
    """INFO's skew_ms / span_s (status) against the emulated clock (module docs)."""
    exp = expected_skew(cs)
    assert exp, f'{what}: no TIME_SET followed 60 s of keeping time alone: {time_sets(cs)}'
    last = time_sets(cs)[-1][1]
    c = cs.wait(lambda: (lambda c: c if c and c['state'] == 'synced' and c['set_ms'] == last
                         and c['span_s'] is not None and abs(c['span_s'] - exp[1]) <= 1 else None)(clock_info(svc)),
                f'{what}: INFO clock synced to the last TIME_SET with span_s {exp[1]}', timeout=30)
    print(f'\n{what}: skew_ms {c["skew_ms"]} (the emulated clock implies {exp[0]:.1f}), span_s {c["span_s"]}, '
          f'emulator max lag {cs.device.lag_max:.2f} s')
    assert abs(c['skew_ms'] - exp[0]) <= 50, (c, exp)       # (span_s within 1: each TIME_SET is applied a few ms
    return c                                                  # after the tap stamps it, around a whole second)


def test_info_clock_is_synced_after_the_handshake(cks):
    """A powered-on keyboard does not know the time: the handshake's INFO says `none` (vector clock_info_rsp_none);
    after the handshake's TIME_SET `status` `link.device.status.extra.clock` is `synced` with `set_ms` the time that
    TIME_SET set, and no drift yet (no TIME_SET has followed time kept alone since the power-on)."""
    cs, a = cks, cks.a
    first = infos(cs)[0]
    assert first[2] == {'state': 'none', 'set_ms': None, 'skew_ms': None, 'span_s': None}, first
    ts = time_sets(cs)
    assert ts and ts[0][0] > first[0], ts                 # the handshake: INFO, then TIME_SET
    c = cs.wait(lambda: (lambda c: c if c and c['state'] == 'synced' else None)(clock_info(a)),
                'INFO clock synced (status, refreshed every 10 s)', timeout=30)
    assert (c['set_ms'], c['skew_ms'], c['span_s']) == (time_sets(cs)[-1][1], None, None), c


def test_skew_and_span_after_a_reboot(cks):
    """`m80ctl reboot` at least 60 s after the handshake's TIME_SET: the new boot's handshake INFO says `kept` with the
    earlier `set_ms` (the time crossed the restart), and after its TIME_SET INFO reports `skew_ms` within +-50 of what
    the emulated clock implies and `span_s` the time since that TIME_SET."""
    cs, a = cks, cks.a
    t_last = time_sets(cs)[-1][2]
    cs.wait(lambda: now_ns(cs) - t_last >= 61e9, '61 s of the keyboard keeping time alone', timeout=65)
    mark = cs.tap.mark()
    boot0 = a.link()['device']['boot_id']
    a.ctl('reboot')
    cs.wait(lambda: (lambda l: l['state'] == 'linked' and l['device']['boot_id'] != boot0)(a.link()),
            'linked to the restarted keyboard', timeout=60)
    kept = [i for i in infos(cs, mark) if i[2] and i[2]['state'] == 'kept']
    assert kept, infos(cs, mark)
    before = [t for t in time_sets(cs) if t[0] < kept[0][0]][-1]
    assert kept[0][2]['set_ms'] == before[1], (kept[0], before)
    check_skew(cs, a, 'after the reboot')


def test_time_kept_over_a_restart_without_the_computer(cks):
    """m80d stopped for 2 min of virtual time, the keyboard restarted meanwhile (a CPU reset, as esp_restart does):
    its boot restores the time (`clock: kept`), Home shows it at once -- read straight from the emulated link before
    m80d returns -- and when m80d returns, its handshake INFO says `kept` and its TIME_SET finds the keyboard's clock
    within +-50 ms of what the emulated clock implies (the restore's own error included)."""
    cs, a = cks, cks.a
    a.stop()
    t0 = now_ns(cs)
    cs.wait(lambda: now_ns(cs) - t0 >= 120e9, '2 min of virtual time without the computer', timeout=125)
    with cs.device.locked() as kb:
        n = len(kb.lines)
        soc.chip_reset(kb.m, 'cpu', soc.RST_CPU_SW, 'cross-stack: the keyboard restarts with no computer')
    line = cs.wait(lambda: next((l for l in cs.device.uart_lines()[n:] if 'clock: ' in l and 'kept' in l), None),
                   'the restore line at start-up', timeout=30)
    assert 'clock: kept' in line, line
    cs.wait(lambda: any('UI ready' in l for l in cs.device.uart_lines()[n:]), 'the UI up', timeout=30)
    t = time_sets(cs)[-1]
    with cs.device.locked() as kb:
        screen, shown, keep = kb.link_get('dbg.screen'), kb.link_get('dbg.clock'), kb.link_get('dbg.clock_keep')
        now_ms = t[1] + (kb.m.time_ns - t[2]) / 1e6        # the emulated clock now
    assert (screen, keep['state'], keep['why']) == ('home', 'kept', 'kept'), (screen, keep)
    assert shown in {expected_clock(now_ms - 2000), expected_clock(now_ms + 2000)}, (shown, now_ms)
    print(f'\nHome before m80d returns: {shown} (restore gap {keep["gap_ms"]} ms)')
    mark = cs.tap.mark()
    cs.use(a)
    hs = [i for i in infos(cs, mark) if i[2]]
    assert hs and hs[0][2]['state'] == 'kept' and hs[0][2]['set_ms'] == t[1], hs
    check_skew(cs, a, 'after 2 min alone and a restart')


def _row_center(svc, row):
    r = svc.get('dbg.settings_ui')['rows'][row]
    return 240, r['y'] + r['h'] // 2


def _tap(cs, xy):
    with cs.device.locked() as kb:
        kb.tap(*xy)


H24 = r'([01]\d|2[0-3]):[0-5]\d'                          # clock_hm_row: "09:41", or "9:41 AM" in 12-hour form
H12 = r'([1-9]|1[0-2]):[0-5]\d (AM|PM)'


def _kb_rows(svc):
    return svc.get('dbg.settings_ui')['rows']


def test_twelve_hour_time(cks):
    """`clock.h12` is keyboard-wide (the keyboard owns it). On the Keyboard sub-page: `m80ctl set clock.h12 true` ->
    its Time row in the 12-hour form (`9:41 AM`) and the "24-hour time" switch off, `false` -> back; then the switch
    toggled on the keyboard -> reported (CHANGED clock.h12 true) and acknowledged ok by m80d's time feature (R4), the
    keyboard keeps the value. Back to 24-hour afterwards. (Home's 12-hour form: test_home_shows_twelve_hour_time.)"""
    cs, a = cks, cks.a
    a.ipc.call('power.override', {'mode': 'awake'})
    try:
        assert 'clock.h12' in a.ipc.call('settings_device.get')['keys']      # the time feature's acknowledger
        a.ipc.call('settings.set', {'key': 'dbg.screen', 'value': 'settings'})
        cs.wait(lambda: a.get('dbg.screen') == 'settings', 'the Settings page')
        cs.wait(lambda: 'keyboard' in _kb_rows(a), 'the Keyboard row')
        _tap(cs, _row_center(a, 'keyboard'))
        cs.wait(lambda: a.get('dbg.settings')['open'] == 'keyboard', 'the Keyboard sub-page')
        cs.wait(lambda: _kb_rows(a).get('clock_h12', {}).get('level') == 1, '24-hour on')
        assert re.match(H24 + ' ', _kb_rows(a)['clock_time']['value']), _kb_rows(a)['clock_time']

        a.ctl('set', 'clock.h12', 'true')                                     # from the computer
        assert a.get('clock.h12') is True and a.get('dbg.clock_keep')['h12'] is True
        cs.wait(lambda: (lambda r: r['clock_h12']['level'] == 0 and re.match(H12 + ' ', r['clock_time']['value']))(
            _kb_rows(a)), 'the Time row in 12-hour form, the switch off')
        a.ctl('set', 'clock.h12', 'false')
        cs.wait(lambda: (lambda r: r['clock_h12']['level'] == 1 and re.match(H24 + ' ', r['clock_time']['value']))(
            _kb_rows(a)), 'the Time row in 24-hour form, the switch on')

        n = len(a.ipc.call('settings_device.get')['recent'])                # from the keyboard
        _tap(cs, _row_center(a, 'clock_h12'))
        r = cs.wait(lambda: (lambda r: r[0] if len(r) > n and r[0]['key'] == 'clock.h12' else None)(
            a.ipc.call('settings_device.get')['recent']), 'm80d answered the clock.h12 report')
        assert (r['value'], r['outcome'], r['reason']) == (True, 'ok', None), r
        s = a.get('dbg.settings')
        assert (s['pending'], s['toast']) == ([], None), s
        assert a.get('clock.h12') is True and _kb_rows(a)['clock_h12']['level'] == 0
        assert re.match(H12 + ' ', _kb_rows(a)['clock_time']['value']), _kb_rows(a)['clock_time']
    finally:
        a.ipc.call('settings.set', {'key': 'dbg.settings', 'value': {'close': True}})
        a.ctl('set', 'clock.h12', 'false')
        a.ipc.call('settings.set', {'key': 'dbg.screen', 'value': 'home'})
    assert a.get('clock.h12') is False


def _home_clock(unix_ms, h12):
    """Home's time for unix_ms in the host's zone: `09:41`, or `9:41` in the 12-hour form (no AM or PM: the clock glyph
    set has digits, the colon and the hyphen only; docs/contracts/home "Clock")."""
    import datetime
    from zoneinfo import ZoneInfo
    t = datetime.datetime.fromtimestamp(unix_ms / 1000, ZoneInfo(harness.HOST_TZ_IANA))
    return f'{(t.hour % 12) or 12}:{t.minute:02d}' if h12 else t.strftime('%H:%M')


def test_home_shows_twelve_hour_time(cks):
    """Home formats with clock_format_hm(..., clock_h12()) (clock README "Home and the ambient clock", R-H1, home-fw):
    `m80ctl set clock.h12 true` -> Home's clock (dbg.clock) in the 12-hour form and dbg.home `h12` true; `false` ->
    24-hour again. (Between 10:00 and 12:59 in the host's zone both forms read alike; dbg.home `h12` still tells.)"""
    cs, a = cks, cks.a
    cs.use(a)
    a.ipc.call('settings.set', {'key': 'dbg.screen', 'value': 'home'})
    cs.wait(lambda: a.get('dbg.screen') == 'home', 'Home shows')

    def shows(h12):
        seen = []
        def ok():                                 # (a minute may roll over between the two reads)
            want = _home_clock(a.get('dbg.time')['unix_ms'], h12)
            got = a.get('dbg.clock')
            seen.append((got, want))
            return got == want and a.get('dbg.home')['h12'] is h12
        harness.wait_until(ok, 30, f'Home in the {"12" if h12 else "24"}-hour form',
                           lambda: f'(shown, expected) {seen[-3:]}\n' + cs.diagnostics())
    shows(False)
    a.ctl('set', 'clock.h12', 'true')
    try:
        shows(True)
    finally:
        a.ctl('set', 'clock.h12', 'false')
    shows(False)


def test_periodic_resync(cks):
    """R1 and R2: B (`[time] sync_interval_secs = 60`, its minimum) sends TIME_SET at its handshake and then every
    60 s while linked (this computer's wall clock; the INFO it then reports is synced to that time)."""
    cs, b = cks, cks.b
    mark = cs.tap.mark()
    cs.use(b)
    first = cs.wait(lambda: time_sets(cs, mark), "B's handshake TIME_SET")[0]
    second = harness.wait_until(lambda: (lambda t: t[1] if len(t) > 1 else None)(time_sets(cs, mark)), 120,
                                "B's periodic TIME_SET", cs.diagnostics)
    dt = second[3] - first[3]
    print(f'\nperiodic TIME_SET after {dt:.1f} s (wall)')
    assert 55 <= dt <= 75, dt
    cs.wait(lambda: (lambda c: c and c['state'] == 'synced' and c['set_ms'] >= second[1])(clock_info(b)),
            'INFO clock after the periodic TIME_SET', timeout=30)


@pytest.mark.skip(reason="R3 cannot be driven from the harness: m80d's zone is its TZ (fixed when the process starts) "
                         "and its wall clock is this computer's; the zone/jump decision is checked by the service tests "
                         "(docs/contracts/clock/fixtures/resync_cases.json)")
def test_resync_on_a_zone_change_or_a_clock_jump(cks):
    pass
