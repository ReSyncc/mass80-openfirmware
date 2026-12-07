"""Diagnostics over the link, emulator profile (docs/protocol/chan-255-log.md, chan-0-control.md "build"):

* which image runs: "build" (16 hex digits of the image's ELF SHA-256 + the profile) in the first m80fw start-up line,
  the HELLO response and INFO, equal to what tools read from the image file;
* the device log on channel 255: a host that appears only after 40 s still gets the start-up lines a first flash needs
  (the safe-mode decision with the reset reason, the M-Panel start-up line, "pogo contacts") and the ones printed when
  the boot is confirmed at 30 s, oldest first, each the same text as on the console; then new lines as they come;
* the level filter (GET / SET dbg.log), not persisted;
* a log flood is rate limited, losses are reported in place, and stats and requests keep flowing meanwhile;
* the console is unchanged with forwarding on; runs stay deterministic; safe mode installs nothing.

The tests share one machine in file order (the module fixture attaches the host at 40 s of virtual time); the last
ones boot their own."""
import os, re, sys
import pytest
from m80fw_util import FW, ROOT, requires_fw, boot, hello, assert_healthy, m80link, LinkError, CONTROL, SYSTEM, \
    INFO, PING, REBOOT, TIME_SET, STATS, FW_VERSION

sys.path.insert(0, os.path.join(ROOT, 'tools', 'hw'))
import hw_espimage  # noqa: E402

pytestmark = requires_fw

LOG = m80link.CH_LOG
RATE, BURST, LINES_PER_TICK = 4096, 4096, 16          # logfwd_core.h
QUIET_MS, TICK_MS = 100, 100                          # logfwd.c: after the host's last frame; M80_TICK_MS
CONSOLE_RE = re.compile(r'^([EWIDV]) \((\d+)\) (.*?): (.*)$')
LVL = {'E': 1, 'W': 2, 'I': 3, 'D': 4, 'V': 5}
SM_BOOT = re.compile(r'^boot: reset (\S+), record (new|kept), failed starts (\d+) -> (\S+) \(M-Panel 0x([0-9A-F]{2}), ')


def image_build(path=FW, profile='emu'):
    """What the running image must report: from the image file, as tools/hw reads it."""
    desc = hw_espimage.parse_app_image(open(path, 'rb').read()).desc
    return '%s-%s' % (desc.elf_sha256[:16], profile)


def take_log(kb):
    """LINE events received so far (taken out of kb.link_rx), as (ms polled, frame)."""
    kb.link_poll()
    got = [(kb.ms, f) for f in kb.link_rx if f['chan'] == LOG]
    kb.link_rx[:] = [f for f in kb.link_rx if f['chan'] != LOG]
    for _, f in got:
        assert f['kind'] == m80link.EVT and f['method'] == 1
    return got


def collect(kb, ms, step=20):
    out = []
    for _ in range(int(ms // step)):
        kb.run_ms(step)
        out += take_log(kb)
    return out


def drain(kb, limit_ms=20_000):
    """Until the device has nothing left to send."""
    out = []
    end = kb.ms + limit_ms
    while kb.ms < end:
        out += collect(kb, 200)
        if kb.link_get('dbg.log')['pending'] == 0:
            return out + collect(kb, 200)
    raise TimeoutError('log lines still pending')


def payloads(frames):
    return [f['payload'] for _, f in frames]


def lines_of(frames):
    """(lvl, ms, tag, msg) of the LINE events that are not drop markers."""
    return [(p['lvl'], p.get('ms'), p['tag'], p['msg']) for p in payloads(frames) if 'dropped' not in p]


def console(kb, start=0, end=None):
    """(lvl, ms, tag, msg) of the esp_log lines on the console, kb.lines[start:end]."""
    out = []
    for line in kb.lines[start:end]:
        m = CONSOLE_RE.match(line)
        if m:
            out.append((LVL[m.group(1)], int(m.group(2)), m.group(3), m.group(4)))
    return out


def first_index(kb, needle):
    return next(i for i, l in enumerate(kb.lines) if needle in l)


class Late:
    pass


@pytest.fixture(scope='module')
def late():
    """Boot, no host traffic until 40 s of virtual time (the boot is confirmed at 30 s), then a host attaches."""
    s = Late()
    kb = s.kb = boot()
    assert kb.ms < 30_000
    kb.run_ms(40_000 - kb.ms, wall=1800)
    kb.wait_log(r'safemode: M-Panel at confirmation', timeout_ms=1)
    s.before = kb.link_poll()                             # the device sent nothing without a host
    s.hello = hello(kb)
    s.frames = collect(kb, 3000)
    s.console_end = len(kb.lines)
    return s


def test_build_id_in_startup_line_hello_and_info(late):
    kb, build = late.kb, image_build()
    assert re.fullmatch(r'[0-9a-f]{16}-emu', build)
    assert late.hello['build'] == build
    assert kb.link_request(CONTROL, INFO)['build'] == build
    first = next(l for l in kb.lines if ' m80fw: ' in l)               # the first m80fw line
    assert first.endswith('m80fw: version %s, build %s' % (FW_VERSION, build))
    got = lines_of(late.frames)
    k = next(i for i, g in enumerate(got) if g[2] == 'm80fw')        # after safe mode's start-up lines
    assert got[k][2:] == ('m80fw', 'version %s, build %s' % (FW_VERSION, build))


def test_late_attach_delivers_the_first_flash_lines(late):
    kb = late.kb
    assert late.before == []
    got = lines_of(late.frames)
    msgs = [(t, m) for _, _, t, m in got]
    # the facts docs/FIRST-FLASH.md needs, each as on the console
    sm = [m for t, m in msgs if t == 'safemode' and SM_BOOT.match(m)]
    assert len(sm) == 1 and SM_BOOT.match(sm[0]).groups()[:4] == ('poweron', 'new', '0', 'none')
    for want in (('safemode', 'M-Panel at start-up: early 0xDF, late - (not sampled), seen -, armed no'),
                 ('m80fw', 'pogo contacts: 0xDF (M-Panel present)'),
                 ('safemode', 'boot confirmed (30 s healthy: UI and link tasks alive)'),
                 ('safemode', 'M-Panel trigger armed: panel_seen 0xDF (was -)'),
                 ('safemode', 'M-Panel at confirmation: early 0xDF, late 0xDF, seen 0xDF, armed yes'),
                 ('svc.control', 'HELLO from pytest 0.0.1 (proto 1, max_frame 4096)')):
        assert want in msgs, want
    # oldest first: the two safe-mode lines printed before the capture existed, then exactly the console's lines from
    # the first m80fw line on -- same level, time, tag and text, same order, none missing, no drop marker
    con = console(kb, 0, late.console_end)
    k = next(i for i, g in enumerate(got) if g[2] == 'm80fw')
    head = [c for c in con if c[2] == 'safemode'][:k]   # boot, touch trace, M-Panel, USB
    assert k == 4 and [h[3].split(':')[0] for h in head] == ['boot', 'touch trace, ms, not reset', 'M-Panel at start-up',
                                                            'USB at start-up']
    assert [g[2:] for g in got[:k]] == [h[2:] for h in head] and all(g[1] >= h[1] for g, h in zip(got, head))
    start = next(i for i, c in enumerate(con) if c[2] == 'm80fw')
    assert got[k:] == con[start:]
    assert all('dropped' not in p for p in payloads(late.frames))
    d = kb.link_get('dbg.log')
    assert d['started'] and d['level'] == 3
    assert (d['dropped'], d['markers'], d['isr'], d['busy'], d['retries'], d['pending']) == (0, 0, 0, 0, 0, 0)
    assert d['sent'] == d['captured'] == len(got)
    assert d['high_water'] < d['size'] == 8192
    # the backlog went out within the budget: at most a burst plus the rate, 16 lines per 100 ms tick
    t0, total = late.frames[0][0], 0
    for t, f in late.frames:
        total += len(f['raw'])
        assert total <= BURST + RATE * (t - t0 + 100) / 1000
    assert_healthy(kb)


def test_new_lines_follow_as_they_are_logged(late):
    kb = late.kb
    drain(kb)
    kb.link_request(CONTROL, TIME_SET, {'unix_ms': 1794500000000, 'tz_min': 60})
    t = kb.ms
    got = collect(kb, 300)
    hit = [(t_rx, l) for (t_rx, _), l in zip(got, lines_of(got))
           if l[2] == 'svc.control' and l[3].startswith('time set: 1794500000000 ms')]
    assert len(hit) == 1
    assert hit[0][0] - t <= QUIET_MS + 2 * TICK_MS        # once the host has been quiet for 100 ms
    assert hit[0][1][1] >= 40_000
    assert all('dropped' not in p for p in payloads(got))


def flood_until_done(kb, n, step=250, stats=False):
    """Start a flood of n lines; until it is on the console and nothing is pending. With stats: a STATS event and a
    PING round trip every step (250 ms: m80d's shortest stats period) meanwhile. Returns (frames, ping latencies in ms,
    STATS sent)."""
    c0 = len(kb.lines)
    kb.link_set('dbg.log', {'flood': n})
    frames, pings, sent = [], [], 0
    last = 'flood %d of %d' % (n, n)
    end = kb.ms + 120_000
    while kb.ms < end:
        if stats:
            sent += 1
            kb.link_event(SYSTEM, STATS, {'cpu': sent % 100, 'mem_used': sent, 'mem_total': 1 << 30})
            t = kb.ms
            assert kb.link_request(CONTROL, PING, 'p%d' % sent, timeout_ms=2000) == 'p%d' % sent
            pings.append(kb.ms - t)
        frames += collect(kb, step)
        if any(last in l for l in kb.lines[c0:]) and kb.link_get('dbg.log')['pending'] == 0:
            return frames + collect(kb, 300), pings, sent
    raise TimeoutError('flood did not finish')


FLOOD_LVL = {1: 1, 2: 2, 0: 3}                        # flood line i: error, warning, info in turn (logfwd.c)


def flood_lines(frames):
    out = []
    for lvl, _, tag, msg in lines_of(frames):
        if tag == 'logfwd.flood':
            m = re.match(r'flood (\d+) of \d+: ', msg)
            out.append((lvl, int(m.group(1))))
    return out


def test_level_filter(late):
    kb = late.kb
    drain(kb)
    assert kb.link_get('dbg.log')['level'] == 3
    c0 = len(kb.lines)
    for level, want in ((2, {1, 2}), (1, {1}), (3, {1, 2, 3})):
        assert kb.link_set('dbg.log', {'level': level}) == {}
        assert kb.link_get('dbg.log')['level'] == level
        got = flood_lines(flood_until_done(kb, 30)[0])
        assert got == [(FLOOD_LVL[i % 3], i) for i in range(1, 31) if FLOOD_LVL[i % 3] in want]
    # 0: nothing captured, nothing sent -- the console still has every line
    f0 = kb.link_get('dbg.log')['filtered']
    assert kb.link_set('dbg.log', {'level': 0}) == {}
    assert flood_lines(flood_until_done(kb, 30)[0]) == []
    assert kb.link_set('dbg.log', {'level': 3}) == {}
    assert flood_lines(collect(kb, 500)) == []           # nothing was stored while it was 0
    assert kb.link_get('dbg.log')['filtered'] >= f0
    assert sum('logfwd.flood: flood' in l for l in kb.lines[c0:]) == 4 * 30
    for bad in ({'level': 6}, {'level': -1}, {'level': 'info'}, {}, 'level', 3, {'flood': 0}):
        with pytest.raises(LinkError) as e:
            kb.link_set('dbg.log', bad)
        assert e.value.code == 2, bad
    assert kb.link_get('dbg.log')['level'] == 3


def test_flood_is_rate_limited_while_stats_and_requests_flow(late):
    kb = late.kb
    drain(kb)
    d0 = kb.link_get('dbg.log')
    gen0 = kb.link_get('dbg.stats')['gen']
    c0 = len(kb.lines)
    n = 2000
    frames, pings, sent = flood_until_done(kb, n, stats=True)
    d1 = kb.link_get('dbg.log')
    # the link stayed usable: every request answered promptly, every STATS applied
    assert sent >= 5 and max(pings) < 300, pings
    assert kb.link_get('dbg.stats')['gen'] - gen0 == sent
    # the flood overflowed the buffer: losses counted and reported in place, never silently
    lost = d1['dropped'] - d0['dropped']
    markers = [p for p in payloads(frames) if 'dropped' in p]
    assert lost > 0 and markers and sum(p['dropped'] for p in markers) == lost
    assert all((p['lvl'], p['tag']) == (2, 'logfwd') and p['msg'].endswith(' dropped here') for p in markers)
    # every console line of the window is either forwarded or counted in a marker (or deliberately not kept)
    forwarded = lines_of(frames)
    assert len(forwarded) + lost + (d1['suppressed'] - d0['suppressed']) == len(console(kb, c0))
    assert set(forwarded) <= set(console(kb, c0))
    idx = [i for _, i in flood_lines(frames)]
    assert idx == sorted(idx) and len(idx) < n                 # in order, with gaps
    # bandwidth: at most a burst plus the rate over any stretch, and at most 16 LINE events per 100 ms tick
    t_first = frames[0][0]
    total = 0
    for t, f in frames:
        total += len(f['raw'])
        assert total <= BURST + RATE * (t - t_first + 100) / 1000 + 300
    for t, _ in frames:
        assert sum(1 for u, _ in frames if t <= u < t + 100) <= 2 * LINES_PER_TICK
    assert all(len(f['raw']) <= 247 for _, f in frames)
    # and afterwards a line goes out at once, with no marker before it
    kb.link_request(CONTROL, TIME_SET, {'unix_ms': 1794500000000, 'tz_min': 0})
    after = payloads(collect(kb, 300))
    assert after and 'dropped' not in after[0] and 'svc.control' in [p['tag'] for p in after]
    assert_healthy(kb)


def test_level_is_not_persisted(late):
    kb = late.kb
    assert kb.link_set('dbg.log', {'level': 1}) == {}
    n = kb.reset_count
    kb.link_request(CONTROL, REBOOT, {'mode': 'normal'})
    kb.wait_reset(since=n)
    kb.wait_log(r'main_task: Returned from app_main', timeout_ms=60_000)
    assert kb.link_get('dbg.log')['level'] == 3


def _scripted(forward, attach_ms=3000):
    kb = boot()
    kb.run_ms(max(0, attach_ms - kb.ms))
    assert kb.link_set('dbg.log', {'level': 3 if forward else 0}) == {}
    hello(kb)
    kb.link_set('dbg.log', {'flood': 120})
    frames = collect(kb, 4000, step=10)
    return kb, frames


def test_console_is_unchanged_with_forwarding_on():
    a, fa = _scripted(True)
    b, fb = _scripted(False)
    # (the 8 KB capture fills and drops part of the flood: about 100 lines of this mix fit -- 99 since 0.1.1's start-up
    # lines grew by the touch timing and the USB line)
    assert len(lines_of(fa)) > 90 and fb == []
    # every forwarded line is a console line, verbatim (the two repeated safe-mode lines: same text)
    con = console(a)
    assert all(l in con for l in lines_of(fa)[3:])
    assert all(any(c[2:] == l[2:] for c in con) for l in lines_of(fa)[:3])
    # the same console output with and without forwarding, line for line; a line's time stamp may differ by one
    # 10 ms tick (the capture's own work can move a line across a tick edge)
    stamp = re.compile(r'^([A-Z]) \((\d+)\) ')
    assert [stamp.sub(r'\1 () ', l) for l in a.lines] == [stamp.sub(r'\1 () ', l) for l in b.lines]
    ta, tb = ([int(m.group(2)) for m in map(stamp.match, k.lines) if m] for k in (a, b))
    assert all(abs(x - y) <= 10 for x, y in zip(ta, tb)), [(x, y) for x, y in zip(ta, tb) if x != y]


def test_forwarding_is_deterministic():
    a, fa = _scripted(True)
    b, fb = _scripted(True)
    assert [(t, f['seq'], f['raw']) for t, f in fa] == [(t, f['seq'], f['raw']) for t, f in fb]
    assert a.m.insn_count == b.m.insn_count and a.m.time_ns == b.m.time_ns
    assert a.lines == b.lines


def test_safe_mode_installs_nothing():
    kb = boot()
    hook, func = kb.m.sym_by_name['logfwd_vprintf'], kb.m.sym_by_name['esp_log_vprint_func']
    assert kb.m.r32(func) == hook                         # normal start-up: the capture runs
    n = kb.reset_count
    kb.link_request(CONTROL, REBOOT, {'mode': 'safe'})
    kb.wait_reset(since=n)
    kb.wait_log(r'safemode: safe mode screen up', timeout_ms=30_000)
    kb.run_ms(2000)
    assert kb.m.r32(func) != hook                         # safe mode: esp_log prints as ESP-IDF set it up
    assert not any(l.startswith('I (') and ' m80fw: version' in l for l in kb.lines[first_index(kb, 'SAFE MODE'):])
    kb.link_poll()
    assert [f for f in kb.link_rx if f['chan'] == LOG] == []
    with pytest.raises(TimeoutError):                     # no link at all in safe mode
        kb.link_request(CONTROL, PING, 'x', timeout_ms=500)
