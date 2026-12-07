#!/usr/bin/env python3
"""Reference model and fixture generator of the clock contract (docs/contracts/clock/README.md).

    .venv/bin/python docs/contracts/clock/fixtures/gen_fixtures.py          # write the JSON files next to this one
    .venv/bin/python docs/contracts/clock/fixtures/gen_fixtures.py --check  # compare with them; exit 1 if different

The functions below are the normative model of the README's rules: the clock record (layout, CRC, validity), the
restore decision, what a TIME_SET does to the record, the Settings row texts, the screen's timers without a computer
and the service's re-sync decision. A lane that finds this model and the prose disagree stops and reports (contract
rule 2). vectors.py (the golden frames) is read here only to write wire_examples.json; tools/m80link.py generates
vectors.json from it.
"""
import importlib.util
import json
import os
import re
import struct
import sys
import zlib

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, '..', '..', '..', '..'))

# ---------------------------------------------------------------------------------------------- constants (README)
MAGIC = 0x4B43384D                  # "M8CK" as little-endian bytes 4D 38 43 4B
VERSION = 1
SIZE = 120
BODY = 116                          # bytes covered by the CRC
TZ_LEN = 64
FLAG_HAS_SKEW = 1
FLOOR_MS = 1767225600000            # 2026-01-01T00:00:00Z
GAP_MAX_S = 3600
SKEW_MIN_SPAN_S = 60
CAL_FRACT = 19
DELTA_MAX = 1 << 40
POWER_LOSS = (0x01, 0x0F, 0x13)     # power-on, brownout, power glitch
FMT = '<IHHII QQQqI 64s'            # everything but the CRC
assert struct.calcsize(FMT) == BODY


def cal_for(hz):
    """The slow-clock period ESP-IDF stores (µs with 19 fractional bits) for a clock of `hz`."""
    return round((1_000_000 << CAL_FRACT) / hz)


CAL_136K = cal_for(136000)


# ---------------------------------------------------------------------------------------------- the record
def pack(f, crc=None):
    """A slot's 120 bytes from its fields; `crc` overrides the sealed CRC (to make a broken slot)."""
    tz = f['tz'] if isinstance(f['tz'], bytes) else f['tz'].encode('ascii')
    body = struct.pack(FMT, f.get('magic', MAGIC), f.get('version', VERSION), f.get('flags', 0), f['seq'], 0,
                       f['anchor_unix_us'], f['anchor_lp'], f['set_ms'], f.get('skew_ms', 0), f.get('span_s', 0),
                       tz[:TZ_LEN].ljust(TZ_LEN, b'\0'))
    return body + struct.pack('<I', zlib.crc32(body) if crc is None else crc)


def parse(b):
    """(fields or None, why): a slot is valid when magic, version, CRC match, tz has a NUL, the anchor is not before
    the floor."""
    if len(b) != SIZE:
        return None, 'size'
    (magic, version, flags, seq, _res, anchor_us, anchor_lp, set_ms, skew_ms, span_s, tz) = struct.unpack(FMT, b[:BODY])
    crc, = struct.unpack('<I', b[BODY:])
    if magic != MAGIC:
        return None, 'magic'
    if version != VERSION:
        return None, 'version'
    if crc != zlib.crc32(b[:BODY]):
        return None, 'crc'
    if b'\0' not in tz:
        return None, 'tz'
    if anchor_us < FLOOR_MS * 1000:
        return None, 'floor'
    return {'flags': flags, 'seq': seq, 'anchor_unix_us': anchor_us, 'anchor_lp': anchor_lp, 'set_ms': set_ms,
            'skew_ms': skew_ms, 'span_s': span_s, 'tz': tz.split(b'\0', 1)[0].decode('ascii')}, None


def newer(a, b):
    """Serial-number order of seq: a is newer than b."""
    d = (a - b) & 0xFFFFFFFF
    return d != 0 and d < 0x80000000


def gap_us(delta, cal):
    """floor(delta * cal / 2^19), formed as the firmware forms it (exact, no overflow for delta <= 2^40)."""
    lo, hi = delta & 0xFFFFFFFF, delta >> 32
    v = ((lo * cal) >> CAL_FRACT) + ((hi * cal) << (32 - CAL_FRACT))
    assert v == (delta * cal) >> CAL_FRACT
    return v


def restore(reset, slots, lp_now, cal):
    """README "Restore": the first rule that applies decides."""
    none = lambda why: {'state': 'none', 'why': why, 'slot': None, 'gap_ms': None, 'unix_us': None, 'tz': None}
    if reset in POWER_LOSS:
        return none('power_loss')
    best = None
    for i, b in enumerate(slots):
        f, _ = parse(b)
        if f is not None and (best is None or newer(f['seq'], best[1]['seq'])):
            best = (i, f)          # ties (equal seq) keep the lower slot
    if best is None:
        return none('no_record')
    i, f = best
    if f['anchor_lp'] > lp_now:
        return none('counter_reset')
    delta = lp_now - f['anchor_lp']
    if delta > DELTA_MAX:
        return none('gap_too_long')
    g = gap_us(delta, cal)
    if g > GAP_MAX_S * 1_000_000:
        return none('gap_too_long')
    return {'state': 'kept', 'why': 'kept', 'slot': i, 'gap_ms': g // 1000, 'unix_us': f['anchor_unix_us'] + g,
            'tz': f['tz']}


# ---------------------------------------------------------------------------------------------- TIME_SET
def time_set(st, before_ms, before_valid, set_ms, tz):
    """README "TIME_SET": the RAM state after a TIME_SET (the record follows it)."""
    st = dict(st)
    if set_ms < FLOOR_MS:
        st.update(state='synced', set_ms=set_ms, has_skew=False, skew_ms=None, span_s=None, kept=False, tz=tz,
                  anchor_written=False)
        return st
    prev = st.get('set_ms')
    if before_valid and prev is not None and prev >= FLOOR_MS:
        span = (before_ms - prev) // 1000
        if span >= SKEW_MIN_SPAN_S:
            st.update(has_skew=True, skew_ms=before_ms - set_ms, span_s=span)
    st.update(state='synced', set_ms=set_ms, kept=True, tz=tz, anchor_written=True)
    st.setdefault('has_skew', False)
    st.setdefault('skew_ms', None)
    st.setdefault('span_s', None)
    return st


def info_clock(st):
    """channel.md "INFO": the `clock` member for a state."""
    if st['state'] == 'none':
        return {'state': 'none', 'set_ms': None, 'skew_ms': None, 'span_s': None}
    return {'state': st['state'], 'set_ms': st['set_ms'], 'skew_ms': st['skew_ms'] if st['has_skew'] else None,
            'span_s': st['span_s'] if st['has_skew'] else None}


# ---------------------------------------------------------------------------------------------- texts
DAYS = ['SUN', 'MON', 'TUE', 'WED', 'THU', 'FRI', 'SAT']          # tm_wday 0 = Sunday
MONTHS = ['JAN', 'FEB', 'MAR', 'APR', 'MAY', 'JUN', 'JUL', 'AUG', 'SEP', 'OCT', 'NOV', 'DEC']
DASH = '—'
DOT = '·'


def format_hm(hour, minute, h12):
    """clock.h clock_format_hm: Home and the ambient clock (no AM or PM: the clock glyph set has none)."""
    if not h12:
        return '%02d:%02d' % (hour, minute)
    return '%d:%02d' % (hour % 12 or 12, minute)


def hm_row(hour, minute, h12):
    """A time inside a Settings row (type.mono-s has letters): 24-hour as the clock, 12-hour with AM / PM."""
    if not h12:
        return format_hm(hour, minute, False)
    return '%s %s' % (format_hm(hour, minute, True), 'AM' if hour < 12 else 'PM')


def row_time(state, t, h12):
    if state == 'none':
        return DASH
    return '%s %s %s %d %s' % (hm_row(t['hour'], t['minute'], h12), DOT, DAYS[t['wday']], t['day'], MONTHS[t['month'] - 1])


def row_clock(state, now, synced_at, h12):
    if state == 'none':
        return 'NOT SET'
    if state == 'kept':
        return 'KEPT SINCE RESTART'
    if (synced_at['year'], synced_at['month'], synced_at['day']) == (now['year'], now['month'], now['day']):
        return 'SYNCED ' + hm_row(synced_at['hour'], synced_at['minute'], h12)
    return 'SYNCED %d %s' % (synced_at['day'], MONTHS[synced_at['month'] - 1])


def row_tz(state, offset_min, name):
    if state == 'none':
        return DASH
    if offset_min == 0:
        off = 'UTC'
    else:
        a = abs(offset_min)
        off = 'UTC%s%02d:%02d' % ('+' if offset_min > 0 else '-', a // 60, a % 60)
    shown = name is not None and re.fullmatch(r'[A-Za-z]{3,6}', name) and name.upper() not in ('LOC', 'UTC')
    return '%s %s %s' % (name.upper(), DOT, off) if shown else off


# ---------------------------------------------------------------------------------------------- screen off unlinked
CHOICES = {300: 'power_unlinked_300', 900: 'power_unlinked_900', 1800: 'power_unlinked_1800',
           3600: 'power_unlinked_3600', 0: 'power_unlinked_0'}


def unlinked_valid(v):
    return isinstance(v, int) and not isinstance(v, bool) and (v == 0 or (60 <= v <= 86400 and v % 60 == 0))


def unlinked_text(v):
    if v == 0:
        return 'NEVER'
    m = v // 60
    if m < 60:
        return '%d MIN' % m
    if m % 60 == 0:
        h = m // 60
        return '1 HOUR' if h == 1 else '%d HOURS' % h
    return '%d H %d MIN' % (m // 60, m % 60)


def unlinked_timers(v):
    """(dim_after_s, off_after_s) while no computer is linked; (None, None) = no timer."""
    if v == 0:
        return None, None
    return v - min(60, v // 2), v


# ---------------------------------------------------------------------------------------------- service re-sync
JUMP_MS = 2000


def needs_resync(last_sent, prev, now):
    """README "On the computer" R3, checked every 60 s while linked."""
    if now['tz_min'] != last_sent['tz_min'] or now['tz'] != last_sent['tz']:
        return {'sync': True, 'why': 'zone'}
    if abs((now['wall_ms'] - prev['wall_ms']) - (now['mono_ms'] - prev['mono_ms'])) > JUMP_MS:
        return {'sync': True, 'why': 'jump'}
    return {'sync': False, 'why': None}


# ---------------------------------------------------------------------------------------------- fixtures
U0 = 1794500000000                  # ms; 2026-11-12, as the other contracts' examples
LP0 = 136000 * 3600 * 5             # the LP count 5 h after power-on
TZ_MST = 'MST7MDT,M3.2.0,M11.1.0'


def slot(seq, anchor_ms, lp, tz=TZ_MST, **kw):
    f = {'seq': seq, 'anchor_unix_us': anchor_ms * 1000, 'anchor_lp': lp, 'set_ms': U0 - 600_000, 'tz': tz,
         'flags': FLAG_HAS_SKEW, 'skew_ms': 35, 'span_s': 3600}
    f.update(kw)
    return f


def ticks(seconds):
    return round(seconds * 136000)


def record_layout():
    fields = [('magic', 0, 4, 'u32'), ('version', 4, 2, 'u16'), ('flags', 6, 2, 'u16'), ('seq', 8, 4, 'u32'),
              ('reserved', 12, 4, 'u32'), ('anchor_unix_us', 16, 8, 'u64'), ('anchor_lp', 24, 8, 'u64'),
              ('set_ms', 32, 8, 'u64'), ('skew_ms', 40, 8, 'i64'), ('span_s', 48, 4, 'u32'), ('tz', 52, 64, 'char[64]'),
              ('crc', 116, 4, 'u32')]
    examples = []
    for name, f, crc in [
        ('sealed_mst', slot(41, U0, LP0), None),
        ('sealed_fixed_offset_no_skew', slot(7, U0 + 1000, LP0 + 136000, tz='LOC+7:00', flags=0, skew_ms=0, span_s=0), None),
        ('broken_crc', slot(42, U0, LP0), 0xDEADBEEF),
        ('safe_mode_magic', slot(1, U0, LP0, magic=0x4D53384D), None),
        ('version_2', slot(1, U0, LP0, version=2), None),
        ('tz_without_nul', slot(1, U0, LP0, tz=b'A' * TZ_LEN), None),
        ('anchor_before_floor', slot(1, FLOOR_MS - 1000, LP0), None),
    ]:
        b = pack(f, crc)
        parsed, why = parse(b)
        examples.append({'name': name, 'hex': b.hex(), 'valid': parsed is not None, 'invalid_because': why,
                         'fields': parsed})
    return {'size': SIZE, 'magic': MAGIC, 'version': VERSION, 'crc': 'CRC-32 IEEE (zlib crc32) of bytes 0-115',
            'flags': {'HAS_SKEW': FLAG_HAS_SKEW}, 'floor_ms': FLOOR_MS, 'fields': [
                {'name': n, 'off': o, 'size': s, 'type': t} for n, o, s, t in fields], 'examples': examples}


def restore_cases():
    zeros = bytes(SIZE)
    a = pack(slot(41, U0, LP0))                                       # the older anchor
    b = pack(slot(42, U0 + 1000, LP0 + 136000))                      # one second later
    cases = []

    def case(name, reset, s0, s1, lp_now, cal=CAL_136K, note=''):
        cases.append({'name': name, 'note': note, 'reset': reset, 'slots': [s0.hex(), s1.hex()], 'lp_now': lp_now,
                      'cal': cal, 'expect': restore(reset, [s0, s1], lp_now, cal)})

    gap = LP0 + 136000 + ticks(1.5)
    case('poweron_with_a_valid_record', 0x01, a, b, gap, note='power loss: the slots are not trusted')
    case('brownout', 0x0F, a, b, gap)
    case('power_glitch', 0x13, a, b, gap)
    case('sw_one_valid_slot', 0x0C, a, zeros, LP0 + ticks(1.5), note='REBOOT, 1.5 s after the anchor')
    case('sw_newer_slot_wins', 0x0C, a, b, gap)
    case('sw_seq_wraps', 0x0C, pack(slot(0xFFFFFFFF, U0, LP0)), pack(slot(0, U0 + 1000, LP0 + 136000)), gap,
         note='seq 0 after 0xFFFFFFFF is the newer')
    case('sw_equal_seq_lower_slot', 0x0C, pack(slot(5, U0, LP0)), pack(slot(5, U0 + 1000, LP0 + 136000)), gap,
         note='a tie keeps slot 0')
    case('sw_newest_has_a_bad_crc', 0x0C, a, pack(slot(42, U0 + 1000, LP0 + 136000), crc=0xDEADBEEF), gap,
         note='an interrupted write: the older slot restores')
    case('sw_both_bad', 0x0C, pack(slot(41, U0, LP0), crc=1), pack(slot(42, U0, LP0), crc=2), gap)
    case('sw_no_record', 0x0C, zeros, zeros, gap)
    case('version_2', 0x0C, pack(slot(41, U0, LP0, version=2)), zeros, gap)
    case('safe_mode_magic', 0x0C, pack(slot(41, U0, LP0, magic=0x4D53384D)), zeros, gap)
    case('tz_without_nul', 0x0C, pack(slot(41, U0, LP0, tz=b'A' * TZ_LEN)), zeros, gap)
    case('anchor_before_floor', 0x0C, pack(slot(41, FLOOR_MS - 1000, LP0)), zeros, gap)
    case('panic', 0x0C, a, b, LP0 + 136000 + ticks(2.25), note='the same cause as a software restart, with a hint')
    case('mwdt_core', 0x07, a, b, LP0 + 136000 + ticks(2.6))
    case('rwdt_core', 0x09, a, b, LP0 + 136000 + ticks(20.4))
    case('rtc_counter_kept', 0x10, a, b, LP0 + 136000 + ticks(1.1), note='0x10 with LP SRAM and the LP timer kept')
    case('rtc_counter_reset', 0x10, a, b, ticks(0.3), note='0x10 with the LP timer started again')
    case('usb_reflash', 0x17, a, b, LP0 + 136000 + ticks(41.2), note='the flashing tool reset after writing')
    case('safe_mode_50_min', 0x0C, a, b, LP0 + 136000 + ticks(3000))
    case('safe_mode_61_min', 0x0C, a, b, LP0 + 136000 + ticks(3660))
    cap = ((GAP_MAX_S * 1_000_000) << CAL_FRACT) // CAL_136K
    case('gap_at_the_cap', 0x0C, b, zeros, LP0 + 136000 + cap)
    case('gap_one_tick_over_the_cap', 0x0C, b, zeros, LP0 + 136000 + cap + 1)
    case('delta_over_2_40', 0x0C, a, zeros, LP0 + DELTA_MAX + 1)
    case('this_boots_calibration', 0x0C, a, zeros, LP0 + ticks(10), cal=cal_for(140000),
         note='the boot that restores converts with its own calibration (here the RC measured 140 kHz)')
    return {'constants': {'gap_max_s': GAP_MAX_S, 'delta_max': DELTA_MAX, 'floor_ms': FLOOR_MS,
                          'power_loss_causes': list(POWER_LOSS), 'cal_136k': CAL_136K, 'cal_fract': CAL_FRACT},
            'cases': cases}


def time_set_cases():
    steps = []
    st = {'state': 'none', 'set_ms': None, 'has_skew': False, 'skew_ms': None, 'span_s': None, 'kept': False,
          'tz': None}

    def step(name, before_ms, before_valid, set_ms, tz, note='', restart=False):
        nonlocal st
        if restart:
            st = dict(st, state='kept')
        st = time_set(st, before_ms, before_valid, set_ms, tz)
        steps.append({'name': name, 'note': note, 'restart_before': restart, 'before_ms': before_ms,
                      'before_valid': before_valid, 'set_ms': set_ms, 'tz': tz,
                      'expect': {k: st[k] for k in ('state', 'set_ms', 'has_skew', 'skew_ms', 'span_s', 'kept',
                                                    'anchor_written')},
                      'info_clock': info_clock(st)})

    s2 = 1794413598750                                                # INFO clock_info_rsp_kept's set_ms
    s1 = s2 - 3_600_000
    step('first_sync_after_power_on', 0, False, s1, TZ_MST, note='the clock was not known: no skew')
    step('hourly_sync', s2 + 35, True, s2, TZ_MST, note='the keyboard 35 ms ahead after an hour')
    s3 = 1794500000000                                                # INFO clock_info_rsp_synced's set_ms
    step('day_alone_then_sync', s2 + 86_400_000, True, s3, TZ_MST, restart=True,
         note='kept across a restart, a day alone, 1.25 s behind')
    s4 = s3 + 3000
    step('second_sync_3_s_later', s4 + 2, True, s4, TZ_MST, note='a span under 60 s keeps the measurement')
    s5 = 1735689600000
    step('computer_clock_before_the_floor', s4 + 120_000, True, s5, 'LOC+0:00',
         note='applied for this boot, not kept; the record is invalidated')
    s6 = s3 + 900_000
    step('good_sync_after_that', s5 + 60_000, True, s6, TZ_MST, note='no skew against a time before the floor')
    return {'constants': {'floor_ms': FLOOR_MS, 'skew_min_span_s': SKEW_MIN_SPAN_S}, 'steps': steps}


def rows_text():
    hm = [{'hour': h, 'minute': m, 'h12': f, 'text': format_hm(h, m, f)}
          for h, m, f in [(9, 41, False), (9, 41, True), (0, 5, False), (0, 5, True), (12, 0, True), (13, 7, True),
                          (23, 59, False), (23, 59, True), (0, 0, False), (10, 41, True)]]
    now = {'year': 2026, 'month': 11, 'day': 14, 'wday': 6, 'hour': 10, 'minute': 41}
    now_am = dict(now, hour=9)
    now_pm = dict(now, hour=13, minute=7)
    time_rows = []
    for state, t, h12 in [('synced', now, False), ('synced', now, True), ('kept', now_am, True), ('kept', now_pm, True),
                          ('synced', {'year': 2026, 'month': 1, 'day': 1, 'wday': 4, 'hour': 0, 'minute': 0}, False),
                          ('synced', {'year': 2026, 'month': 1, 'day': 1, 'wday': 4, 'hour': 0, 'minute': 0}, True),
                          ('none', now, False)]:
        time_rows.append({'state': state, 'local': t, 'h12': h12, 'text': row_time(state, t, h12)})
    synced_today = dict(now, hour=10, minute=12)
    synced_today_am = dict(now, hour=9, minute=12)
    synced_earlier = {'year': 2026, 'month': 11, 'day': 12, 'wday': 4, 'hour': 22, 'minute': 5}
    clock_rows = [{'state': s, 'now_local': now, 'synced_local': at, 'h12': h12, 'text': row_clock(s, now, at, h12)}
                  for s, at, h12 in [('synced', synced_today, False), ('synced', synced_today_am, True),
                                     ('synced', synced_earlier, False), ('kept', synced_earlier, False),
                                     ('none', None, False)]]
    tz_rows = [{'state': s, 'offset_min': o, 'name': n, 'text': row_tz(s, o, n)}
               for s, o, n in [('synced', -420, 'MST'), ('synced', -360, 'MDT'), ('kept', 60, 'CET'),
                               ('synced', 120, 'CEST'), ('synced', 0, 'GMT'), ('synced', 60, 'BST'),
                               ('synced', 0, 'UTC'), ('synced', 330, '+0530'), ('synced', 345, '+0545'),
                               ('synced', -210, 'NST'), ('synced', 420, 'LOC'), ('synced', -180, '-03'),
                               ('synced', 600, 'AEST'), ('none', 0, None)]]
    switch = [{'h12': f, 'level': 0 if f else 1} for f in (False, True)]
    return {'note': 'local times are the struct tm the firmware gets from localtime_r() (wday 0 = Sunday); offset_min '
                    'is the local offset east of UTC; name is tzname[isdst]',
            'format_hm': hm, 'time': time_rows, 'clock': clock_rows, 'tz': tz_rows, 'h12_switch': switch}


def unlinked_cases():
    accepted = []
    for v in [0, 60, 120, 300, 600, 900, 1800, 3600, 5400, 7200, 86400]:
        dim, off = unlinked_timers(v)
        accepted.append({'value': v, 'text': unlinked_text(v), 'choice_on': CHOICES.get(v), 'dim_after_s': dim,
                         'off_after_s': off})
    refused = [{'value': v, 'error': {'code': 2, 'msg': 'power.unlinked_off_s'}}
               for v in [30, 59, 61, 90, 86460, -60, True, '900', 1800.5, None]]
    for r in refused:
        assert not unlinked_valid(r['value'])
    policy = {'dim_after_s': 120, 'off_after_s': 300}
    effective = []
    for linked, v in [(True, 1800), (False, 1800), (False, 0), (True, 0), (False, 300)]:
        dim, off = (policy['dim_after_s'], policy['off_after_s']) if linked else unlinked_timers(v)
        effective.append({'linked': linked, 'policy': policy, 'unlinked_off_s': v, 'dim_after_s': dim,
                          'off_after_s': off})
    return {'default': 1800, 'choices': [{'value': v, 'row': r, 'label': l} for (v, r), l in zip(
        CHOICES.items(), ['After 5 minutes', 'After 15 minutes', 'After 30 minutes', 'After 1 hour', 'Never'])],
        'accepted': accepted, 'refused': refused, 'effective': effective}


def resync_cases():
    base = {'wall_ms': U0, 'mono_ms': 5_000_000}
    sent = {'tz_min': -420, 'tz': TZ_MST}
    win = {'tz_min': -420, 'tz': None}

    def nxt(dw, dm, **kw):
        d = {'wall_ms': U0 + dw, 'mono_ms': 5_000_000 + dm, 'tz_min': -420, 'tz': TZ_MST}
        d.update(kw)
        return d

    cases = []
    for name, last, now in [
        ('steady', sent, nxt(60_000, 60_000)),
        ('slow_drift_1500_ms', sent, nxt(61_500, 60_000)),
        ('exactly_2000_ms', sent, nxt(62_000, 60_000)),
        ('ntp_step_5_s', sent, nxt(65_000, 60_000)),
        ('clock_set_back_3_s', sent, nxt(57_000, 60_000)),
        ('wake_after_2_h', sent, nxt(7_260_000, 60_000)),
        ('dst_on_a_computer_without_a_rule', win, nxt(60_000, 60_000, tz_min=-360, tz=None)),
        ('travel_new_rule', sent, nxt(60_000, 60_000, tz_min=-300, tz='EST5EDT,M3.2.0,M11.1.0')),
        ('rule_now_known', win, nxt(60_000, 60_000)),
        ('zone_and_jump', sent, nxt(65_000, 60_000, tz_min=60, tz='CET-1CEST,M3.5.0,M10.5.0/3')),
    ]:
        cases.append({'name': name, 'last_sent': last, 'prev': base, 'now': now,
                      'expect': needs_resync(last, base, now)})
    return {'constants': {'check_every_s': 60, 'jump_ms': JUMP_MS}, 'cases': cases}


def wire_examples():
    sys.path.insert(0, os.path.join(ROOT, 'tools'))
    spec = importlib.util.spec_from_file_location('clock_vectors', os.path.join(HERE, 'vectors.py'))
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return [{'name': n, 'chan': c, 'kind': k, 'seq': s, 'method': m, 'payload': p} for n, c, k, s, m, p in mod.CASES]


def ipc_files():
    return {
        'ipc_status_clock.json': {
            'note': 'the part of the status result this contract adds; every other member as gaps1/fixtures/ipc_status.json',
            'params': None,
            'result': {'link': {'device': {'status': {'reset_reason': 'sw', 'extra': {
                'fw_ver': '0.3.0', 'clock': {'state': 'synced', 'set_ms': 1794500000000, 'skew_ms': -1250,
                                             'span_s': 86400}}}}}}},
        'ipc_settings_get_h12.json': {'params': {'key': 'clock.h12'}, 'result': {'key': 'clock.h12', 'value': False}},
        'ipc_settings_set_unlinked_off.json': {'params': {'key': 'power.unlinked_off_s', 'value': 900}, 'result': {}},
        'ipc_settings_set_unlinked_off_error.json': {
            'params': {'key': 'power.unlinked_off_s', 'value': 90},
            'error': {'code': -32001, 'message': 'device error: power.unlinked_off_s (bad payload (2))',
                      'data': {'device_code': 2, 'device_error': 'bad payload', 'device_msg': 'power.unlinked_off_s'}}},
        'ipc_settings_device_notification_h12.json': {'t_ms': 1794500020000, 'key': 'clock.h12', 'value': True,
                                                      'outcome': 'ok', 'reason': None},
    }


def outputs():
    out = {
        'record_layout.json': record_layout(),
        'restore_cases.json': restore_cases(),
        'time_set_cases.json': time_set_cases(),
        'rows_text.json': rows_text(),
        'unlinked_cases.json': unlinked_cases(),
        'resync_cases.json': resync_cases(),
        'wire_examples.json': wire_examples(),
    }
    out.update(ipc_files())
    return {k: json.dumps(v, indent=1, ensure_ascii=False) + '\n' for k, v in out.items()}


def main():
    check = '--check' in sys.argv[1:]
    bad = 0
    for name, text in outputs().items():
        path = os.path.join(HERE, name)
        if check:
            try:
                cur = open(path, encoding='utf-8').read()
            except FileNotFoundError:
                cur = None
            if cur != text:
                print('out of date: %s' % name)
                bad += 1
        else:
            with open(path, 'w', encoding='utf-8') as f:
                f.write(text)
            print('wrote %s' % name)
    if check:
        print('clock fixtures %s' % ('up to date' if not bad else 'OUT OF DATE (run gen_fixtures.py)'))
    return 1 if bad else 0


if __name__ == '__main__':
    sys.exit(main())
