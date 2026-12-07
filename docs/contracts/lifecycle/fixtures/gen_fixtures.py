"""Generates every JSON file in docs/contracts/lifecycle/fixtures/ (../README.md, ../ipc.md, fixtures/README.md).

The functions below are the reference model of the rules in ../README.md and ../ipc.md: problem bounds and order,
the exit codes and the exit record, the reading of `launchctl list` and `launchctl print-disabled`, the reason a
service is not running, the actions offered per state, the state machine and its scenarios, the first-run step, the
login item's health, the login item's files (plist, Run value), the log tail and the "Copy details" text. The
expectations in the files come from them. Pure Python, no dependencies. Deterministic.

    .venv/bin/python docs/contracts/lifecycle/fixtures/gen_fixtures.py          # write
    .venv/bin/python docs/contracts/lifecycle/fixtures/gen_fixtures.py --check  # compare, exit 1 on a difference
"""
import json
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))

API_MAJOR = 1
APP_VERSION = '0.2.0'
OLD_VERSION = '0.1.0'
LABEL = 'dev.m80.m80d'
APP_ID = 'dev.m80.manager'
UID = 501
T0 = 1794528614000  # 2026-11-14, Unix ms

HOME = '/Users/me'
APP = '/Applications/MASS80 Manager.app'
M80D = APP + '/Contents/MacOS/m80d'
M80D_MOVED = HOME + '/Apps/MASS80 Manager.app/Contents/MacOS/m80d'
M80D_CARGO = HOME + '/.cargo/bin/m80d'
DATA = HOME + '/Library/Application Support/dev.m80.m80d'
CONFIG = DATA + '/config.toml'
SOCKET = DATA + '/m80d.sock'
LOCK = DATA + '/m80d.lock'
EXIT_RECORD = DATA + '/m80d.exit.json'
SESSION_PLIST = DATA + '/launchd/' + LABEL + '.plist'
LOGIN_PLIST = HOME + '/Library/LaunchAgents/' + LABEL + '.plist'
LOG = HOME + '/Library/Logs/m80d.log'
APP_STATE = HOME + '/Library/Application Support/' + APP_ID + '/lifecycle.json'

WIN_EXE = 'C:\\Users\\me\\AppData\\Local\\MASS80 Manager\\m80d.exe'
WIN_LOG = 'C:\\Users\\me\\AppData\\Local\\m80\\m80d.log'
RUN_KEY = 'HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run'
APPROVED_KEY = 'HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run'


def cut_utf8(s, n):
    """At most n bytes of UTF-8, cut at a character boundary."""
    b = s.encode('utf-8')
    if len(b) <= n:
        return s
    # Drops only an incomplete sequence at the end; a character that ends exactly at n bytes is kept.
    return b[:n].decode('utf-8', errors='ignore')


# ---- problems (README "Problems") ------------------------------------------------------------------------------

SEVERITY_RANK = {'error': 0, 'warning': 1, 'info': 2}
TITLE_MAX, DETAIL_MAX, LABEL_MAX, MAX_SET = 64, 256, 32, 32


def problem(pid, severity, title, detail, since_ms, action=None):
    p = {'id': pid, 'severity': severity, 'title': cut_utf8(title, TITLE_MAX),
         'detail': cut_utf8(detail, DETAIL_MAX), 'since_ms': since_ms, 'feature': pid.split('.')[0]}
    if action is not None:
        a = dict(action)
        a['label'] = cut_utf8(a['label'], LABEL_MAX)
        p['action'] = a
    return p


def sort_problems(ps):
    """Severity (error, warning, info), then newest first, then id."""
    return sorted(ps, key=lambda p: (SEVERITY_RANK[p['severity']], -p['since_ms'], p['id']))


def open_page(page, label):
    return {'kind': 'open', 'target': page, 'label': label}


# The allocation record (README "Problem ids"): id, severity, owner feature, lane, example. The wording is the
# design's (README "Problem wording", 2026-11-15), the `service.log_file` and `link.*` examples with the code that is
# tested against them (wording-host); the `fw.*` examples are the fw-update contract's (below).
PROBLEMS = [
    ('service.log_file', 'warning', 'lifecycle', 'lifecycle-host',
     problem('service.log_file', 'warning', 'The MASS80 service cannot write its log file',
             LOG + ': Permission denied (os error 13). Nothing is logged until the file can be written.', T0 + 1000)),
    ('link.port_busy', 'error', 'lifecycle', 'lifecycle-problems',
     problem('link.port_busy', 'error', 'Another program is using the keyboard’s port',
             '/dev/cu.usbmodem1101 is open in another program, such as a serial monitor or a flashing tool. '
             'Close that program and the keyboard connects by itself.', T0 + 5000)),
    ('link.port_denied', 'error', 'lifecycle', 'lifecycle-problems',
     problem('link.port_denied', 'error', 'No permission to open the keyboard’s port',
             '/dev/ttyACM0: permission denied. On Linux, add your user to the dialout group and log in again.',
             T0 + 5000)),
    ('link.incompatible', 'error', 'lifecycle', 'lifecycle-problems',
     problem('link.incompatible', 'error', 'The keyboard’s firmware is newer than this app',
             'The keyboard speaks protocol 2; this app speaks protocol 1. Update MASS80 Manager.', T0 + 6000,
             open_page('device', 'Open Device'))),
    ('devices.safe_mode', 'warning', 'devices', 'gaps1-core-host',
     problem('devices.safe_mode', 'warning', 'The keyboard is in safe mode or flash mode',
             "Only its own USB port is present (303a:1001), not the normal one. Device shows the ways out.",
             T0 + 7000, open_page('device', 'Open Device'))),
    ('time.sync_refused', 'warning', 'time', 'gaps1-core-host',
     problem('time.sync_refused', 'warning', 'The keyboard did not accept the time',
             'The keyboard answered: bad payload (2): tz_min out of range.', T0 + 8000,
             {'kind': 'call', 'target': 'time.sync', 'params': {}, 'label': 'Try again'})),
    ('files.no_card', 'warning', 'files', 'gaps1-files-host',
     problem('files.no_card', 'warning', 'No SD card in the keyboard',
             'Wallpapers, files and plugins need a card. Insert one; nothing else is needed.', T0 + 9000,
             open_page('files', 'Open Files'))),
    ('files.card_full', 'warning', 'files', 'gaps1-files-host',
     problem('files.card_full', 'warning', 'The keyboard’s SD card is almost full',
             '12.0 MB free of 31.9 GB. Delete files you no longer need.', T0 + 9000,
             open_page('files', 'Open Files'))),
    ('profile.sync_failed', 'error', 'profile', 'gaps1-activity-host',
     problem('profile.sync_failed', 'error', 'The keyboard did not take this computer’s settings',
             'the keyboard has no SD card', T0 + 10000, open_page('computers', 'Open Computers'))),
    ('stats.disabled', 'info', 'stats', 'gaps1-stats-host',
     problem('stats.disabled', 'info', 'Stats are turned off',
             '[stats] enabled = false in ' + CONFIG + ', so the keyboard shows no live stats.', T0)),
    # allocated by the maintainer for the fw-update contract (its pre-commit FU-P4); the examples equal
    # docs/contracts/fw-update/fixtures/problem_cases.json "examples" (fw.unconfirmed: its `unconfirmed` detail)
    ('fw.recovery', 'error', 'fw', 'fw-host',
     problem('fw.recovery', 'error', 'The keyboard’s firmware needs to be written again',
             'An update was interrupted while writing. The keyboard cannot start until the firmware is written '
             'again. Nothing else on it was changed.', 1794736828100, open_page('device', 'Open Device'))),
    ('fw.unconfirmed', 'warning', 'fw', 'fw-host',
     problem('fw.unconfirmed', 'warning', 'The new firmware did not finish starting',
             'm80fw 0.3.0 restarted by itself. You can put back m80fw 0.2.0 on the Device page.', 1794736861000,
             open_page('device', 'Open Device'))),
]


def problems_examples():
    return {pid: ex for pid, _sev, _feat, _lane, ex in PROBLEMS}


def problems_allocation():
    return [{'id': pid, 'severity': sev, 'feature': feat, 'lane': lane} for pid, sev, feat, lane, _ex in PROBLEMS]


def problems_order():
    ex = problems_examples()
    inp = [ex['stats.disabled'], ex['files.card_full'], ex['link.port_busy'], ex['time.sync_refused'],
           ex['profile.sync_failed'], ex['devices.safe_mode']]
    return {'input': inp, 'sorted_ids': [p['id'] for p in sort_problems(inp)]}


def problems_bounds():
    long_title = 'The keyboard\u2019s SD card is almost full and wallpapers can no longer be added'
    long_detail = ('\u00e9' * 200) + ' end'
    cases = []
    for name, t, d in [('fits', 'No SD card in the keyboard', 'Insert one.'),
                       ('title_cut', long_title, ''),
                       ('detail_cut_at_char', 'x', long_detail),
                       ('empty_detail', 'The keyboard did not accept the time', '')]:
        cases.append({'name': name, 'title_in': t, 'detail_in': d,
                      'title_out': cut_utf8(t, TITLE_MAX), 'detail_out': cut_utf8(d, DETAIL_MAX)})
    return {'title_max_bytes': TITLE_MAX, 'detail_max_bytes': DETAIL_MAX, 'label_max_bytes': LABEL_MAX,
            'max_set': MAX_SET, 'cases': cases}


def activity_problem_entries():
    ex = problems_examples()
    p = ex['link.port_busy']
    return [
        {'id': 70, 't_ms': p['since_ms'], 'kind': 'problem', 'title': p['title'],
         'detail': cut_utf8(p['detail'], 128),
         'data': {'event': 'set', 'id': p['id'], 'severity': p['severity'], 'feature': p['feature']}},
        # a cleared entry keeps the problem's own title; its detail reads "Resolved" (README "Problems and activity")
        {'id': 71, 't_ms': p['since_ms'] + 42000, 'kind': 'problem', 'title': p['title'],
         'detail': 'Resolved', 'data': {'event': 'cleared', 'id': p['id'], 'severity': p['severity'],
                                        'feature': p['feature']}},
    ]


# ---- exit codes and the exit record (README "How m80d ends") ---------------------------------------------------

EXIT_CODES = [
    (0, 'stopped', 'SIGTERM, SIGINT (Ctrl-C) or service.stop: a normal stop'),
    (1, 'failed', 'any other failure before the service runs (runtime, endpoint, lock file I/O)'),
    (2, 'usage', 'the command line is not understood'),
    (3, 'already_running', 'another m80d holds the instance lock'),
    (4, 'config_invalid', 'config.toml cannot be read or is invalid (also an invalid --endpoint)'),
    (5, 'socket', 'the IPC socket or pipe cannot be created'),
    (101, 'panic', 'a panic on the main thread (the panic hook writes the record first)'),
]
CODE_REASON = {c: r for c, r, _ in EXIT_CODES}


def exit_record(pid, code, message, started_ms, ended_ms, file=None, line=None, holder_pid=None, version=APP_VERSION):
    return {'v': 1, 'pid': pid, 'version': version, 'started_ms': started_ms, 'ended_ms': ended_ms, 'code': code,
            'reason': CODE_REASON[code], 'message': cut_utf8(message, 2048), 'file': file, 'line': line,
            'holder_pid': holder_pid}


TOML_ERR = ('invalid config ' + CONFIG + ': TOML parse error at line 3, column 9\n  |\n3 | level = \n  |         ^\n'
            'string values must be quoted, expected literal string\n')

EXIT_RECORDS = {
    'exit_record_config_invalid.json': exit_record(4242, 4, TOML_ERR.rstrip('\n'), T0, T0 + 12, CONFIG, 3),
    'exit_record_already_running.json': exit_record(
        4243, 3, 'another m80d instance is already running (pid 4100) (lock ' + LOCK + ')', T0, T0 + 9,
        holder_pid=4100),
    'exit_record_socket.json': exit_record(
        4244, 5, 'cannot listen on ' + SOCKET + ': Permission denied (os error 13)', T0, T0 + 30),
    'exit_record_panic.json': exit_record(
        4245, 101, "panic: index out of bounds: the len is 0 but the index is 0 at "
                   "crates/m80d/src/features/stats/source/gpu.rs:211:17", T0, T0 + 3600000),
    'exit_record_stopped.json': exit_record(4246, 0, 'stopped on request (service.stop)', T0, T0 + 7200000),
}


# ---- launchctl (README "Reading launchd") ----------------------------------------------------------------------

def parse_launchctl_list(stdout, label=LABEL):
    """`launchctl list`: three columns PID, Status, Label. PID "-" = not running. Status: the last exit status;
    a negative number is the negated signal (launchctl(1))."""
    for line in stdout.splitlines()[1:]:
        cols = line.split('\t')
        if len(cols) != 3 or cols[2] != label:
            continue
        pid = None if cols[0] == '-' else int(cols[0])
        st = cols[1]
        if st == '-':
            last = None
        else:
            n = int(st)
            last = {'signal': -n} if n < 0 else {'code': n}
        return {'label': label, 'loaded': True, 'pid': pid, 'last_exit': last}
    return {'label': label, 'loaded': False, 'pid': None, 'last_exit': None}


def parse_print_disabled(stdout, label=LABEL):
    """`launchctl print-disabled gui/<uid>`: the "disabled services" block; `=> disabled` or `=> true` means
    disabled (both forms are seen across macOS versions); absent means enabled."""
    inside = False
    for raw in stdout.splitlines():
        line = raw.strip()
        if line.startswith('disabled services = {'):
            inside = True
            continue
        if inside and line == '}':
            inside = False
            continue
        if inside and line.startswith('"' + label + '"'):
            value = line.split('=>', 1)[1].strip()
            return value in ('disabled', 'true')
    return False


LIST_HEAD = 'PID\tStatus\tLabel\n'
LIST_CASES = [
    ('running', LIST_HEAD + '-\t0\tcom.apple.SafariHistoryServiceAgent\n51515\t0\tdev.m80.m80d\n'),
    ('running_after_crash', LIST_HEAD + '51990\t-11\tdev.m80.m80d\n'),
    ('exited_config', LIST_HEAD + '-\t4\tdev.m80.m80d\n'),
    ('crashed_segv', LIST_HEAD + '-\t-11\tdev.m80.m80d\n'),
    ('killed', LIST_HEAD + '-\t-9\tdev.m80.m80d\n'),
    ('program_missing', LIST_HEAD + '-\t78\tdev.m80.m80d\n'),
    ('never_ran', LIST_HEAD + '-\t-\tdev.m80.m80d\n'),
    ('not_loaded', LIST_HEAD + '-\t0\tcom.apple.SafariHistoryServiceAgent\n'),
    ('similar_label_only', LIST_HEAD + '600\t0\tdev.m80.m80d.helper\n'),
]
DISABLED_CASES = [
    ('enabled_word', 'disabled services = {\n\t"com.apple.ScreenReaderUIServer" => disabled\n\t"dev.m80.m80d" => '
                     'enabled\n}\n\nlogin item associations = {\n}\n'),
    ('disabled_word', 'disabled services = {\n\t"dev.m80.m80d" => disabled\n}\n'),
    ('disabled_true', 'disabled services = {\n\t"dev.m80.m80d" => true\n}\n'),
    ('enabled_false', 'disabled services = {\n\t"dev.m80.m80d" => false\n}\n'),
    ('absent', 'disabled services = {\n\t"com.apple.ScreenReaderUIServer" => disabled\n}\n'),
]


def launchctl_cases():
    return {'label': LABEL,
            'list': [{'name': n, 'stdout': s, 'parsed': parse_launchctl_list(s)} for n, s in LIST_CASES],
            'print_disabled': [{'name': n, 'stdout': s, 'disabled': parse_print_disabled(s)}
                               for n, s in DISABLED_CASES]}


# ---- reasons (README "Why it is not running") ------------------------------------------------------------------

UNIX_SIGNALS = {
    'macos': {1: 'SIGHUP', 2: 'SIGINT', 3: 'SIGQUIT', 4: 'SIGILL', 5: 'SIGTRAP', 6: 'SIGABRT', 8: 'SIGFPE',
              9: 'SIGKILL', 10: 'SIGBUS', 11: 'SIGSEGV', 12: 'SIGSYS', 13: 'SIGPIPE', 15: 'SIGTERM'},
    'linux': {1: 'SIGHUP', 2: 'SIGINT', 3: 'SIGQUIT', 4: 'SIGILL', 5: 'SIGTRAP', 6: 'SIGABRT', 7: 'SIGBUS',
              8: 'SIGFPE', 9: 'SIGKILL', 11: 'SIGSEGV', 13: 'SIGPIPE', 15: 'SIGTERM', 31: 'SIGSYS'},
}
CRASH_SIGNALS = {'SIGILL', 'SIGTRAP', 'SIGABRT', 'SIGFPE', 'SIGBUS', 'SIGSEGV', 'SIGSYS'}
WINDOWS_CRASHES = {0xC0000005: 'access violation', 0xC00000FD: 'stack overflow',
                   0xC0000409: 'stack buffer overrun', 0xC000001D: 'illegal instruction'}

# The design's sentences (README "Reason kinds", 2026-11-15; `design/screens/desktop/states.md` "Reason sentences"):
# no signal name or exit code in the sentence (the details view gives them from `exit`); `wrong_api` by direction.
# `host/ui/src-tauri/src/lifecycle/reason.rs` `text` holds the same templates.
TEXT = {
    'not_found': 'This app’s copy of the service is missing. Reinstall MASS80 Manager.',
    'spawn_failed': 'The service could not be started: {error}.',
    'spawn_failed_launchd': 'macOS could not run the service’s program.',
    'no_answer': 'The service started but did not answer within 10 seconds.',
    'already_running': 'Another copy of the service is already running (process {pid}).',
    'already_running_nopid': 'Another copy of the service is already running.',
    'config_invalid': 'The service’s configuration file has a mistake on line {line}.',
    'config_invalid_noline': 'The service’s configuration file could not be used.',
    'socket': 'The service could not open its connection for apps.',
    'failed': 'The service stopped while starting.',
    'usage': 'The service was started with options it does not understand.',
    'panic': 'The service hit an internal error and stopped.',
    'crashed': 'The service crashed.',
    'killed': 'The service was force-quit by the system or another program.',
    'terminated': 'The service was ended by the system or another program.',
    'exited': 'The service ended with error code {code}.',
    'stopped': 'The service was stopped outside the app.',
    'stopped_by_user': 'You stopped the service.',
    'unknown': 'The service stopped without saying why.',
    'wrong_api': 'The running service (version {version}) is newer than this app works with.',
    'wrong_api_older': 'The running service (version {version}) is older than this app works with.',
    'not_responding': 'The service is running but has stopped answering.',
}


def reason(kind, text, source, detail=None, exit=None, file=None, line=None):
    return {'kind': kind, 'text': text, 'detail': None if detail is None else cut_utf8(detail, 2048), 'file': file,
            'line': line, 'exit': exit, 'source': source}


def from_record(r):
    k = r['reason']
    ex = {'code': r['code']}
    if k == 'already_running':
        t = TEXT['already_running'].format(pid=r['holder_pid']) if r['holder_pid'] else TEXT['already_running_nopid']
    elif k == 'config_invalid':
        t = TEXT['config_invalid'].format(line=r['line']) if r['line'] else TEXT['config_invalid_noline']
    else:
        t = TEXT[k]
    return reason(k, t, 'exit_record', r['message'], ex, r['file'], r['line'])


def from_status(platform, phase, st, source):
    """`st`: {"code": n} or {"signal": n}. `phase`: "start" (never confirmed) or "run" (was confirmed)."""
    if 'signal' in st:
        n = st['signal']
        name = UNIX_SIGNALS.get(platform, {}).get(n, 'signal %d' % n)
        ex = {'signal': n, 'name': name}
        if name in CRASH_SIGNALS:
            return reason('crashed', TEXT['crashed'], source, exit=ex)
        if name == 'SIGKILL':
            return reason('killed', TEXT['killed'], source, exit=ex)
        return reason('terminated', TEXT['terminated'], source, exit=ex)
    code = st['code']
    if platform == 'windows' and code >= 0xC0000000:
        name = WINDOWS_CRASHES.get(code, 'exception 0x%08X' % code)
        return reason('crashed', TEXT['crashed'], source, exit={'code': code, 'name': name})
    ex = {'code': code}
    if platform == 'macos' and source == 'launchd' and code == 78:
        return reason('spawn_failed', TEXT['spawn_failed_launchd'], source, exit=ex)
    if code == 0:
        return reason('stopped', TEXT['stopped'], source, exit=ex)
    if code == 101:
        return reason('panic', TEXT['panic'], source, exit=ex)
    if phase == 'start' and code in CODE_REASON:
        k = CODE_REASON[code]
        t = {'already_running': TEXT['already_running_nopid'],
             'config_invalid': TEXT['config_invalid_noline']}.get(k, TEXT.get(k))
        return reason(k, t, source, exit=ex)
    return reason('exited', TEXT['exited'].format(code=code), source, exit=ex)


def record_matches(case):
    r = case.get('exit_record')
    if r is None:
        return False
    if case.get('known_pid') is not None:
        return r['pid'] == case['known_pid']
    return case.get('attempt_ms') is not None and r['ended_ms'] >= case['attempt_ms'] - 1000


def classify(case):
    """README "Why it is not running", in this order."""
    if not case.get('m80d_found', True):
        return reason('not_found', TEXT['not_found'], 'app')
    if case.get('spawn_error'):
        return reason('spawn_failed', TEXT['spawn_failed'].format(error=case['spawn_error']), 'app')
    if case.get('cause') == 'app_stop':
        return reason('stopped_by_user', TEXT['stopped_by_user'], 'app')
    if record_matches(case):
        return from_record(case['exit_record'])
    if case.get('process'):
        return from_status(case['platform'], case['phase'], case['process'], 'process')
    ld = case.get('launchd')
    if ld and ld.get('last_exit') and ld.get('pid') is None:
        return from_status(case['platform'], case['phase'], ld['last_exit'], 'launchd')
    cfg = case.get('config')
    if cfg and not cfg['ok']:
        t = TEXT['config_invalid'].format(line=cfg['line']) if cfg.get('line') else TEXT['config_invalid_noline']
        return reason('config_invalid', t, 'diagnose', cfg['error'], None, cfg['path'], cfg.get('line'))
    if case.get('timed_out'):
        alive = case.get('alive_pid')
        detail = None
        if alive:
            detail = ('It runs as process %d but does not answer at %s. Check [ipc] path in %s.'
                      % (alive, SOCKET, CONFIG))
        return reason('no_answer', TEXT['no_answer'], 'app', detail)
    return reason('unknown', TEXT['unknown'], 'app')


CFG_BAD = {'path': CONFIG, 'ok': False, 'error': TOML_ERR.rstrip('\n'), 'line': 3}
REASON_CASES = [
    {'name': 'config_invalid_record', 'platform': 'macos', 'phase': 'start', 'known_pid': None,
     'attempt_ms': T0, 'exit_record': EXIT_RECORDS['exit_record_config_invalid.json'],
     'launchd': {'loaded': True, 'pid': None, 'last_exit': {'code': 4}}},
    {'name': 'already_running_record', 'platform': 'macos', 'phase': 'start', 'known_pid': 4243,
     'exit_record': EXIT_RECORDS['exit_record_already_running.json']},
    {'name': 'socket_record', 'platform': 'linux', 'phase': 'start', 'known_pid': 4244,
     'exit_record': EXIT_RECORDS['exit_record_socket.json'], 'process': {'code': 5}},
    {'name': 'panic_record', 'platform': 'macos', 'phase': 'run', 'known_pid': 4245,
     'exit_record': EXIT_RECORDS['exit_record_panic.json']},
    {'name': 'stopped_outside_app', 'platform': 'macos', 'phase': 'run', 'known_pid': 4246,
     'exit_record': EXIT_RECORDS['exit_record_stopped.json'],
     'launchd': {'loaded': True, 'pid': None, 'last_exit': {'code': 0}}},
    {'name': 'stale_record_then_segv', 'platform': 'macos', 'phase': 'run', 'known_pid': 51515,
     'exit_record': EXIT_RECORDS['exit_record_stopped.json'],
     'launchd': {'loaded': True, 'pid': None, 'last_exit': {'signal': 11}}},
    {'name': 'launchd_sigkill', 'platform': 'macos', 'phase': 'run', 'known_pid': 51515,
     'launchd': {'loaded': True, 'pid': None, 'last_exit': {'signal': 9}}},
    {'name': 'launchd_sigterm_no_record', 'platform': 'macos', 'phase': 'run', 'known_pid': 51515,
     'launchd': {'loaded': True, 'pid': None, 'last_exit': {'signal': 15}}},
    {'name': 'launchd_status_7_while_running', 'platform': 'macos', 'phase': 'run', 'known_pid': 51515,
     'launchd': {'loaded': True, 'pid': None, 'last_exit': {'code': 7}}},
    {'name': 'launchd_cannot_run_program', 'platform': 'macos', 'phase': 'start', 'attempt_ms': T0,
     'launchd': {'loaded': True, 'pid': None, 'last_exit': {'code': 78}}},
    {'name': 'child_code_4_without_record', 'platform': 'linux', 'phase': 'start', 'known_pid': 7000,
     'process': {'code': 4}},
    {'name': 'child_code_4_while_running', 'platform': 'linux', 'phase': 'run', 'known_pid': 7000,
     'process': {'code': 4}},
    {'name': 'linux_sigbus', 'platform': 'linux', 'phase': 'run', 'known_pid': 7000, 'process': {'signal': 7}},
    {'name': 'windows_access_violation', 'platform': 'windows', 'phase': 'run', 'known_pid': 9000,
     'process': {'code': 0xC0000005}},
    {'name': 'windows_taskkill', 'platform': 'windows', 'phase': 'run', 'known_pid': 9000, 'process': {'code': 1}},
    {'name': 'app_stop', 'platform': 'macos', 'phase': 'run', 'known_pid': 51515, 'cause': 'app_stop',
     'exit_record': EXIT_RECORDS['exit_record_stopped.json']},
    {'name': 'not_found', 'platform': 'macos', 'phase': 'start', 'm80d_found': False},
    {'name': 'spawn_permission', 'platform': 'linux', 'phase': 'start',
     'spawn_error': 'Permission denied (os error 13)'},
    {'name': 'config_from_diagnose', 'platform': 'windows', 'phase': 'start', 'attempt_ms': T0, 'config': CFG_BAD},
    {'name': 'no_answer_alive', 'platform': 'macos', 'phase': 'start', 'attempt_ms': T0, 'timed_out': True,
     'alive_pid': 4300, 'launchd': {'loaded': True, 'pid': 4300, 'last_exit': {'code': 0}}},
    {'name': 'no_answer', 'platform': 'linux', 'phase': 'start', 'attempt_ms': T0, 'timed_out': True},
    {'name': 'unknown', 'platform': 'linux', 'phase': 'run', 'known_pid': 7000},
]


def reason_cases():
    out = []
    for c in REASON_CASES:
        inp = {k: v for k, v in c.items() if k != 'name'}
        out.append({'name': c['name'], 'input': inp, 'reason': classify(c)})
    return {'signals': UNIX_SIGNALS, 'crash_signals': sorted(CRASH_SIGNALS),
            'windows_crashes': {('0x%08X' % k): v for k, v in sorted(WINDOWS_CRASHES.items())},
            'texts': TEXT, 'cases': out}


# ---- actions and the lifecycle state (README "Service states") -------------------------------------------------

ACTION_ORDER = ['start', 'restart', 'stop', 'show_config', 'open_logs', 'copy_details']
STATES = ['checking', 'starting', 'running', 'not_responding', 'stopped', 'failed_to_start', 'crashed', 'restarting',
          'wrong_version']


def actions(state, managed, reason_kind=None, log=True, config=True, stopping=False):
    own = managed in ('login_item', 'app')
    a = set()
    if state in ('stopped', 'failed_to_start', 'crashed'):
        a.add('start')
    if state in ('running', 'not_responding') and own:
        a |= {'restart', 'stop'}
    if state == 'wrong_version' and own:
        a.add('restart')
    if state == 'failed_to_start' and reason_kind == 'config_invalid' and config:
        a.add('show_config')
    if state not in ('checking', 'starting', 'restarting'):
        a.add('copy_details')
        if log:
            a.add('open_logs')
    if stopping:
        a -= {'start', 'restart', 'stop'}
    return [x for x in ACTION_ORDER if x in a]


def actions_table():
    rows = []
    for s in STATES:
        managed = ('login_item', 'app', 'elsewhere') if s in ('running', 'not_responding', 'wrong_version') else (None,)
        for m in managed:
            rows.append({'state': s, 'managed': m, 'log': True, 'actions': actions(s, m)})
    rows.append({'state': 'failed_to_start', 'managed': None, 'reason': 'config_invalid', 'log': True,
                 'actions': actions('failed_to_start', None, 'config_invalid')})
    rows.append({'state': 'stopped', 'managed': None, 'log': False, 'actions': actions('stopped', None, log=False)})
    rows.append({'state': 'running', 'managed': 'login_item', 'log': True, 'stopping': True,
                 'actions': actions('running', 'login_item', stopping=True)})
    return {'order': ACTION_ORDER, 'rows': rows}


APP_INFO = {'version': APP_VERSION, 'api_major': API_MAJOR, 'm80d': M80D, 'm80d_version': APP_VERSION,
            'platform': 'macos'}


def service_info(version=APP_VERSION, api=API_MAJOR, pid=51515, exe=M80D, started_by='login_item', uptime=2507):
    return {'version': version, 'api_major': api, 'pid': pid, 'exe': exe, 'started_by': started_by,
            'log_path': LOG, 'uptime_ms': uptime}


def lifecycle(state, since, managed=None, service=None, reason_=None, incident=None, recent=0, gave_up=False,
              notice=None, update=False, log=True, stopping=False, app=None):
    return {'state': state, 'since_ms': since, 'managed': managed, 'service': service, 'app': app or APP_INFO,
            'update': update, 'reason': reason_, 'incident': incident,
            'restarts': {'recent': recent, 'limit': 3, 'window_s': 60, 'gave_up': gave_up}, 'notice': notice,
            'stopping': stopping,
            'actions': actions(state, managed, reason_ and reason_['kind'], log=log, stopping=stopping)}


def r_case(name):
    for c in REASON_CASES:
        if c['name'] == name:
            return classify(c)
    raise KeyError(name)


def wrong_api_reason(version, theirs):
    """By direction: a service below this app's `API_MAJOR` is older (`wrong_api_older`), else newer."""
    key = 'wrong_api_older' if theirs < API_MAJOR else 'wrong_api'
    return reason('wrong_api', TEXT[key].format(version=version), 'app')


LIFECYCLES = {
    'checking': lifecycle('checking', T0),
    'starting': lifecycle('starting', T0 + 1000),
    'running': lifecycle('running', T0 + 1400, 'login_item', service_info()),
    'running_first_run': lifecycle('running', T0 + 1400, 'login_item', service_info(), notice='login_item_enabled'),
    'running_update': lifecycle('running', T0 + 1400, 'login_item', service_info(version=OLD_VERSION), update=True),
    'running_elsewhere': lifecycle('running', T0 + 1400, 'elsewhere',
                                   service_info(exe=M80D_CARGO, started_by='other', pid=6100)),
    'running_after_crash': lifecycle(
        'running', T0 + 61000, 'login_item', service_info(pid=51990, uptime=1200),
        incident={'at_ms': T0 + 60000, 'recovered': True, 'reason': r_case('stale_record_then_segv')}, recent=1),
    'not_responding': lifecycle('not_responding', T0 + 90000, 'login_item', service_info(),
                                reason(  # the app's own reason
                                    'not_responding', TEXT['not_responding'], 'app')),
    'stopped_by_user': lifecycle('stopped', T0 + 100000, None, service_info(), r_case('app_stop')),
    'failed_to_start_config': lifecycle('failed_to_start', T0 + 1200, None, None, r_case('config_invalid_record'),
                                        recent=1),
    'failed_to_start_not_found': lifecycle('failed_to_start', T0 + 50, None, None, r_case('not_found'), log=False,
                                           app=dict(APP_INFO, m80d=None, m80d_version=None)),
    'crashed_gave_up': lifecycle('crashed', T0 + 140000, None, service_info(pid=52200, uptime=900),
                                 r_case('stale_record_then_segv'), recent=3, gave_up=True),
    'restarting': lifecycle('restarting', T0 + 60000, 'login_item', service_info(),
                            incident={'at_ms': T0 + 60000, 'recovered': False,
                                      'reason': r_case('stale_record_then_segv')}, recent=1),
    'wrong_version_own': lifecycle('wrong_version', T0 + 1400, 'login_item',
                                   service_info(version='0.9.0', api=2), wrong_api_reason('0.9.0', 2)),
    'wrong_version_elsewhere': lifecycle('wrong_version', T0 + 1400, 'elsewhere',
                                         service_info(version='0.9.0', api=2, exe=M80D_CARGO, started_by='other',
                                                      pid=6100), wrong_api_reason('0.9.0', 2)),
}


# ---- state machine (README "Service states", "What moves between them") ----------------------------------------

TRANSITIONS = [
    ('checking', 'connected_ok', 'running', 'the handshake passed'),
    ('checking', 'connected_other_api', 'wrong_version', ''),
    ('checking', 'connect_failed', 'starting', 'the app starts the service itself'),
    ('checking', 'no_m80d', 'failed_to_start', 'reason not_found'),
    ('starting', 'connected_ok', 'running', ''),
    ('starting', 'connected_other_api', 'wrong_version', ''),
    ('starting', 'start_failed', 'failed_to_start', 'counted'),
    ('starting', 'confirm_timeout', 'failed_to_start', 'no answer within 10 s; counted'),
    ('running', 'probe_missed_twice', 'not_responding', ''),
    ('not_responding', 'probe_ok', 'running', ''),
    ('running', 'lost_own', 'restarting', 'an unexpected end of the app\'s own service; counted'),
    ('running', 'lost_own_limit', 'crashed', 'the third counted end within 60 s: the app gives up'),
    ('running', 'lost_elsewhere', 'crashed', 'a service started outside the app ended unexpectedly'),
    ('running', 'lost_stopped', 'stopped', 'a normal stop the app did not ask for (exit 0, record "stopped")'),
    ('running', 'stop_done', 'stopped', 'the app\'s Stop finished'),
    ('running', 'restart_requested', 'restarting', 'resets the count'),
    ('not_responding', 'lost_own', 'restarting', ''),
    ('not_responding', 'lost_own_limit', 'crashed', ''),
    ('not_responding', 'lost_elsewhere', 'crashed', ''),
    ('not_responding', 'lost_stopped', 'stopped', ''),
    ('not_responding', 'stop_done', 'stopped', ''),
    ('not_responding', 'restart_requested', 'restarting', 'resets the count'),
    ('restarting', 'connected_ok', 'running', ''),
    ('restarting', 'connected_other_api', 'wrong_version', ''),
    ('restarting', 'start_failed', 'failed_to_start', 'counted'),
    ('restarting', 'confirm_timeout', 'failed_to_start', 'counted'),
    ('wrong_version', 'restart_requested', 'restarting', 'own service only; resets the count'),
    ('wrong_version', 'lost_any', 'checking', 'the other service went away: the app starts its own'),
    ('stopped', 'start_requested', 'starting', ''),
    ('failed_to_start', 'start_requested', 'starting', 'resets the count'),
    ('crashed', 'start_requested', 'starting', 'resets the count'),
    ('stopped', 'connected_ok', 'running', 'something else started a service'),
    ('failed_to_start', 'connected_ok', 'running', 'launchd\'s own retry succeeded'),
    ('crashed', 'connected_ok', 'running', ''),
    ('stopped', 'connected_other_api', 'wrong_version', ''),
    ('failed_to_start', 'connected_other_api', 'wrong_version', ''),
    ('crashed', 'connected_other_api', 'wrong_version', ''),
    ('failed_to_start', 'ended_again', 'failed_to_start', 'launchd retried and it failed again; counted'),
    ('failed_to_start', 'ended_again_limit', 'failed_to_start', 'the third: the app gives up (bootout)'),
]
COUNTED = {'start_failed', 'confirm_timeout', 'lost_own', 'lost_own_limit', 'ended_again', 'ended_again_limit'}
# Start and Restart reset the count (README "Counted ends"; maintainer 2026-11-14, Restart added here)
RESETS = {'start_requested', 'restart_requested'}
WINDOW_S, LIMIT = 60, 3


def run_scenario(steps):
    table = {(f, e): t for f, e, t, _ in TRANSITIONS}
    state, ends, out = None, [], []
    for t, ev, expect in steps:
        if ev == 'boot':
            new = 'checking'
        else:
            key = (state, ev)
            assert key in table, 'no transition %r' % (key,)
            new = table[key]
        if ev in RESETS:
            ends = []
        if ev in COUNTED:
            ends = [x for x in ends if t - x < WINDOW_S] + [t]
            limit_event = ev in ('lost_own_limit', 'ended_again_limit')
            assert (len(ends) >= LIMIT) == limit_event, 'limit mismatch at %r %r (%d)' % (t, ev, len(ends))
        else:
            ends = [x for x in ends if t - x < WINDOW_S]
        gave_up = len(ends) >= LIMIT
        assert new == expect, 'expected %s after %s, got %s' % (expect, ev, new)
        state = new
        out.append({'t_s': t, 'event': ev, 'state': new, 'recent': len(ends), 'gave_up': gave_up})
    return out


SCENARIOS = {
    'app_start_running': [(0, 'boot', 'checking'), (0.2, 'connected_ok', 'running')],
    'app_start_autostart': [(0, 'boot', 'checking'), (1, 'connect_failed', 'starting'),
                            (1.6, 'connected_ok', 'running')],
    'app_start_config_invalid': [(0, 'boot', 'checking'), (1, 'connect_failed', 'starting'),
                                 (1.2, 'start_failed', 'failed_to_start'),
                                 (11.2, 'ended_again', 'failed_to_start'),
                                 (21.2, 'ended_again_limit', 'failed_to_start'),
                                 (40, 'start_requested', 'starting'), (40.5, 'connected_ok', 'running')],
    'crash_and_recover': [(0, 'boot', 'checking'), (0.2, 'connected_ok', 'running'),
                          (60, 'lost_own', 'restarting'), (61, 'connected_ok', 'running')],
    'crash_loop': [(0, 'boot', 'checking'), (0.2, 'connected_ok', 'running'), (10, 'lost_own', 'restarting'),
                   (11, 'connected_ok', 'running'), (30, 'lost_own', 'restarting'), (31, 'connected_ok', 'running'),
                   (50, 'lost_own_limit', 'crashed'), (120, 'start_requested', 'starting'),
                   (121, 'connected_ok', 'running')],
    'crashes_far_apart': [(0, 'boot', 'checking'), (0.2, 'connected_ok', 'running'), (10, 'lost_own', 'restarting'),
                          (11, 'connected_ok', 'running'), (50, 'lost_own', 'restarting'),
                          (51, 'connected_ok', 'running'), (80, 'lost_own', 'restarting'),
                          (81, 'connected_ok', 'running')],
    'stop_then_start': [(0, 'boot', 'checking'), (0.2, 'connected_ok', 'running'), (30, 'stop_done', 'stopped'),
                        (60, 'start_requested', 'starting'), (61, 'connected_ok', 'running')],
    'elsewhere_stopped_by_its_owner': [(0, 'boot', 'checking'), (0.2, 'connected_ok', 'running'),
                                       (30, 'lost_stopped', 'stopped')],
    'elsewhere_crashed': [(0, 'boot', 'checking'), (0.2, 'connected_ok', 'running'),
                          (30, 'lost_elsewhere', 'crashed')],
    'wrong_version_own_restart': [(0, 'boot', 'checking'), (0.2, 'connected_other_api', 'wrong_version'),
                                  (5, 'restart_requested', 'restarting'), (7, 'connected_ok', 'running')],
    'wrong_version_elsewhere_goes_away': [(0, 'boot', 'checking'), (0.2, 'connected_other_api', 'wrong_version'),
                                          (40, 'lost_any', 'checking'), (41, 'connect_failed', 'starting'),
                                          (42, 'connected_ok', 'running')],
    'not_responding_recovers': [(0, 'boot', 'checking'), (0.2, 'connected_ok', 'running'),
                                (30, 'probe_missed_twice', 'not_responding'), (35, 'probe_ok', 'running')],
    'not_responding_restart': [(0, 'boot', 'checking'), (0.2, 'connected_ok', 'running'),
                               (30, 'probe_missed_twice', 'not_responding'),
                               (40, 'restart_requested', 'restarting'), (43, 'connected_ok', 'running')],
    'restart_resets_the_count': [(0, 'boot', 'checking'), (0.2, 'connected_ok', 'running'),
                                 (10, 'lost_own', 'restarting'), (11, 'connected_ok', 'running'),
                                 (20, 'restart_requested', 'restarting'), (21, 'connected_ok', 'running')],
    'no_m80d': [(0, 'boot', 'checking'), (1, 'no_m80d', 'failed_to_start')],
    'no_answer': [(0, 'boot', 'checking'), (1, 'connect_failed', 'starting'),
                  (11, 'confirm_timeout', 'failed_to_start')],
}


def transitions_file():
    return {'states': STATES, 'counted_events': sorted(COUNTED), 'resetting_events': sorted(RESETS),
            'window_s': WINDOW_S, 'limit': LIMIT,
            'transitions': [{'from': f, 'event': e, 'to': t, 'note': n} for f, e, t, n in TRANSITIONS]}


def scenarios_file():
    return {name: run_scenario(steps) for name, steps in SCENARIOS.items()}


# ---- the login item (README "Start at login") ------------------------------------------------------------------

def xml_escape(s):
    return (s.replace('&', '&amp;').replace('<', '&lt;').replace('>', '&gt;').replace('"', '&quot;')
            .replace("'", '&apos;'))


def plist(args, log):
    """Exactly what `install::launchd::plist` writes after this contract (README "The plist")."""
    a = ''.join('\t\t<string>%s</string>\n' % xml_escape(x) for x in args)
    lg = xml_escape(log)
    return ('<?xml version="1.0" encoding="UTF-8"?>\n'
            '<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">\n'
            '<plist version="1.0">\n<dict>\n'
            '\t<key>Label</key>\n\t<string>%s</string>\n'
            '\t<key>AssociatedBundleIdentifiers</key>\n\t<array>\n\t\t<string>%s</string>\n\t</array>\n'
            '\t<key>ProgramArguments</key>\n\t<array>\n%s\t</array>\n'
            '\t<key>RunAtLoad</key>\n\t<true/>\n'
            '\t<key>KeepAlive</key>\n\t<dict>\n\t\t<key>SuccessfulExit</key>\n\t\t<false/>\n\t</dict>\n'
            '\t<key>ThrottleInterval</key>\n\t<integer>10</integer>\n'
            '\t<key>ProcessType</key>\n\t<string>Background</string>\n'
            '\t<key>StandardOutPath</key>\n\t<string>%s</string>\n'
            '\t<key>StandardErrorPath</key>\n\t<string>%s</string>\n'
            '</dict>\n</plist>\n') % (LABEL, APP_ID, a, lg, lg)


def quote_arg(a):
    if a and not any(c in a for c in ' \t"'):
        return a
    out, bs = '"', 0
    for c in a:
        if c == '\\':
            bs += 1
        elif c == '"':
            out += '\\' * (bs * 2 + 1) + '"'
            bs = 0
        else:
            out += '\\' * bs + c
            bs = 0
    return out + '\\' * (bs * 2) + '"'


LOGIN_ARGS = ['run', '--log-file', 'default', '--started-by', 'login-item']
SESSION_ARGS = ['run', '--log-file', 'default', '--started-by', 'app']


def login_item_files():
    return {
        'plist_login_item': {'path': LOGIN_PLIST, 'args': [M80D] + LOGIN_ARGS, 'log': LOG,
                             'text': plist([M80D] + LOGIN_ARGS, LOG)},
        'plist_session': {'path': SESSION_PLIST, 'args': [M80D] + SESSION_ARGS, 'log': LOG,
                          'text': plist([M80D] + SESSION_ARGS, LOG)},
        'plist_install_extra_args': {'path': LOGIN_PLIST,
                                     'args': [M80D] + LOGIN_ARGS + ['--endpoint', 'tcp://127.0.0.1:7880'],
                                     'log': LOG,
                                     'text': plist([M80D] + LOGIN_ARGS + ['--endpoint', 'tcp://127.0.0.1:7880'],
                                                   LOG)},
        'run_value': {'key': RUN_KEY, 'value': 'm80d', 'args': [WIN_EXE] + LOGIN_ARGS,
                      'command_line': ' '.join(quote_arg(x) for x in [WIN_EXE] + LOGIN_ARGS)},
    }


def login_item(health, program=None, platform='macos'):
    if platform == 'linux' or health == 'unsupported':
        return {'supported': False, 'enabled': False, 'path': None, 'program': None, 'health': 'unsupported',
                'mechanism': None}
    if health == 'unknown':
        return {'supported': True, 'enabled': False, 'path': None, 'program': None, 'health': 'unknown',
                'mechanism': None}
    path = LOGIN_PLIST if platform == 'macos' else RUN_KEY + '\\m80d'
    mech = 'launch_agent' if platform == 'macos' else 'run_key'
    return {'supported': True, 'enabled': health != 'off', 'path': path,
            'program': None if health == 'off' else program, 'health': health, 'mechanism': mech}


def health(case):
    """README "Health", in this order."""
    if case['platform'] == 'linux':
        return 'unsupported'
    if not case['item']:
        return 'off'
    if not case['program_exists']:
        return 'missing_program'
    if case['disabled']:
        return 'blocked'
    return 'ok' if case['program'] == case['exe'] else 'other_program'


HEALTH_CASES = [
    {'name': 'off', 'platform': 'macos', 'item': False},
    {'name': 'ok', 'platform': 'macos', 'item': True, 'program': M80D, 'program_exists': True, 'exe': M80D,
     'disabled': False},
    {'name': 'other_program', 'platform': 'macos', 'item': True, 'program': M80D_CARGO, 'program_exists': True,
     'exe': M80D, 'disabled': False},
    {'name': 'missing_program', 'platform': 'macos', 'item': True, 'program': M80D, 'program_exists': False,
     'exe': M80D_MOVED, 'disabled': True},
    {'name': 'blocked', 'platform': 'macos', 'item': True, 'program': M80D, 'program_exists': True, 'exe': M80D,
     'disabled': True},
    {'name': 'windows_blocked', 'platform': 'windows', 'item': True, 'program': WIN_EXE, 'program_exists': True,
     'exe': WIN_EXE, 'disabled': True, 'startup_approved_hex': '030000000000000000000000'},
    {'name': 'windows_ok', 'platform': 'windows', 'item': True, 'program': WIN_EXE, 'program_exists': True,
     'exe': WIN_EXE, 'disabled': False, 'startup_approved_hex': '020000000000000000000000'},
    {'name': 'linux', 'platform': 'linux', 'item': False},
]


def health_cases():
    out = []
    for c in HEALTH_CASES:
        h = health(c)
        item = login_item(h, c.get('program'), c['platform'])
        out.append({'name': c['name'], 'input': {k: v for k, v in c.items() if k != 'name'}, 'health': h,
                    'login_item': item})
    return {'cases': out}


# ---- first run (README "Start at login is on by default") ------------------------------------------------------

def state_file(first_run_ms, default, notice, ack_pid=None):
    return {'v': 1, 'first_run_ms': first_run_ms, 'login_item_default': default, 'notice': notice,
            'incident_ack_pid': ack_pid}


def first_run(case):
    """Returns the m80d commands run, the file after, and the notice."""
    cmds = []
    sf = case['state_file']
    if sf == 'valid' or sf == 'malformed':
        after = case['file'] if sf == 'valid' else state_file(None, 'unknown', None)
        cmds.append(['login-item', 'status', '--json'])
        notice = after['notice']
        if case['health'] == 'missing_program':
            cmds.append(['login-item', 'repair', '--json'])
            notice = 'login_item_repaired'
            after = dict(after, notice=notice)
        return {'commands': cmds, 'file_after': after, 'writes_file': sf == 'malformed' or notice != case.get(
            'file', {}).get('notice'), 'notice': notice}
    # absent: the marker first, then the login item
    if not case['write_ok']:
        return {'commands': [], 'file_after': None, 'writes_file': False, 'notice': None}
    cmds.append(['login-item', 'status', '--json'])
    h = case['health']
    if h == 'unsupported':
        res, notice = 'unsupported', None
    elif h == 'off':
        cmds.append(['login-item', 'on', '--json'])
        res, notice = ('enabled', 'login_item_enabled') if case.get('on_ok', True) else ('failed', None)
    elif h == 'missing_program':
        cmds.append(['login-item', 'repair', '--json'])
        res, notice = 'already_on', 'login_item_repaired'
    elif h == 'blocked':
        res, notice = 'blocked', None
    else:
        res, notice = 'already_on', None
    return {'commands': cmds, 'file_after': state_file(T0, res, notice), 'writes_file': True, 'notice': notice}


FIRST_RUN_CASES = [
    {'name': 'first_run_enables', 'state_file': 'absent', 'write_ok': True, 'health': 'off'},
    {'name': 'first_run_already_on', 'state_file': 'absent', 'write_ok': True, 'health': 'ok'},
    {'name': 'first_run_other_program', 'state_file': 'absent', 'write_ok': True, 'health': 'other_program'},
    {'name': 'first_run_blocked', 'state_file': 'absent', 'write_ok': True, 'health': 'blocked'},
    {'name': 'first_run_unsupported', 'state_file': 'absent', 'write_ok': True, 'health': 'unsupported'},
    {'name': 'first_run_on_fails', 'state_file': 'absent', 'write_ok': True, 'health': 'off', 'on_ok': False},
    {'name': 'first_run_cannot_write_marker', 'state_file': 'absent', 'write_ok': False, 'health': 'off'},
    {'name': 'later_run_user_turned_off', 'state_file': 'valid', 'health': 'off',
     'file': state_file(T0 - 86400000, 'enabled', None)},
    {'name': 'later_run_app_moved', 'state_file': 'valid', 'health': 'missing_program',
     'file': state_file(T0 - 86400000, 'enabled', None)},
    {'name': 'later_run_notice_still_pending', 'state_file': 'valid', 'health': 'ok',
     'file': state_file(T0 - 60000, 'enabled', 'login_item_enabled')},
    {'name': 'malformed_file_never_reenables', 'state_file': 'malformed', 'health': 'off'},
]


def first_run_cases():
    return {'path_macos': APP_STATE, 'cases': [dict(name=c['name'], input={k: v for k, v in c.items() if k != 'name'},
                                                     **first_run(c)) for c in FIRST_RUN_CASES]}


# ---- log tail (README "The log") -------------------------------------------------------------------------------

TAIL_MAX_BYTES, TAIL_MAX_LINE, TAIL_MAX_LINES = 262144, 2000, 500


def make_log(spec):
    nl = spec.get('newline', '\n')
    lines = [spec['line'].format(i=i) for i in range(spec['count'])]
    lines = [ln + '.' * max(0, spec.get('pad_to', 0) - len(ln)) for ln in lines]
    body = nl.join(lines)
    if spec.get('final_newline', True):
        body += nl
    return body.encode('utf-8')


def log_tail(data, n):
    n = max(0, min(n, TAIL_MAX_LINES))
    truncated = len(data) > TAIL_MAX_BYTES
    chunk = data[-TAIL_MAX_BYTES:]
    if truncated:
        cut = chunk.find(b'\n')
        chunk = chunk[cut + 1:] if cut >= 0 else b''
    text = chunk.decode('utf-8', errors='replace')
    lines = text.split('\n')
    if lines and lines[-1] == '':
        lines = lines[:-1]
    lines = [ln[:-1] if ln.endswith('\r') else ln for ln in lines]
    if len(lines) > n:
        truncated = True
        lines = lines[len(lines) - n:] if n else []
    lines = [cut_utf8(ln, TAIL_MAX_LINE) for ln in lines]
    return {'lines': lines, 'truncated': truncated}


LOG_CASES = [
    {'name': 'short', 'spec': {'line': '2026-11-14T10:00:0{i}Z INFO m80d: line {i}', 'count': 3}, 'lines': 200},
    {'name': 'more_lines_than_asked', 'spec': {'line': 'line {i:06d}', 'count': 600}, 'lines': 200},
    {'name': 'no_final_newline', 'spec': {'line': 'line {i}', 'count': 4, 'final_newline': False}, 'lines': 200},
    {'name': 'crlf', 'spec': {'line': 'line {i}', 'count': 3, 'newline': '\r\n'}, 'lines': 200},
    {'name': 'byte_limit', 'spec': {'line': 'line {i:06d} ', 'count': 3000, 'pad_to': 1000}, 'lines': 500},
    {'name': 'long_line', 'spec': {'line': '\u00e9' * 1500 + ' {i}', 'count': 2}, 'lines': 200},
    {'name': 'zero_lines', 'spec': {'line': 'line {i}', 'count': 3}, 'lines': 0},
    {'name': 'clamped_to_500', 'spec': {'line': 'line {i:06d}', 'count': 800}, 'lines': 9999},
]


def log_cases():
    out = []
    for c in LOG_CASES:
        data = make_log(c['spec'])
        r = log_tail(data, c['lines'])
        exp = {'count': len(r['lines']), 'first': r['lines'][0] if r['lines'] else None,
               'last': r['lines'][-1] if r['lines'] else None, 'truncated': r['truncated']}
        if len(r['lines']) <= 5:
            exp['lines'] = r['lines']
        out.append({'name': c['name'], 'spec': c['spec'], 'file_bytes': len(data), 'lines_requested': c['lines'],
                    'expected': exp})
    return {'max_bytes': TAIL_MAX_BYTES, 'max_line_bytes': TAIL_MAX_LINE, 'max_lines': TAIL_MAX_LINES,
            'cases': out}


# ---- m80d control subcommands (ipc.md "m80d's control subcommands") --------------------------------------------

def cli(argv, stdout_json, exit_code=0):
    return {'argv': argv, 'exit_code': exit_code, 'stdout_json': stdout_json}


def log_block(lines, exists=True, truncated=False, path=LOG):
    return {'path': path, 'exists': exists, 'lines': lines, 'truncated': truncated}


CFG_OK = {'path': CONFIG, 'ok': True, 'error': None, 'line': None}
LOG_LINES_CRASH = ['2026-11-14T10:01:00.112Z  INFO m80d: m80d starting version="0.2.0"',
                   '2026-11-14T10:01:00.420Z  INFO m80_link::supervisor: linked generation=1',
                   '2026-11-14T10:02:00.010Z ERROR m80d::features::lifecycle: panic: index out of bounds']


def diagnose(answering, launchd, record, config, log, lock_pid=None, alive=False, login=None, pid=None):
    return {'v': 1, 'version': APP_VERSION, 'exe': M80D, 'endpoint': SOCKET, 'answering': answering, 'pid': pid,
            'lock': {'path': LOCK, 'pid': lock_pid, 'alive': alive}, 'launchd': launchd, 'exit_record': record,
            'config': config, 'log': log, 'login_item': login or login_item('ok', M80D)}


def cli_files():
    li = login_item
    return {
        'cli_version.json': {'argv': ['--version'], 'exit_code': 0, 'stdout': 'm80d ' + APP_VERSION + '\n',
                             'version': APP_VERSION},
        'cli_login_item_status_off.json': cli(['login-item', 'status', '--json'], li('off')),
        'cli_login_item_status_ok.json': cli(['login-item', 'status', '--json'], li('ok', M80D)),
        'cli_login_item_status_other_program.json': cli(['login-item', 'status', '--json'],
                                                        li('other_program', M80D_CARGO)),
        'cli_login_item_status_missing_program.json': cli(['login-item', 'status', '--json'],
                                                          li('missing_program', M80D)),
        'cli_login_item_status_blocked.json': cli(['login-item', 'status', '--json'], li('blocked', M80D)),
        'cli_login_item_status_unsupported.json': cli(['login-item', 'status', '--json'],
                                                      li('unsupported', platform='linux')),
        'cli_login_item_status_windows.json': cli(['login-item', 'status', '--json'],
                                                  li('ok', WIN_EXE, platform='windows')),
        'cli_login_item_on.json': cli(['login-item', 'on', '--json'], li('ok', M80D)),
        'cli_login_item_off.json': cli(['login-item', 'off', '--json'], li('off')),
        'cli_login_item_repair.json': cli(['login-item', 'repair', '--json'], li('ok', M80D_MOVED)),
        'cli_login_item_error.json': cli(['login-item', 'on', '--json'], {'error': {
            'kind': 'io', 'message': LOGIN_PLIST + ': Permission denied (os error 13)'}}, 1),
        'cli_start_login_item.json': cli(['start', '--json'], {'how': 'login_item', 'pid': None, 'repaired': False}),
        'cli_start_repaired.json': cli(['start', '--json'], {'how': 'login_item', 'pid': None, 'repaired': True}),
        'cli_start_session.json': cli(['start', '--json'], {'how': 'session', 'pid': None, 'repaired': False}),
        'cli_start_spawned.json': cli(['start', '--json'], {'how': 'spawned', 'pid': 7000, 'repaired': False}),
        'cli_start_already_running.json': cli(['start', '--json'],
                                              {'how': 'already_running', 'pid': 51515, 'repaired': False}),
        'cli_start_not_answering_error.json': cli(['start', '--json'], {'error': {
            'kind': 'not_answering', 'message': 'the service runs (pid 4300) but does not answer at ' + SOCKET}}, 1),
        'cli_stop_ipc.json': cli(['stop', '--json'], {'how': 'ipc', 'pid': 51515}),
        'cli_stop_launchd.json': cli(['stop', '--json'], {'how': 'launchd', 'pid': 51515}),
        'cli_stop_signal.json': cli(['stop', '--json'], {'how': 'signal', 'pid': 7000}),
        'cli_stop_not_running.json': cli(['stop', '--json'], {'how': 'not_running', 'pid': None}),
        'cli_diagnose_running.json': cli(['diagnose', '--json', '--log-lines', '0'], diagnose(
            True, {'label': LABEL, 'loaded': True, 'pid': 51515, 'last_exit': {'code': 0}}, None, CFG_OK,
            log_block([], truncated=True), 51515, True, pid=51515)),
        'cli_diagnose_config_invalid.json': cli(['diagnose', '--json', '--log-lines', '20'], diagnose(
            False, {'label': LABEL, 'loaded': True, 'pid': None, 'last_exit': {'code': 4}},
            EXIT_RECORDS['exit_record_config_invalid.json'], CFG_BAD,
            log_block(['m80d: ' + TOML_ERR.splitlines()[0]] + TOML_ERR.splitlines()[1:]), 4242, False)),
        'cli_diagnose_crashed.json': cli(['diagnose', '--json', '--log-lines', '20'], diagnose(
            False, {'label': LABEL, 'loaded': True, 'pid': None, 'last_exit': {'signal': 11}},
            EXIT_RECORDS['exit_record_stopped.json'], CFG_OK, log_block(LOG_LINES_CRASH), 51515, False)),
        'cli_diagnose_already_running.json': cli(['diagnose', '--json', '--log-lines', '20'], diagnose(
            False, None, EXIT_RECORDS['exit_record_already_running.json'], CFG_OK,
            log_block(['m80d: another m80d instance is already running (pid 4100) (lock ' + LOCK + ')']), 4100,
            True)),
    }


LAUNCHD_COMMANDS = {
    'start_with_login_item': {
        'given': {'answering': False, 'launchd_pid': None, 'health': 'ok'},
        'argv': [['launchctl', 'list'],
                 ['launchctl', 'bootout', 'gui/%d/%s' % (UID, LABEL)],
                 ['launchctl', 'bootstrap', 'gui/%d' % UID, LOGIN_PLIST]],
        'ignore_errors': [False, True, False], 'result': {'how': 'login_item', 'pid': None, 'repaired': False}},
    'start_repairs_missing_program': {
        'given': {'answering': False, 'launchd_pid': None, 'health': 'missing_program'},
        'writes': [LOGIN_PLIST],
        'argv': [['launchctl', 'list'],
                 ['launchctl', 'bootout', 'gui/%d/%s' % (UID, LABEL)],
                 ['launchctl', 'bootstrap', 'gui/%d' % UID, LOGIN_PLIST]],
        'ignore_errors': [False, True, False], 'result': {'how': 'login_item', 'pid': None, 'repaired': True}},
    'start_without_login_item': {
        'given': {'answering': False, 'launchd_pid': None, 'health': 'off'},
        'writes': [SESSION_PLIST],
        'argv': [['launchctl', 'list'],
                 ['launchctl', 'bootout', 'gui/%d/%s' % (UID, LABEL)],
                 ['launchctl', 'bootstrap', 'gui/%d' % UID, SESSION_PLIST]],
        'ignore_errors': [False, True, False], 'result': {'how': 'session', 'pid': None, 'repaired': False}},
    'start_bootstrap_refused_falls_back_to_spawn': {
        'given': {'answering': False, 'launchd_pid': None, 'health': 'off',
                  'bootstrap_exit': 125,
                  'bootstrap_stderr': 'Bootstrap failed: 125: Domain does not support specified action\n'},
        'writes': [SESSION_PLIST],
        'argv': [['launchctl', 'list'],
                 ['launchctl', 'bootout', 'gui/%d/%s' % (UID, LABEL)],
                 ['launchctl', 'bootstrap', 'gui/%d' % UID, SESSION_PLIST]],
        'spawn': [M80D] + SESSION_ARGS,
        'ignore_errors': [False, True, False], 'result': {'how': 'spawned', 'pid': 7000, 'repaired': False}},
    'start_blocked_item_falls_back': {
        'given': {'answering': False, 'launchd_pid': None, 'health': 'blocked',
                  'bootstrap_exit': 5, 'bootstrap_stderr': 'Bootstrap failed: 5: Input/output error\n'},
        'writes': [SESSION_PLIST],
        'argv': [['launchctl', 'list'],
                 ['launchctl', 'bootout', 'gui/%d/%s' % (UID, LABEL)],
                 ['launchctl', 'bootstrap', 'gui/%d' % UID, LOGIN_PLIST],
                 ['launchctl', 'bootstrap', 'gui/%d' % UID, SESSION_PLIST]],
        'spawn': [M80D] + SESSION_ARGS,
        'ignore_errors': [False, True, False, False],
        'result': {'how': 'spawned', 'pid': 7000, 'repaired': False}},
    'start_while_hung': {
        'given': {'answering': False, 'launchd_pid': 4300, 'health': 'ok'},
        'argv': [['launchctl', 'list']], 'ignore_errors': [False],
        'result': {'error': {'kind': 'not_answering',
                             'message': 'the service runs (pid 4300) but does not answer at ' + SOCKET}}},
    'stop_by_ipc': {
        'given': {'answering': True, 'ipc_stop': 'ok', 'gone_within_ms': 400},
        'ipc': ['service.stop'], 'argv': [['launchctl', 'list']], 'ignore_errors': [False],
        'result': {'how': 'ipc', 'pid': 51515}},
    'stop_falls_back_to_bootout': {
        'given': {'answering': True, 'ipc_stop': 'timeout', 'launchd_pid': 51515},
        'ipc': ['service.stop'],
        'argv': [['launchctl', 'list'], ['launchctl', 'bootout', 'gui/%d/%s' % (UID, LABEL)]],
        'ignore_errors': [False, False], 'result': {'how': 'launchd', 'pid': 51515}},
    'login_item_status_reads_disabled': {
        'given': {'plist': True},
        'argv': [['launchctl', 'print-disabled', 'gui/%d' % UID]], 'ignore_errors': [True],
        'result': login_item('ok', M80D)},
    'windows_login_item_status': {
        'given': {'platform': 'windows'},
        'argv': [['reg', 'query', RUN_KEY, '/v', 'm80d'], ['reg', 'query', APPROVED_KEY, '/v', 'm80d']],
        'ignore_errors': [True, True], 'result': login_item('ok', WIN_EXE, platform='windows')},
}


# ---- IPC (ipc.md "Service IPC") --------------------------------------------------------------------------------

def process_info(started_by='login_item', exe=M80D, log=LOG):
    return {'api_major': API_MAJOR, 'exe': exe, 'started_by': started_by, 'log_path': log}


def status(problems, process=True):
    service = {'version': APP_VERSION, 'pid': 51515, 'uptime_ms': 2507,
               'ipc_path': SOCKET, 'config_path': CONFIG}
    if process:
        service.update(process_info())
        service['last_time_sync_ms'] = T0 + 612
    st = {'service': service,
          'link': {'state': 'waiting', 'endpoint': 'auto (usb 303a:4001)', 'generation': 3, 'attempt': 4,
                   'retry_in_ms': 2000, 'last_error': 'could not open /dev/cu.usbmodem1101: Resource busy (os error '
                                                      '16)'},
          'stats_stream': {'active': False, 'interval_ms': 1000, 'keys': None}, 'last_stats': None}
    if problems is not None:
        st['problems'] = problems
    return st


def ipc_files():
    ex = problems_examples()
    probs = sort_problems([ex['link.port_busy'], ex['stats.disabled']])
    return {
        'ipc_status.json': {'params': None, 'result': status(probs)},
        'ipc_status_no_problems.json': {'params': None, 'result': status([])},
        'ipc_status_old_service.json': {'params': None, 'result': status(None, process=False),
                                        'decoded_defaults': {'api_major': 1, 'exe': None, 'started_by': 'other',
                                                             'log_path': None, 'problems': []}},
        'ipc_problems_notification.json': {'problems': probs},
        'ipc_problems_notification_empty.json': {'problems': []},
        'ipc_service_stop.json': {'params': None, 'result': {}},
        'ipc_subscribe_problems.json': {'params': {'topics': ['problems']}, 'result': {'topics': ['problems']}},
    }


# ---- app commands (ipc.md "App commands") ----------------------------------------------------------------------

def exit_words(ex):
    if 'signal' in ex:
        return 'signal %d (%s)' % (ex['signal'], ex['name'])
    return 'code %d' % ex['code'] + (' (%s)' % ex['name'] if ex.get('name') else '')


def details_text(lc, diag):
    """ipc.md "service_details": the text "Copy details" puts on the clipboard."""
    s = lc['service']
    r = lc['reason']
    out = ['MASS80 Manager %s (app protocol %d) on %s' % (lc['app']['version'], lc['app']['api_major'],
                                                          lc['app']['platform']),
           'Service state: %s since %d' % (lc['state'], lc['since_ms'])]
    if r:
        out.append('Reason: %s' % r['text'])
        if r['exit']:
            out.append('Exit: %s' % exit_words(r['exit']))
        if r['detail']:
            out.append('Service message:')
            out += ['  ' + ln for ln in r['detail'].splitlines()]
    out.append("App's m80d: %s (%s)" % (lc['app']['m80d'], lc['app']['m80d_version']))
    if s:
        out.append('Last seen service: %s %s, protocol %d, pid %d, started by %s' % (
            s['exe'], s['version'], s['api_major'], s['pid'], s['started_by']))
    li = diag['login_item']
    out.append('Start at login: %s (%s -> %s)' % (li['health'], li['path'], li['program']))
    out.append('Config: %s (%s)' % (diag['config']['path'], 'ok' if diag['config']['ok'] else 'invalid'))
    lg = diag['log']
    out.append('Log: %s, last %d lines:' % (lg['path'], len(lg['lines'])))
    out += ['  ' + ln for ln in lg['lines']]
    return '\n'.join(out) + '\n'


def app_files():
    L = LIFECYCLES
    out = {}
    for name, lc in L.items():
        out['app_service_state_%s.json' % name] = {'args': None, 'result': lc}
    out['event_m80_service.json'] = L['restarting']
    out['app_start_service.json'] = {'args': None, 'result': L['running']}
    out['app_start_service_failed.json'] = {'args': None, 'result': L['failed_to_start_config']}
    out['app_stop_service.json'] = {'args': None, 'result': L['stopped_by_user']}
    out['app_restart_service.json'] = {'args': None, 'result': L['running']}
    out['app_login_item.json'] = {'args': None, 'result': login_item('ok', M80D)}
    out['app_set_login_item_on.json'] = {'args': {'enabled': True}, 'result': login_item('ok', M80D)}
    out['app_set_login_item_off.json'] = {'args': {'enabled': False}, 'result': login_item('off')}
    out['app_set_login_item_error.json'] = {'args': {'enabled': True}, 'error': {
        'kind': 'internal', 'message': LOGIN_PLIST + ': Permission denied (os error 13)'}}
    out['app_use_this_copy.json'] = {'args': None, 'result': login_item('ok', M80D)}
    diag = cli_files()['cli_diagnose_crashed.json']['stdout_json']
    out['app_service_log.json'] = {'args': {'lines': 20}, 'result': diag['log']}
    out['app_reveal_log.json'] = {'args': {'what': 'log'}, 'result': {}}
    out['app_reveal_config.json'] = {'args': {'what': 'config'}, 'result': {}}
    out['app_reveal_error.json'] = {'args': {'what': 'log'}, 'error': {
        'kind': 'internal', 'message': 'the service writes no log file'}}
    out['app_ack_notice.json'] = {'args': None, 'result': L['running']}
    out['app_dismiss_incident.json'] = {'args': None, 'result': dict(L['running_after_crash'], incident=None)}
    out['app_service_details.json'] = {'args': None, 'result': {'text': details_text(L['crashed_gave_up'], diag)}}
    out['app_state_file_first_run.json'] = state_file(T0, 'enabled', 'login_item_enabled')
    out['app_state_file_acknowledged.json'] = state_file(T0, 'enabled', None, 51990)
    return out


# ---- output ----------------------------------------------------------------------------------------------------

def outputs():
    out = {
        'problems_allocation.json': problems_allocation(),
        'problems_examples.json': problems_examples(),
        'problems_order.json': problems_order(),
        'problems_bounds.json': problems_bounds(),
        'activity_problem_entries.json': activity_problem_entries(),
        'exit_codes.json': [{'code': c, 'reason': r, 'when': w} for c, r, w in EXIT_CODES],
        'launchctl_cases.json': launchctl_cases(),
        'reason_cases.json': reason_cases(),
        'actions.json': actions_table(),
        'transitions.json': transitions_file(),
        'scenarios.json': scenarios_file(),
        'login_item_files.json': login_item_files(),
        'login_item_health.json': health_cases(),
        'first_run_cases.json': first_run_cases(),
        'log_tail_cases.json': log_cases(),
        'launchd_commands.json': LAUNCHD_COMMANDS,
    }
    out.update(EXIT_RECORDS)
    out.update(cli_files())
    out.update(ipc_files())
    out.update(app_files())
    return {k: json.dumps(v, indent=1, ensure_ascii=False) + '\n' for k, v in out.items()}


def main():
    check = sys.argv[1:] == ['--check']
    bad = []
    expected = outputs()
    for name, text in expected.items():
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
    if check:
        extra = sorted(n for n in os.listdir(HERE)
                       if n.endswith('.json') and n not in expected)
        bad += ['unexpected ' + n for n in extra]
    if bad:
        sys.exit('stale: ' + ', '.join(bad))


if __name__ == '__main__':
    main()
