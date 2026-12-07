"""Generates every JSON file in docs/contracts/home/fixtures/ (../README.md, fixtures/README.md).

The profile section home.cbor as the service encodes it (canonical CBOR, every key written), the device's reading
of a section from a newer service, the stats strip's value formatting, and the IPC examples. Pure Python plus cbor2
(the repo's .venv). Deterministic.

    .venv/bin/python docs/contracts/home/fixtures/gen_fixtures.py          # write
    .venv/bin/python docs/contracts/home/fixtures/gen_fixtures.py --check  # compare, exit 1 on a difference
"""
import json
import os
import sys

import cbor2

HERE = os.path.dirname(os.path.abspath(__file__))

# README "Stat keys": key -> (label, hue index)
STAT_KEYS = [
    ('cpu', 'CPU', 6),
    ('gpu', 'GPU', 7),
    ('mem', 'MEM', 4),
    ('gpu_mem', 'GPU MEM', 7),
    ('cpu_temp', 'TEMP', 1),
    ('gpu_temp', 'GPU TEMP', 1),
]


def section(media, widgets):
    """README "Encoding": every key written, canonical CBOR; no `h12` since the clock contract (N1)."""
    m = {'v': 1, 'media': media, 'widgets': [{'kind': 'stats', 'keys': list(k)} for k in widgets]}
    b = cbor2.dumps(m, canonical=True)
    assert cbor2.loads(b) == m
    return {'cbor_hex': b.hex(), 'decoded': m}


def section_future():
    """A section a newer service might write: unknown keys and kinds, a strip with an unknown stat and only two keys;
    the `h12` an older service wrote, which the device ignores (clock contract N1), so `device` has none."""
    m = {'v': 1, 'media': True, 'h12': False, 'clock_style': 2,
         'widgets': [{'kind': 'timer', 'label': 'Tea'},
                     {'kind': 'stats', 'keys': ['npu', 'cpu']},
                     {'kind': 'stats', 'keys': ['gpu', 'gpu_temp', 'mem', 'cpu']}]}
    b = cbor2.dumps(m, canonical=True)
    return {'cbor_hex': b.hex(), 'decoded': m,
            'device': {'media': True,
                       'strips': [[None, 'cpu', None], ['gpu', 'gpu_temp', 'mem']]}}


# ---- strip formatting (README "Stats strip values") ------------------------------------------------------------

def pct_x10(v):
    return min(100, (v + 5) // 10)


def temp_x10(v):
    return (v + 5) // 10  # floor division: half up toward +infinity


def pct_of(used, total):
    return min(100, (200 * used + total) // (2 * total))


def strip_format():
    cases = []
    for v in (0, 4, 5, 123, 995, 1000):
        cases.append({'key': 'cpu', 'stats': {'cpu': v}, 'text': f'{pct_x10(v)}%'})
    cases.append({'key': 'gpu', 'stats': {'gpu': 87}, 'text': f'{pct_x10(87)}%'})
    for v in (455, 454, -45, -50, 1234):
        cases.append({'key': 'cpu_temp', 'stats': {'cpu_temp': v}, 'text': f'{temp_x10(v)}°'})
    cases.append({'key': 'gpu_temp', 'stats': {'gpu_temp': 612}, 'text': f'{temp_x10(612)}°'})
    for used, total in ((8100, 32768), (16384, 32768), (1, 3), (32768, 32768)):
        cases.append({'key': 'mem', 'stats': {'mem_used': used, 'mem_total': total},
                      'text': f'{pct_of(used, total)}%'})
    cases.append({'key': 'gpu_mem', 'stats': {'gpu_mem_used': 3072, 'gpu_mem_total': 8192},
                  'text': f'{pct_of(3072, 8192)}%'})
    # absent: key missing, or a total of 0
    cases.append({'key': 'cpu', 'stats': {}, 'text': '—'})
    cases.append({'key': 'mem', 'stats': {'mem_used': 5, 'mem_total': 0}, 'text': '—'})
    cases.append({'key': 'mem', 'stats': {'mem_used': 5}, 'text': '—'})
    cases.append({'key': 'gpu_temp', 'stats': {'cpu_temp': 400}, 'text': '—'})
    return {'cases': cases}


# ---- IPC examples ----------------------------------------------------------------------------------------------

def keys_info():
    return [{'key': k, 'label': l, 'hue': h} for k, l, h in STAT_KEYS]


def home(media, widgets):
    """`Home` (../ipc.md); no `clock_12h` since the clock contract (N1)."""
    return {'media': media, 'widgets': [{'kind': 'stats', 'keys': list(k)} for k in widgets],
            'sound': True, 'sound_level': True, 'stat_keys': keys_info()}


def ipc_files():
    strip = ('cpu', 'mem', 'cpu_temp')
    return {
        'ipc_home_get_default.json': {'params': None, 'result': home(True, [])},
        'ipc_home_get.json': {'params': None, 'result': home(True, [strip])},
        'ipc_home_set.json': {'params': {'widgets': [{'kind': 'stats', 'keys': list(strip)}]},
                              'result': home(True, [strip])},
        'ipc_home_set_media_off.json': {'params': {'media': False}, 'result': home(False, [strip])},
        'ipc_home_set_error_key.json': {
            'params': {'widgets': [{'kind': 'stats', 'keys': ['cpu', 'net_up', 'mem']}]},
            'error': {'code': -32602, 'message': 'unknown stat key "net_up"',
                      'data': {'key': 'widgets[0].keys[1]'}}},
        'ipc_home_set_error_count.json': {
            'params': {'widgets': [{'kind': 'stats', 'keys': list(strip)}] * 4},
            'error': {'code': -32602, 'message': 'at most 3 widgets',
                      'data': {'key': 'widgets'}}},
        'ipc_home_notification.json': home(True, [strip]),
    }


def outputs():
    out = {
        'section_default.json': section(True, []),
        'section_strip.json': section(True, [('cpu', 'mem', 'cpu_temp')]),
        'section_three_strips.json': section(False, [('cpu', 'mem', 'cpu_temp'), ('gpu', 'gpu_mem', 'gpu_temp'),
                                                     ('mem', 'cpu', 'gpu')]),
        'section_future.json': section_future(),
        'strip_format.json': strip_format(),
    }
    out.update(ipc_files())
    return {k: json.dumps(v, indent=2, ensure_ascii=False) + '\n' for k, v in out.items()}


def main():
    check = sys.argv[1:] == ['--check']
    bad = []
    for name, text in outputs().items():
        path = os.path.join(HERE, name)
        if check:
            try:
                with open(path, encoding='utf-8') as f:
                    if f.read() != text:
                        bad.append(name)
            except FileNotFoundError:
                bad.append(name)
        else:
            with open(path, 'w', encoding='utf-8') as f:
                f.write(text)
    if bad:
        sys.exit('stale: ' + ', '.join(bad))


if __name__ == '__main__':
    main()
