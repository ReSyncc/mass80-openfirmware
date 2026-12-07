"""Golden frames for channel 7, profile (docs/contracts/profiles/channel.md) -> fixtures/vectors.json.

Discovered by tools/m80link.py; the C, Rust and Python conformance tests load the generated file. Append only:
an existing vector's bytes never change. Names are unique across all vector files (prefix profile_).
Each case: (name, chan, kind, seq, method, payload).

One consistent story (fixtures/README.md): the session's host is "Work Mac" (host_id 00..0f). The device caches
its profile with theme.cbor = section_graphite (rev f7d4aa004980f591); the service now has section_paper
(rev ba334df4ccf02199) and syncs it. A second cached profile is "Studio Mac" (host_id a0..af).
"""
import hashlib
import json
import os

from m80link import REQ, RSP, EVT, ERR  # noqa: F401

CHAN = 7
STATE, BEGIN, COMMIT, ACTIVE, FORGET, LIST = 1, 2, 3, 4, 5, 6

_THEME = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', '..', 'theme', 'fixtures')


def _section(theme_id):
    with open(os.path.join(_THEME, f'section_{theme_id}.json')) as f:
        return bytes.fromhex(json.load(f)['cbor_hex'])


WORK = bytes(range(16))
STUDIO = bytes(range(0xA0, 0xB0))
SHA_GRAPHITE = hashlib.sha256(_section('graphite')).digest()   # 8dab6f7c...
SHA_PAPER = hashlib.sha256(_section('paper')).digest()         # a12c37c2...
REV_OLD = bytes.fromhex('f7d4aa004980f591')   # {"name": "Work Mac", "files": {"theme.cbor": SHA_GRAPHITE}}
REV_NEW = bytes.fromhex('ba334df4ccf02199')   # {"name": "Work Mac", "files": {"theme.cbor": SHA_PAPER}}
REV_STUDIO = bytes.fromhex('afeb709bae33cfc5')  # {"name": "Studio Mac", "files": {"theme.cbor": SHA_PAPER}}

CASES = [
    ('profile_state_req', CHAN, REQ, 70, STATE, None),
    ('profile_state_rsp', CHAN, RSP, 70, STATE, {'host_id': WORK, 'rev': REV_OLD, 'name': 'Work Mac',
                                                 'files': {'theme.cbor': SHA_GRAPHITE}}),
    ('profile_state_rsp_not_cached', CHAN, RSP, 71, STATE, {'host_id': WORK, 'rev': None}),
    ('profile_state_rsp_no_host', CHAN, RSP, 72, STATE, {'host_id': None, 'rev': None}),
    ('profile_begin_req', CHAN, REQ, 73, BEGIN, {'rev': REV_NEW, 'name': 'Work Mac'}),
    ('profile_begin_rsp', CHAN, RSP, 73, BEGIN, {}),
    ('profile_begin_err_no_host', CHAN, ERR, 74, BEGIN, {'code': 5, 'msg': 'no host id'}),
    ('profile_commit_req', CHAN, REQ, 75, COMMIT, {'rev': REV_NEW, 'manifest': {'theme.cbor': SHA_PAPER}}),
    ('profile_commit_rsp', CHAN, RSP, 75, COMMIT, {}),
    ('profile_commit_err_missing', CHAN, ERR, 76, COMMIT, {'code': 4, 'msg': 'missing theme.cbor'}),
    ('profile_commit_err_hash', CHAN, ERR, 77, COMMIT, {'code': 7, 'msg': 'hash mismatch theme.cbor'}),
    ('profile_commit_err_rev', CHAN, ERR, 78, COMMIT, {'code': 2, 'msg': 'rev'}),
    ('profile_active_cache', CHAN, EVT, 80, ACTIVE, {'host_id': WORK, 'rev': REV_OLD, 'source': 'cache'}),
    ('profile_active_sync', CHAN, EVT, 81, ACTIVE, {'host_id': WORK, 'rev': REV_NEW, 'source': 'sync'}),
    ('profile_active_neutral', CHAN, EVT, 82, ACTIVE, {'host_id': None, 'rev': None, 'source': 'neutral'}),
    ('profile_forget_req', CHAN, REQ, 83, FORGET, {'host_id': STUDIO}),
    ('profile_forget_rsp', CHAN, RSP, 83, FORGET, {}),
    ('profile_forget_err', CHAN, ERR, 84, FORGET, {'code': 4, 'msg': 'not cached'}),
    ('profile_list_req', CHAN, REQ, 85, LIST, None),
    ('profile_list_rsp', CHAN, RSP, 85, LIST, {'profiles': [
        {'host_id': WORK, 'name': 'Work Mac', 'rev': REV_NEW, 'bytes': 131, 'last_used': 1794500000},
        {'host_id': STUDIO, 'name': 'Studio Mac', 'rev': REV_STUDIO, 'bytes': 131, 'last_used': 1794413600},
    ], 'more': False}),
    ('profile_err_no_sd', CHAN, ERR, 86, STATE, {'code': 4, 'msg': 'no sd card'}),
]
