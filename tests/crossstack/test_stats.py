"""Cross-stack, stats: the STATS stream reaches the device model and the stats screen at ~1/s; the stats layout
(gaps1 rows 10 and 11) as far as this firmware goes."""
import time
import pytest
from harness import now_ms

DEFAULT_LAYOUT = {'shown': ['cpu', 'gpu', 'mem', 'net'], 'interval_ms': 1000}     # host/docs/ipc/stats.md


def _device_layout(d):
    """The firmware's dbg.stats_layout, or None when it has no such key (ERR 4: before gaps1-stats-fw)."""
    try:
        return d.get('dbg.stats_layout')
    except RuntimeError as e:
        assert "'device_code': 4" in str(e), e
        return None


def test_stats_layout_is_kept_by_the_service(stack):
    """gaps1 rows 10/11, the service half against this firmware: `m80ctl stats layout --shown mem,cpu,net,gpu
    --interval-ms 2000` is stored (stats.layout.get) and becomes the profile's `stats` section; this firmware does
    not read the layout (gaps1-stats-fw is not built), so it never subscribes to the new cadence and
    `status.stats_stream.interval_ms` stays 1000 (host/docs/ipc/stats.md). Back to the default afterwards."""
    d = stack.m80d
    assert d.ipc.call('stats.layout.get') == DEFAULT_LAYOUT
    assert next(s for s in d.ipc.call('profile.get')['sections'] if s['name'] == 'stats')['bytes'] is None
    try:
        r = d.ctl('stats', 'layout', '--shown', 'mem,cpu,net,gpu', '--interval-ms', '2000')
        want = {'shown': ['mem', 'cpu', 'net', 'gpu'], 'interval_ms': 2000}
        assert d.ipc.call('stats.layout.get') == want, r
        stack.wait(lambda: (next(s for s in d.ipc.call('profile.get')['sections'] if s['name'] == 'stats')['bytes']
                            or 0) > 0, 'the stats section built')
        if _device_layout(d) is None:                    # an older firmware: the cadence follows its SUBSCRIBE (1 s)
            t0 = stack.device.vclock
            stack.wait(lambda: stack.device.vclock - t0 >= 5, '5 s')
            assert d.status()['stats_stream']['interval_ms'] == 1000
    finally:
        d.ipc.call('stats.layout.set', DEFAULT_LAYOUT)
    assert d.ipc.call('stats.layout.get') == DEFAULT_LAYOUT


@pytest.fixture(scope='module')
def stats_cs(private_card_stack):
    """A card stack of this file's own: the stats section needs an SD card to reach the keyboard."""
    with private_card_stack(prefix='m80xs-') as cs:
        cs.use(cs.a)
        yield cs


def test_stats_layout_reaches_the_keyboard(stats_cs):
    """gaps1 cross-stack list, test_stats.py: `m80ctl stats layout --shown mem,cpu,net,gpu --interval-ms 2000` -> the
    profile syncs, the emulator's dbg.stats_layout shows the order, and `status.stats_stream.interval_ms` becomes 2000
    within 5 s of the sync (the keyboard subscribes to the layout's cadence); the default layout brings 1000 back."""
    cs, d = stats_cs, stats_cs.a
    if _device_layout(d) is None:
        pytest.skip('waits for gaps1-stats-fw (the device reads the stats section and subscribes to its cadence)')
    assert d.status()['stats_stream']['interval_ms'] == 1000

    def on_device(order, ms):
        lay = _device_layout(d)
        return lay if lay['shown'] == order and lay['interval_ms'] == ms else None
    try:
        d.ctl('stats', 'layout', '--shown', 'mem,cpu,net,gpu', '--interval-ms', '2000')
        cs.synced(d)
        lay = cs.wait(lambda: on_device(['mem', 'cpu', 'net', 'gpu'], 2000), 'the layout on the keyboard', timeout=10)
        cs.wait(lambda: d.status()['stats_stream']['interval_ms'] == 2000, 'the stream at 2000 ms', timeout=5)
        assert d.status()['stats_stream']['active'], lay
    finally:
        d.ipc.call('stats.layout.set', DEFAULT_LAYOUT)
    cs.synced(d)
    cs.wait(lambda: on_device(DEFAULT_LAYOUT['shown'], 1000), 'the default layout back on the keyboard', timeout=10)
    cs.wait(lambda: d.status()['stats_stream']['interval_ms'] == 1000, 'the stream back at 1000 ms', timeout=5)


def test_stats_stream_reaches_device_and_screen(stack):
    d = stack.m80d
    ss = d.status()['stats_stream']
    assert ss['active'] and ss['interval_ms'] == 1000
    st = stack.wait(lambda: (lambda v: v if v['gen'] >= 2 else None)(d.get('dbg.stats')), 'two STATS received')
    raw = st['raw']
    assert 0 < raw['mem_used'] <= raw['mem_total'], raw
    assert 0 <= raw['cpu'] <= 1000, raw
    assert abs(raw['ts'] - now_ms()) < 15_000, raw
    assert raw.get('net_up', 0) >= 0 and raw.get('net_down', 0) >= 0
    # cadence ~1/s (wall clock on the host side, as seen by the device)
    g0, t0 = d.get('dbg.stats')['gen'], time.monotonic()
    time.sleep(4.0)
    rate = (d.get('dbg.stats')['gen'] - g0) / (time.monotonic() - t0)
    assert 0.5 <= rate <= 1.6, f'{rate:.2f} STATS/s'
    assert d.get('dbg.ui')['stats_status'] == 'Live from host'

    # the stats screen re-renders as new samples arrive: wait until both the texts the UI publishes and the
    # panel frame differ from a snapshot (frame first: a sample may land between the two reads). In the session's
    # display state nothing else moves the frame (no pixel shift, dock already hidden, no overlay); checked below,
    # so a changed frame is the new sample and not a protection layer.
    layer0 = stack.settle_lit()
    d.ctl('set', 'dbg.screen', 'stats')
    stack.wait(lambda: d.get('dbg.screen') == 'stats', 'stats screen shown')
    keys = ('cpu', 'mem', 'net_up', 'net_down', 'cpu_mhz')
    def shown(): return {k: d.get('dbg.ui').get(k) for k in keys}
    time.sleep(0.6)                                          # let the screen switch settle (LVGL refresh 250 ms)
    frame0 = stack.device.frame()
    texts0 = shown()
    assert frame0 is not None
    stack.wait(lambda: shown() != texts0, f'stats screen texts change (from {texts0})', timeout=30)
    stack.wait(lambda: stack.device.frame().tobytes() != frame0.tobytes(), 'stats screen frame changes', timeout=30)
    layer1 = stack.settle_lit()
    keys = ('offset_x', 'offset_y', 'shift_steps', 'chrome_hidden', 'ambient', 'refresh_passes')
    assert {k: layer1[k] for k in keys} == {k: layer0[k] for k in keys}, (layer0, layer1)
    d.ctl('set', 'dbg.screen', 'home')
