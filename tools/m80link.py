"""Reference implementation of the M80 Link protocol v1 (docs/protocol/README.md).

Used by the emulator-side tests and to generate the golden frames under docs/protocol/vectors/ (one file per
channel, definitions in tools/m80link_vectors/), which every other implementation (C firmware, Rust host) must
reproduce byte-for-byte. `python tools/m80link.py` regenerates them, `--check` verifies they are up to date.
"""
import struct, json, sys, os
import cbor2

VER = 1
REQ, RSP, EVT, ERR = 0, 1, 2, 3
CH_CONTROL, CH_SYSTEM, CH_FILES, CH_PLUGINS, CH_KEYBOARD, CH_LOG = 0, 1, 2, 3, 4, 255
MAX_FRAME = 4096

def crc16(data, crc=0xFFFF):
    for b in data:
        crc ^= b << 8
        for _ in range(8):
            crc = ((crc << 1) ^ 0x1021) & 0xFFFF if crc & 0x8000 else (crc << 1) & 0xFFFF
    return crc

def cobs_encode(data):
    out = bytearray(); idx = 0; code = 1; out.append(0)
    for b in data:
        if b == 0:
            out[idx] = code; idx = len(out); out.append(0); code = 1
        else:
            out.append(b); code += 1
            if code == 0xFF:
                out[idx] = code; idx = len(out); out.append(0); code = 1
    out[idx] = code
    return bytes(out)

def cobs_decode(data):
    out = bytearray(); i = 0; n = len(data)
    while i < n:
        code = data[i]
        if code == 0 or i + code > n: raise ValueError('bad cobs')
        out += data[i + 1:i + code]; i += code
        if code != 0xFF and i < n: out.append(0)
    return bytes(out)

def encode(chan, kind, seq, method, payload=None, raw_payload=None):
    """Returns wire bytes including the trailing 0x00. payload=None -> empty payload."""
    body = raw_payload if raw_payload is not None else (b'' if payload is None else cbor2.dumps(payload, canonical=True))
    hdr = struct.pack('<BBBHH', VER, chan, kind, seq, method) + body
    if len(hdr) + 2 > MAX_FRAME: raise ValueError('frame too large')
    return cobs_encode(hdr + struct.pack('<H', crc16(hdr))) + b'\x00'

def decode(wire):
    """wire: one frame without the trailing 0x00. Returns dict or raises ValueError."""
    d = cobs_decode(wire)
    if len(d) < 9 or len(d) > MAX_FRAME: raise ValueError('bad length')
    if struct.unpack('<H', d[-2:])[0] != crc16(d[:-2]): raise ValueError('bad crc')
    ver, chan, kind, seq, method = struct.unpack('<BBBHH', d[:7])
    if ver != VER: raise ValueError('bad version')
    body = d[7:-2]
    return dict(chan=chan, kind=kind, seq=seq, method=method, raw=body, payload=cbor2.loads(body) if body else None)

class Deframer:
    """Feed arbitrary byte chunks; yields decoded frames, silently dropping corrupt ones."""
    def __init__(self): self.buf = bytearray(); self.dropped = 0
    def feed(self, data):
        out = []
        for b in data:
            if b == 0:
                if self.buf:
                    try: out.append(decode(bytes(self.buf)))
                    except Exception: self.dropped += 1
                    self.buf.clear()
            else:
                self.buf.append(b)
                if len(self.buf) > MAX_FRAME + MAX_FRAME // 254 + 2: self.buf.clear(); self.dropped += 1
        return out

# ---------------------------------------------------------------------------------------------- golden vectors
#
# Vector definitions are discovered, never listed: every tools/m80link_vectors/<name>.py (one per channel, plus
# core.py for channel-independent rules) becomes docs/protocol/vectors/<name>.json, and a feature contract's
# docs/contracts/<feature>/fixtures/vectors.py becomes docs/contracts/<feature>/fixtures/vectors.json. A definition
# module has CASES = [(name, chan, kind, seq, method, payload), ...]; names are unique across all files and a
# vector's bytes never change once committed (append only). The C, Rust and Python test suites load every
# generated file (see load_vectors()).

ROOT = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), '..'))
PROTOCOL_DEFS = os.path.join(ROOT, 'tools', 'm80link_vectors')
PROTOCOL_VECTORS = os.path.join(ROOT, 'docs', 'protocol', 'vectors')
CONTRACTS = os.path.join(ROOT, 'docs', 'contracts')


def make_vector(name, chan, kind, seq, method, payload):
    w = encode(chan, kind, seq, method, payload)
    body = b'' if payload is None else cbor2.dumps(payload, canonical=True)
    dec = struct.pack('<BBBHH', VER, chan, kind, seq, method) + body
    dec += struct.pack('<H', crc16(dec))
    assert decode(w[:-1])['payload'] == payload
    return dict(name=name, chan=chan, kind=kind, seq=seq, method=method, payload_hex=body.hex(), decoded_hex=dec.hex(),
                wire_hex=w.hex())


def vector_definitions():
    """[(definition .py, generated .json)], protocol channels (by file name) first, then feature contracts."""
    import glob
    out = [(p, os.path.join(PROTOCOL_VECTORS, os.path.basename(p)[:-3] + '.json'))
           for p in sorted(glob.glob(os.path.join(PROTOCOL_DEFS, '*.py'))) if not os.path.basename(p).startswith('_')]
    out += [(p, os.path.join(os.path.dirname(p), 'vectors.json'))
            for p in sorted(glob.glob(os.path.join(CONTRACTS, '*', 'fixtures', 'vectors.py')))]
    return out


def _load_cases(path):
    import importlib.util
    tools = os.path.dirname(os.path.abspath(__file__))
    if tools not in sys.path:
        sys.path.insert(0, tools)
    rel = os.path.relpath(path, ROOT).replace(os.sep, '_').replace('.', '_').replace('-', '_')
    spec = importlib.util.spec_from_file_location('m80vec_' + rel, path)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return list(mod.CASES)


def generate():
    """{generated .json path: [vector dicts]} from every definition module."""
    return {out: [make_vector(*c) for c in _load_cases(src)] for src, out in vector_definitions()}


def vector_files():
    """Every generated vector file that exists, in load order (protocol channels, then contracts)."""
    import glob
    return (sorted(glob.glob(os.path.join(PROTOCOL_VECTORS, '*.json'))) +
            sorted(glob.glob(os.path.join(CONTRACTS, '*', 'fixtures', 'vectors.json'))))


def load_vectors(path=None):
    """All golden vectors (or only those of one file), as committed. What the tests use."""
    out = []
    for p in ([path] if path else vector_files()):
        with open(p) as f:
            out += json.load(f)
    return out


def vector(name):
    """One committed vector by name."""
    return next(v for v in load_vectors() if v['name'] == name)


def vectors():
    """Every vector as generated from the definitions, in load order."""
    return [v for vs in generate().values() for v in vs]


def check():
    """Problems that make the committed vector files stale or inconsistent ([] = up to date)."""
    problems, gen, names = [], generate(), {}
    for out, vs in gen.items():
        rel = os.path.relpath(out, ROOT)
        if not os.path.exists(out):
            problems.append(f'{rel} missing')
        elif json.load(open(out)) != vs:
            problems.append(f'{rel} differs from its definition')
        for v in vs:
            if v['name'] in names:
                problems.append(f"vector name {v['name']!r} in {rel} also in {names[v['name']]}")
            names[v['name']] = rel
    for p in vector_files():
        if p not in gen:
            problems.append(f'{os.path.relpath(p, ROOT)} has no definition module')
    return problems


def write_vectors():
    for out, vs in generate().items():
        os.makedirs(os.path.dirname(out), exist_ok=True)
        with open(out, 'w') as f:
            json.dump(vs, f, indent=1)
        print('wrote', os.path.relpath(out, ROOT), f'({len(vs)} vectors)')


if __name__ == '__main__':
    assert crc16(b'123456789') == 0x29B1
    if sys.argv[1:] == ['--check']:
        bad = check()
        for b in bad:
            print('stale:', b)
        if bad:
            sys.exit('regenerate: python tools/m80link.py')
        n = sum(len(v) for v in generate().values())
        print(f'golden vectors up to date ({n} vectors in {len(vector_definitions())} files)')
    elif sys.argv[1:]:
        sys.exit('usage: tools/m80link.py [--check]   (no argument: regenerate every vector file)')
    else:
        write_vectors()
