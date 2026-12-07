#!/bin/sh
# Scaffold a new feature across every lane: contract skeleton, firmware component, service feature (m80d + m80-ipc
# + m80ctl, and m80-proto + m80-sim with a channel), UI feature and a cross-stack scenario, plus the one-line
# registry entries (docs/EXTENDING.md). The result builds and passes every suite without further edits.
#
#   tools/new-feature.sh <name> [--chan N] [--lanes contract,firmware,service,ui,crossstack] [--dry-run]
#
#   <name>     feature id: lower case, [a-z][a-z0-9_]* (a C identifier and a Rust module name), e.g. power
#   --chan N   the feature has device channel N (4..15; must be free): adds the channel files and wire vectors
#   --lanes    only these lanes (default: all; "contract" and "crossstack" are the maintainer's)
#   --dry-run  print what would be created and registered, change nothing
#
# Templates: tools/templates/<lane>/ and tools/templates/<lane>-chan/ (see tools/templates/README.md). Existing
# files are never overwritten. Run it on main (or the feature's integration branch) before the lane branches
# are created, so the registry lines exist once and no lane edits a shared file.
set -eu
cd "$(dirname "$0")/.."
PY=${PY:-.venv/bin/python}
[ -x "$PY" ] || PY=python3
exec "$PY" - "$@" <<'PYEOF'
import os, re, shutil, subprocess, sys

ROOT = os.getcwd()
TEMPLATES = os.path.join(ROOT, 'tools', 'templates')
LANES = ['contract', 'firmware', 'service', 'ui', 'crossstack']

# Registries a new feature appends one line to: (lane, file, macro whose list gets "    <name>,", only with --chan).
# Each is merged with git's union driver (.gitattributes), so parallel branches adding lines never conflict.
REGISTRIES = [
    ('service', 'host/crates/m80d/src/features/mod.rs', 'features!', False),
    ('service', 'host/crates/m80-ipc/src/api/mod.rs', 'namespaces!', False),
    ('service', 'host/crates/m80ctl/src/cmd/mod.rs', 'commands!', False),
    ('service', 'host/crates/m80-proto/src/chan/mod.rs', 'channel_modules!', True),
    ('service', 'host/crates/m80-sim/src/chan/mod.rs', 'sim_channels!', True),
]
RESERVED = {'as', 'break', 'const', 'continue', 'crate', 'else', 'enum', 'extern', 'false', 'fn', 'for', 'if',
            'impl', 'in', 'let', 'loop', 'match', 'mod', 'move', 'mut', 'pub', 'ref', 'return', 'self', 'static',
            'struct', 'super', 'trait', 'true', 'type', 'unsafe', 'use', 'where', 'while', 'async', 'await', 'dyn',
            'abstract', 'become', 'box', 'do', 'final', 'macro', 'override', 'priv', 'typeof', 'unsized', 'virtual',
            'yield', 'try', 'gen', 'core', 'std', 'alloc', 'test', 'main', 'common', 'status', 'topic', 'method',
            'notify', 'chan', 'msg', 'cmd', 'features', 'feature', 'registry', 'shared', 'service', 'ui', 'board',
            'm80link', 'm80reg', 'appstate', 'services', 'int', 'char', 'void', 'default', 'switch', 'case',
            'mock_service', 'tauri_service', 'transport', 'demo_data'}


def die(msg):
    sys.exit(f'new-feature.sh: {msg}')


def usage():
    head = open(os.path.join(ROOT, 'tools', 'new-feature.sh')).read().split('\nset -eu')[0].splitlines()[1:]
    print('\n'.join(l[2:] if l.startswith('# ') else l.lstrip('#') for l in head))
    sys.exit(2)


args = sys.argv[1:]
name, chan, lanes, dry = None, None, list(LANES), False
while args:
    a = args.pop(0)
    if a in ('-h', '--help'):
        usage()
    elif a == '--chan':
        if not args: die('--chan needs a number')
        chan = args.pop(0)
    elif a.startswith('--chan='):
        chan = a.split('=', 1)[1]
    elif a == '--lanes':
        if not args: die('--lanes needs a list')
        lanes = args.pop(0).split(',')
    elif a.startswith('--lanes='):
        lanes = a.split('=', 1)[1].split(',')
    elif a == '--dry-run':
        dry = True
    elif a.startswith('-'):
        die(f'unknown option {a}')
    elif name is None:
        name = a
    else:
        die(f'unexpected argument {a}')
if name is None:
    usage()
if not re.fullmatch(r'[a-z][a-z0-9_]*', name) or name.endswith('_') or '__' in name:
    die(f'{name!r}: use lower case [a-z][a-z0-9_]* (no leading/trailing/double underscore)')
if name in RESERVED:
    die(f'{name!r} is reserved (keyword or existing module name)')
for l in lanes:
    if l not in LANES: die(f'unknown lane {l!r} (lanes: {", ".join(LANES)})')
if chan is not None:
    if not chan.isdigit() or not 4 <= int(chan) <= 15:
        die('--chan must be 4..15 (0-3 and 255 are built in, 16-254 are dynamic plugin channels)')
    chan = int(chan)
    used = {}
    pdir = os.path.join(ROOT, 'host/crates/m80-proto/src/chan')
    for f in os.listdir(pdir):
        m = re.search(r'pub const ID: u8 = (\d+);', open(os.path.join(pdir, f)).read())
        if m: used[int(m.group(1))] = f
    for f in os.listdir(os.path.join(ROOT, 'docs/protocol')):
        m = re.match(r'chan-(\d+)-', f)
        if m: used.setdefault(int(m.group(1)), f)
    if chan in used:
        die(f'channel {chan} is taken ({used[chan]})')
    for row in open(os.path.join(ROOT, 'docs/protocol/README.md')).read().splitlines():
        m = re.match(r'\| (\d+) \| (\w+) \| \*\*reserved\*\*', row)
        if m and int(m.group(1)) == chan and m.group(2) != name:
            die(f'channel {chan} is reserved for "{m.group(2)}" (docs/protocol/README.md)')

Name = ''.join(p.capitalize() for p in name.split('_'))
subs = {'@name@': name, '@Name@': Name, '@NAME@': name.upper(), '@chan@': str(chan) if chan is not None else ''}
path_subs = {'__name__': name, '__Name__': Name, '__chan__': str(chan) if chan is not None else ''}

# ---- files to create
plan = []
for lane in lanes:
    for tdir in [lane] + ([lane + '-chan'] if chan is not None else []):
        base = os.path.join(TEMPLATES, tdir)
        if not os.path.isdir(base):
            continue
        for d, _, files in os.walk(base):
            for f in sorted(files):
                if f == '.DS_Store':
                    continue
                src = os.path.join(d, f)
                rel = os.path.relpath(src, base)
                for k, v in path_subs.items():
                    rel = rel.replace(k, v)
                plan.append((lane, src, rel))
existing = [rel for _, _, rel in plan if os.path.exists(os.path.join(ROOT, rel))]
if existing:
    die('would overwrite existing files:\n  ' + '\n  '.join(existing))

# ---- registry lines
def registry_insert(text, macro, entry):
    m = re.search(r'^' + re.escape(macro) + r' \{\n(.*?)^\}', text, re.M | re.S)
    if not m:
        return None
    body = m.group(1)
    if re.search(r'^\s*' + re.escape(entry) + r',\s*$', body, re.M):
        return 'dup'
    return text[:m.end(1)] + f'    {entry},\n' + text[m.end(1):]

reg_plan = []
for lane, path, macro, needs_chan in REGISTRIES:
    if lane not in lanes or (needs_chan and chan is None):
        continue
    full = os.path.join(ROOT, path)
    new = registry_insert(open(full).read(), macro, name)
    if new is None: die(f'{path}: registry {macro} not found')
    if new == 'dup': die(f'{path}: {name} is already registered')
    reg_plan.append((path, macro, new))

print(f'feature {name!r}' + (f' with channel {chan}' if chan is not None else '') + f', lanes: {", ".join(lanes)}')
for lane, _, rel in plan:
    print(f'  create   {rel}')
for path, macro, _ in reg_plan:
    print(f'  register {path}: {macro} += {name}')
if dry:
    sys.exit(0)

for lane, src, rel in plan:
    dst = os.path.join(ROOT, rel)
    os.makedirs(os.path.dirname(dst), exist_ok=True)
    data = open(src, 'rb').read()
    try:
        text = data.decode()
        for k, v in subs.items():
            text = text.replace(k, v)
        open(dst, 'w').write(text)
    except UnicodeDecodeError:
        shutil.copyfile(src, dst)
    shutil.copymode(src, dst)
for path, _, new in reg_plan:
    open(os.path.join(ROOT, path), 'w').write(new)
if chan is not None and 'contract' in lanes:
    subprocess.run([sys.executable, 'tools/m80link.py'], check=True, stdout=subprocess.DEVNULL)
    print(f'  generate docs/contracts/{name}/fixtures/vectors.json (tools/m80link.py)')

print(f'''
Next: fill in docs/contracts/{name}/ (the lanes' only shared input), commit the scaffold, then branch the lanes
(tools/worktree.sh {name}-fw | {name}-host | {name}-ui). Per-lane tests: tools/test-all.sh --lane firmware|service|ui
(docs/EXTENDING.md).''')
PYEOF
