"""power (channel 6) on the custom firmware in the emulator, virtual time: the device display power state machine
(docs/contracts/power/README.md "State table", docs/DESIGN-sleep.md) observed on the hardware models -- backlight
duty (m.ledc), the panel's DCS commands (display off 0x28 / sleep in 0x10 / sleep out 0x11 / display on 0x29), frame
output (m.dma2d.copies: every LVGL flush into the frame buffer goes through the 2D-DMA) -- and on the link (DISPLAY
events, HISTORY). The protection layers (pixel shift, watchdog, refresh pass, ambient) are in
test_m80fw_power_protect.py. Payloads come from docs/contracts/power/fixtures/.

"Panel sleep" is the board's display-off path (docs/contracts/hw-align B5): by default the backlight at duty 0 and
nothing else -- the panel is never sent DCS display off / sleep in, as the vendor firmware never does; the DCS path
sits behind SET dbg.panel_sleep {"on": true} (tests/test_m80fw_hwalign.py, and test_m80fw_power_protect.py's
refresh-pass ordering test)."""
import json, os
import pytest
from m80fw_util import ROOT, requires_fw, boot, hello, assert_healthy, LinkError, m80link, CONTROL, PING

pytestmark = requires_fw

CHAN = 6
USER_STATE, POLICY_SET, POLICY_GET, DISPLAY, OVERRIDE, HISTORY = 1, 2, 3, 4, 5, 6
SLPIN, SLPOUT, DISPOFF, DISPON = 0x10, 0x11, 0x28, 0x29
FIX = os.path.join(ROOT, 'docs', 'contracts', 'power', 'fixtures')
UNUSED_METHOD = 0x7FFF
# the navigation (components/ui/ui_nav.c): a tap here on Home is a tap on the page indicator's band (16, 424, 448 x 56),
# which opens the navigation strip; once open, the same point is the strip's Stats target (128, 400, 112 x 64)
DOCK_STATS = (186, 480 - 8 - 26)
MIDDLE = (240, 200)


# ------------------------------------------------------------------------------------------------- helpers
def fixture(name):
    with open(os.path.join(FIX, name + '.json')) as f:
        return json.load(f)


def duty(pct):
    """LEDC duty for a backlight percentage (13-bit, as components/board/board_backlight.c rounds)."""
    return (8191 * pct + 50) // 100


def send(kb, fx):
    """Send a fixture frame ({"chan", "kind", "method", "payload"}): an EVT, or a REQ whose reply is returned."""
    if fx['kind'] == m80link.EVT:
        kb.link_event(fx['chan'], fx['method'], fx['payload'])
        return None
    return kb.link_request(fx['chan'], fx['method'], fx['payload'])


def user(kb, state, idle_s=0):
    kb.link_event(CHAN, USER_STATE, {'state': state, 'idle_s': idle_s})


def policy(kb, **kw):
    return kb.link_request(CHAN, POLICY_SET, kw)


def dbg(kb):
    return kb.link_get('dbg.power')


def events(kb):
    """Every DISPLAY EVT received so far (kept on kb.power_events, in arrival order, with the virtual ms)."""
    if not hasattr(kb, 'power_events'):
        kb.power_events = []
    kb.link_poll()
    keep = []
    for f in kb.link_rx:
        if f['chan'] == CHAN and f['kind'] == m80link.EVT and f['method'] == DISPLAY:
            kb.power_events.append(dict(f['payload'], at_ms=kb.ms))
        else:
            keep.append(f)
    kb.link_rx[:] = keep
    return kb.power_events


def keep_link(kb, every_ms=5000):
    """A PING when every_ms passed since the last one: the computer keeps its link up (appstate_linked: a frame within
    15 s) without a word on the user, so the policy's timers apply, not those without a computer
    (docs/contracts/clock/ "Screen off without a computer"). A PING is contact, never activity."""
    if kb.ms - getattr(kb, 'last_ping_ms', 0) >= every_ms:
        kb.last_ping_ms = kb.ms
        assert kb.link_request(CONTROL, PING, b'k') == b'k'


def wait_display(kb, state, why=None, timeout_ms=5000, step_ms=50, alive=False):
    """The next DISPLAY EVT with this state (and why) not consumed yet -- possibly one that already arrived while
    a request or a tap ran the machine -- running up to timeout_ms for it. Consumes it and everything before.
    alive: the computer keeps the link up meanwhile (keep_link)."""
    end = kb.ms + timeout_ms
    while True:
        evs = events(kb)
        for i in range(getattr(kb, 'power_cursor', 0), len(evs)):
            e = evs[i]
            if e['state'] == state and (why is None or e['why'] == why):
                kb.power_cursor = i + 1
                return e
        if kb.ms >= end:
            raise AssertionError(f'no DISPLAY {state}/{why} within {timeout_ms} ms; '
                                 f'got {evs[getattr(kb, "power_cursor", 0):]}')
        if alive:
            keep_link(kb)
        kb.run_ms(step_ms)


def no_display(kb, ms, step_ms=500, alive=False):
    """Run ms and assert no DISPLAY EVT arrived that was not consumed yet (alive: keep_link meanwhile)."""
    end = kb.ms + ms
    while kb.ms < end:
        if alive:
            keep_link(kb)
        kb.run_ms(min(step_ms, end - kb.ms))
    assert events(kb)[getattr(kb, 'power_cursor', 0):] == []


def dcs_since(kb, t_ms, cmds=(SLPIN, SLPOUT, DISPOFF, DISPON)):
    """[(virtual ms, DCS command)] the panel received since t_ms (only the power commands)."""
    return [(ms, d[0]) for ms, dt, d in kb.m.panel.commands if ms >= t_ms and d and d[0] in cmds]


def settle_on(kb):
    """Wake sequence + 250 ms ramp done."""
    kb.run_ms(800)


def settle_off(kb):
    """Backlight off, 1.5 s refresh pass, display off + sleep in, rendering paused."""
    kb.run_ms(2600)


def start_up_activity_ms(kb):
    """The device ms of the last activity while nothing else has happened since start-up: the end of start-up (the
    power timers run from there, not from power's boot hook: components/power/power.c), as dbg.power now_ms - idle_ms."""
    p = dbg(kb)
    return p['now_ms'] - p['idle_ms']


def fresh(**policy_kw):
    kb = boot()
    hello(kb)
    kb.run_ms(200)       # the feature applies a HELLO on its next 100 ms tick: let it, before a test speaks for the host
    if policy_kw:
        assert policy(kb, **policy_kw) == {}
    kb.power_cursor = len(events(kb))
    return kb


# ------------------------------------------------------------------------------------------------- tests
@pytest.fixture(scope='module')
def kb():
    return fresh()


def test_boot_is_on(kb):
    """Boot = ON: backlight at the user's brightness, panel on, "boot" first in the history, capability advertised."""
    assert_healthy(kb)
    line = next(l for l in kb.lines if 'channels registered:' in l)
    assert 'power' in line
    assert 'power' in hello(kb)['caps']
    d = dbg(kb)
    assert (d['state'], d['why'], d['panel_awake'], d['paused']) == ('on', 'boot', True, False)
    assert kb.m.ledc.duty(0) == duty(80) and kb.m.panel.display_on
    h = kb.link_request(CHAN, HISTORY)['events']
    assert h[-1]['state'] == 'on' and h[-1]['why'] == 'boot' and h[-1]['t_ms'] < 5000
    with pytest.raises(LinkError) as e:
        kb.link_request(CHAN, UNUSED_METHOD)
    assert (e.value.code, e.value.msg) == (1, 'unknown method')


def policy_now(kb):
    """POLICY_GET without the user's level (gaps1 "Row 6" added `brightness` to the answer; test_m80fw_power_gaps1.py)."""
    p = kb.link_request(CHAN, POLICY_GET)
    assert p.pop('brightness') == kb.link_get('brightness')
    return p


def test_policy_defaults_and_fixture(kb):
    """POLICY_GET returns the contract defaults (fixtures/policy_default.json) -- and, since docs/contracts/gaps1/
    "Row 6", the user's level `brightness` (80 by default); POLICY_SET of them is a no-op."""
    fx = fixture('policy_default')
    assert kb.link_request(CHAN, POLICY_GET) == dict(fx['payload'], brightness=80)
    assert send(kb, fx) == {}
    f = kb.link_call(CHAN, POLICY_GET)
    assert f['raw'].hex() == m80link.vector('gaps1_power_policy_get_brightness_rsp')['payload_hex']   # canonical


@pytest.mark.parametrize('key,value', [('dim_after_s', 4), ('off_after_s', 86401), ('dim_level', 0),
                                       ('on_lock', 'sleep'), ('wake_on_touch', 1), ('touch_awake_s', 3601),
                                       ('always_on_clock', 'yes'), ('pixel_shift', None), ('static_limit_s', 59)])
def test_policy_bad_value_names_the_key(kb, key, value):
    with pytest.raises(LinkError) as e:
        policy(kb, **{key: value})
    assert (e.value.code, e.value.msg) == (2, key)
    assert policy_now(kb) == fixture('policy_default')['payload']


def test_policy_err_payload_matches_vector(kb):
    with pytest.raises(LinkError) as e:
        policy(kb, dim_after_s=1)
    assert e.value.frame['raw'].hex() == m80link.vector('power_policy_set_err')['payload_hex']


def test_history_newest_first(kb):
    """HISTORY: the transitions with their reasons, newest first, at most 32."""
    user(kb, 'display_off')
    wait_display(kb, 'off', 'host_display_off', timeout_ms=500)
    user(kb, 'active')
    wait_display(kb, 'on', 'host_active', timeout_ms=500)
    h = kb.link_request(CHAN, HISTORY)['events']
    assert [(e['state'], e['why']) for e in h[:2]] == [('on', 'host_active'), ('off', 'host_display_off')]
    assert h[-1]['why'] == 'boot'
    assert [e['t_ms'] for e in h] == sorted((e['t_ms'] for e in h), reverse=True)
    for _ in range(20):
        user(kb, 'display_off')
        user(kb, 'active')
        kb.run_ms(50)
    h = kb.link_request(CHAN, HISTORY)['events']
    assert len(h) == 32 and h[0]['state'] == 'on'
    kb.run_ms(3000)
    assert_healthy(kb)


def test_local_timers_dim_then_off_and_rendering_pauses():
    """ON -> DIM after dim_after_s -> OFF after off_after_s (no host: local timers). OFF = backlight 0, refresh
    pass, display off + sleep in, nothing flushed to the frame buffer until woken."""
    kb = fresh(dim_after_s=5, off_after_s=10)
    boot_ms = start_up_activity_ms(kb)                     # boot's activity: the end of start-up
    e = wait_display(kb, 'dim', 'timer', timeout_ms=6000)
    assert 5000 <= e['t_ms'] - boot_ms <= 5500             # 5 s after boot's activity
    kb.run_ms(800)
    assert kb.m.ledc.duty(0) == duty(15)                   # dim_level 15 % (below the user's 80 %)
    assert kb.link_get('brightness') == 80                 # the user's setting is untouched
    assert kb.m.panel.display_on
    t_off = kb.ms
    e = wait_display(kb, 'off', 'timer', timeout_ms=6000)
    assert 10000 <= e['t_ms'] - boot_ms <= 10500           # 10 s after it
    settle_off(kb)
    assert kb.m.ledc.duty(0) == 0
    assert dcs_since(kb, t_off) == []                      # backlight only: no DCS display off / sleep in (B5)
    assert kb.m.panel.display_on
    d = dbg(kb)
    assert (d['state'], d['panel_awake'], d['paused'], d['limit']) == ('off', False, True, 0)
    # frame output is paused: UI changes do not reach the frame buffer
    copies = kb.m.dma2d.copies
    frame = kb.m.panel.frame
    kb.link_set('dbg.screen', 'stats')
    kb.run_ms(2000)
    assert kb.m.dma2d.copies == copies and kb.m.panel.frame == frame
    assert kb.link_get('dbg.screen') == 'stats'            # (the UI itself kept running)
    assert_healthy(kb)


def test_first_touch_wakes_and_is_swallowed():
    """A touch while OFF wakes (sleep out, display on, ramp back to the user's level, rendering resumes) and is
    not delivered: the tap on the indicator band does not open the navigation strip. The next touch is delivered
    (it opens the strip)."""
    kb = fresh()
    user(kb, 'display_off', 600)
    wait_display(kb, 'off', 'host_display_off')
    settle_off(kb)
    copies = kb.m.dma2d.copies
    t0 = kb.ms
    kb.tap(*DOCK_STATS)
    wake = wait_display(kb, 'on', 'touch', timeout_ms=1000)
    settle_on(kb)
    assert dcs_since(kb, t0) == []                         # the panel was never put to sleep: nothing to wake (B5)
    assert kb.m.ledc.duty(0) == duty(80) and kb.m.panel.display_on
    assert kb.m.dma2d.copies > copies                      # the UI was redrawn
    assert kb.link_get('dbg.screen') == 'home'             # swallowed
    assert kb.link_get('dbg.nav')['nav'] != 'strip'
    assert dbg(kb)['swallowed'] == 1
    kb.tap(*DOCK_STATS)
    kb.run_ms(800)
    assert kb.link_get('dbg.nav')['nav'] == 'strip'        # delivered
    assert dbg(kb)['swallowed'] == 1
    # touch_awake_s (30 s) after the last touch the host's word (display_off) holds again
    user(kb, 'display_off', 600)                           # (heartbeat)
    e = wait_display(kb, 'off', 'host_display_off', timeout_ms=35000, step_ms=500)
    assert 29000 <= e['t_ms'] - wake['t_ms'] <= 33000
    assert_healthy(kb)


def test_touch_while_dim_wakes_and_is_swallowed():
    kb = fresh(dim_after_s=5, off_after_s=60)
    wait_display(kb, 'dim', 'timer', timeout_ms=6000)
    kb.run_ms(800)
    kb.tap(*DOCK_STATS)
    wait_display(kb, 'on', 'touch', timeout_ms=1000)
    settle_on(kb)
    assert kb.link_get('dbg.screen') == 'home' and kb.link_get('dbg.nav')['nav'] != 'strip'
    assert kb.m.ledc.duty(0) == duty(80)
    assert kb.m.panel.display_on                           # DIM never put the panel to sleep


def test_host_user_states():
    """USER_STATE fixtures: display_off / suspending -> OFF now, active -> ON now, idle -> DIM / OFF by the
    timers from the host's last input, locked -> per on_lock. (dim_after_s 5: the device booted seconds ago, and
    boot counts as activity, so the fixture's idle_s 180 alone would not reach the default 120 s.)"""
    kb = fresh(dim_after_s=5, off_after_s=3600)
    t_boot = kb.ms - dbg(kb)['idle_ms']                    # boot's activity (the end of start-up), in kb.ms
    send(kb, fixture('user_state_display_off'))
    wait_display(kb, 'off', 'host_display_off', timeout_ms=500)
    settle_off(kb)
    assert kb.m.ledc.duty(0) == 0 and kb.m.panel.display_on   # off = backlight only (B5)
    t0 = kb.ms
    send(kb, fixture('user_state_active'))
    wait_display(kb, 'on', 'host_active', timeout_ms=500)
    settle_on(kb)
    assert dcs_since(kb, t0) == []
    assert kb.m.ledc.duty(0) == duty(80)
    kb.run_ms(max(0, t_boot + 5500 - kb.ms))               # > dim_after_s since boot's activity
    send(kb, fixture('user_state_idle'))                   # idle_s 180 > dim_after_s
    wait_display(kb, 'dim', 'host_idle', timeout_ms=500)
    kb.run_ms(800)
    assert kb.m.ledc.duty(0) == duty(15)
    send(kb, fixture('user_state_suspending'))
    wait_display(kb, 'off', 'host_suspending', timeout_ms=500)
    settle_off(kb)
    send(kb, fixture('user_state_active'))
    wait_display(kb, 'on', 'host_active', timeout_ms=500)
    settle_on(kb)
    send(kb, fixture('user_state_locked'))                 # on_lock "off" (default)
    wait_display(kb, 'off', 'host_locked', timeout_ms=500)
    settle_off(kb)
    policy(kb, on_lock='dim')
    send(kb, fixture('user_state_active'))
    wait_display(kb, 'on', 'host_active', timeout_ms=500)
    settle_on(kb)
    send(kb, fixture('user_state_locked'))
    wait_display(kb, 'dim', 'host_locked', timeout_ms=500)
    policy(kb, on_lock='stay', dim_after_s=120)
    send(kb, fixture('user_state_active'))
    wait_display(kb, 'on', 'host_active', timeout_ms=500)
    send(kb, fixture('user_state_locked'))
    no_display(kb, 2000)                                   # stays on
    assert dbg(kb)['state'] == 'on'
    assert_healthy(kb)


def test_display_events_match_fixtures():
    """DISPLAY EVTs carry exactly the fixture's shape: chan 6, EVT, method 4, {"state", "why", "t_ms"}."""
    kb = fresh()
    seen = len(events(kb))
    user(kb, 'display_off')
    wait_display(kb, 'off', 'host_display_off', timeout_ms=500)
    user(kb, 'active')
    wait_display(kb, 'on', 'host_active', timeout_ms=500)
    for name in ('display_evt_on', 'display_evt_dim', 'display_evt_off', 'display_evt_ambient'):
        fx = fixture(name)
        assert (fx['chan'], fx['kind'], fx['method']) == (CHAN, m80link.EVT, DISPLAY)
        assert set(fx['payload']) == {'state', 'why', 't_ms'}
    got = kb.power_events[seen:]
    assert [(e['state'], e['why']) for e in got] == [('off', 'host_display_off'), ('on', 'host_active')]
    for e in got:
        assert set(e) - {'at_ms'} == {'state', 'why', 't_ms'}
        assert isinstance(e['t_ms'], int) and abs(e['t_ms'] - e['at_ms']) < 200   # device uptime ms


def test_heartbeat_loss_falls_back_to_local_timers():
    """The host says active, then says nothing more about the user (its link stays up: keep_link): active holds for
    90 s (no USER_STATE needed meanwhile), then the device runs on the policy's timers from the host's last input: DIM
    / OFF with why "host_lost". (A link that went silent too would bring the timers without a computer instead:
    test_m80fw_power_unlinked.py.)"""
    kb = fresh(dim_after_s=60, off_after_s=120)
    user(kb, 'active')
    kb.run_ms(200)
    t0 = kb.ms
    no_display(kb, 85000, step_ms=5000, alive=True)        # dim_after_s passed, but the host said active
    assert kb.m.ledc.duty(0) == duty(80)
    e = wait_display(kb, 'dim', 'host_lost', timeout_ms=10000, step_ms=200, alive=True)
    assert 89000 <= e['at_ms'] - t0 <= 92000
    assert dbg(kb)['host'] == 'lost'
    e = wait_display(kb, 'off', 'host_lost', timeout_ms=35000, step_ms=500, alive=True)
    assert 119000 <= e['at_ms'] - t0 <= 122000
    settle_off(kb)
    assert kb.m.ledc.duty(0) == 0 and kb.m.panel.display_on   # off = backlight only (B5)
    assert_healthy(kb)


def test_usb_suspend_and_resume():
    """USB suspend -> OFF. Resume with a live host: wait for USER_STATE; without one: wake."""
    kb = fresh()
    user(kb, 'active')
    kb.link_set('dbg.power', {'usb': 'suspend'})           # what the USB transport reports (power.h)
    wait_display(kb, 'off', 'usb_suspend', timeout_ms=500)
    settle_off(kb)
    kb.link_set('dbg.power', {'usb': 'resume'})
    no_display(kb, 2000)
    assert kb.m.ledc.duty(0) == 0
    user(kb, 'active')
    wait_display(kb, 'on', 'host_active', timeout_ms=500)
    settle_on(kb)
    assert kb.m.ledc.duty(0) == duty(80)
    kb2 = fresh()                                          # no host software at all
    kb2.link_set('dbg.power', {'usb': 'suspend'})
    wait_display(kb2, 'off', 'usb_suspend', timeout_ms=500)
    settle_off(kb2)
    kb2.link_set('dbg.power', {'usb': 'resume'})
    wait_display(kb2, 'on', 'usb_resume', timeout_ms=500)
    settle_on(kb2)
    assert kb2.m.ledc.duty(0) == duty(80) and kb2.m.panel.display_on


def test_override():
    """OVERRIDE (vector power_override_req: awake for 1 h) keeps the display on past every timer; "sleep" turns it
    off even while the host is active; "none" hands back to the host."""
    kb = fresh(dim_after_s=5, off_after_s=10)
    v = m80link.vector('power_override_req')
    assert kb.link_request(v['chan'], v['method'], raw_payload=bytes.fromhex(v['payload_hex'])) == {}
    no_display(kb, 15000, step_ms=1000)
    assert kb.m.ledc.duty(0) == duty(80)
    user(kb, 'active')
    assert kb.link_request(CHAN, OVERRIDE, {'mode': 'sleep'}) == {}
    wait_display(kb, 'off', 'override', timeout_ms=500)
    settle_off(kb)
    user(kb, 'active')
    no_display(kb, 1000)
    assert kb.link_request(CHAN, OVERRIDE, {'mode': 'none'}) == {}
    wait_display(kb, 'on', 'override', timeout_ms=500)
    with pytest.raises(LinkError) as e:
        kb.link_request(CHAN, OVERRIDE, {'mode': 'nap'})
    assert (e.value.code, e.value.msg) == (2, 'mode')


def test_policy_persisted_in_nvs():
    """A policy survives a restart (same NVS), and the restarted device runs on it."""
    kb = fresh()
    pol = dict(fixture('policy_default')['payload'], dim_after_s=7, off_after_s=4000, dim_level=33, on_lock='dim',
               touch_awake_s=45, pixel_shift=False, static_limit_s=900)
    assert policy(kb, **pol) == {}
    kb.run_ms(200)
    kb2 = boot(flash_data=bytes(kb.m.flash.data))
    hello(kb2)
    assert policy_now(kb2) == pol
    wait_display(kb2, 'dim', 'timer', timeout_ms=8000)
    kb2.run_ms(800)
    assert kb2.m.ledc.duty(0) == duty(33)


def test_brightness_composes_with_dim_and_off():
    """The brightness arbiter: the user's level stays the user's; DIM caps it at dim_level, OFF at 0."""
    kb = fresh(dim_after_s=5, off_after_s=3600, dim_level=50)
    kb.link_set('brightness', 30)
    assert kb.m.ledc.duty(0) == duty(30)
    wait_display(kb, 'dim', 'timer', timeout_ms=6000)
    kb.run_ms(800)
    assert kb.m.ledc.duty(0) == duty(30)                   # dimming never brightens: min(user, dim_level)
    kb.link_set('brightness', 90)
    assert kb.m.ledc.duty(0) == duty(50)                   # while DIM, a new user level is capped
    assert kb.link_get('brightness') == 90 and kb.link_get('dbg.backlight') == duty(50)
    user(kb, 'active')
    wait_display(kb, 'on', 'host_active', timeout_ms=500)
    settle_on(kb)
    assert kb.m.ledc.duty(0) == duty(90)
