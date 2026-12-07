"""Generates the JSON files in docs/contracts/media/fixtures/ other than vectors.json (fixtures/README.md).

vectors.json is written by tools/m80link.py from vectors.py; this script writes the readable payload examples of
the same frames (state_*.json, command_*.json), the service's form decisions (forms.json), the macOS read helper's
lines and their translation (helper_lines.json) and the IPC examples (ipc_media_*.json). Pure Python plus cbor2 (the
repo's .venv). Deterministic.

    .venv/bin/python docs/contracts/media/fixtures/gen_fixtures.py          # write
    .venv/bin/python docs/contracts/media/fixtures/gen_fixtures.py --check  # compare, exit 1 on a difference
"""
import base64
import importlib.util
import json
import os
import struct
import sys
import zlib

sys.dont_write_bytecode = True
HERE = os.path.dirname(os.path.abspath(__file__))
TOOLS =os.path.join(HERE, '..', '..', '..', '..', 'tools')
sys.path.insert(0, os.path.abspath(TOOLS))

spec = importlib.util.spec_from_file_location('media_vectors', os.path.join(HERE, 'vectors.py'))
V = importlib.util.module_from_spec(spec)
spec.loader.exec_module(V)


def js(v):
    """Byte strings as lowercase hex text (as every fixture in docs/contracts)."""
    if isinstance(v, bytes):
        return v.hex()
    if isinstance(v, dict):
        return {k: js(x) for k, x in v.items()}
    if isinstance(v, list):
        return [js(x) for x in v]
    return v


def frame(name):
    for n, chan, kind, seq, method, payload in V.CASES:
        if n == name:
            return {'chan': chan, 'kind': kind, 'method': method, 'payload': js(payload)}
    raise KeyError(name)


def png_rgb(w, h, rgb):
    raw = b''.join(b'\x00' + bytes(rgb) * w for _ in range(h))

    def chunk(t, d):
        return struct.pack('>I', len(d)) + t + d + struct.pack('>I', zlib.crc32(t + d) & 0xFFFFFFFF)
    return (b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('>IIBBBBB', w, h, 8, 2, 0, 0, 0)) +
            chunk(b'IDAT', zlib.compress(raw, 9)) + chunk(b'IEND', b''))


def b64(b):
    return base64.b64encode(b).decode()


# ---- forms (README "Choosing the form") -----------------------------------------------------------------------

def forms():
    base = {'enabled': True, 'user': 'active', 'capability': 'full', 'excluded': False, 'artwork_config': True}
    music = {'app_id': 'com.apple.Music', 'title': 'Weightless', 'artist': 'Marconi Union', 'duration_ms': 480000,
             'artwork': True, 'art_on_device': True}
    cases = [
        ('full', {}, music, 'full', None),
        ('media off', {'enabled': False}, music, 'absent', 'off'),
        ('locked', {'user': 'locked'}, music, 'absent', 'locked'),
        ('suspending', {'user': 'suspending'}, music, 'absent', 'locked'),
        ('idle is not hidden', {'user': 'idle'}, music, 'full', None),
        ('unavailable', {'capability': 'unavailable'}, music, 'absent', 'unavailable'),
        ('nothing playing', {}, None, 'absent', 'nothing_playing'),
        ('excluded app', {'excluded': True}, music, 'absent', 'excluded'),
        ('presence only (helper refused)', {'capability': 'transport'},
         {'app_id': 'com.spotify.client', 'title': None, 'artwork': False, 'art_on_device': False},
         'transport', 'presence_only'),
        ('metadata without a title', {}, dict(music, title=None), 'transport', 'presence_only'),
        ('artwork off in the config', {'artwork_config': False}, music, 'no_artwork', 'artwork_off'),
        ('the app gives no artwork', {}, dict(music, artwork=False, art_on_device=False), 'no_artwork', 'no_artwork'),
        ('artwork not on the keyboard yet', {}, dict(music, art_on_device=False), 'no_artwork', 'artwork_pending'),
        ('live stream, no position', {}, dict(music, duration_ms=None), 'full', None),
    ]
    out = []
    for name, ctx, np, form, why in cases:
        c = dict(base)
        c.update(ctx)
        out.append({'name': name, 'context': c, 'now': np, 'form': form, 'why': why})
    return {'cases': out}


# ---- the macOS read helper (README "macOS", channel-independent) -----------------------------------------------

def helper_lines():
    art = b'\xff\xd8\xff\xe0' + b'example jpeg bytes'
    a64 = b64(art)
    lines = [
        ('{"v":1,"type":"hello","pid":4242}', 'hello', None),
        ('{"v":1,"type":"state","app":{"bundle_id":"com.apple.Music","pid":812},"playing":true,'
         '"title":"Weightless","artist":"Marconi Union","album":"Weightless","duration_ms":480000,'
         '"elapsed_ms":61000,"rate":1,"at_unix_ms":1794500000000,'
         '"artwork":{"id":"a1","mime":"image/jpeg","len":%d},"artwork_b64":"%s"}' % (len(art), a64),
         'state',
         {'app_id': 'com.apple.Music', 'playing': True, 'title': 'Weightless', 'artist': 'Marconi Union',
          'album': 'Weightless', 'duration_ms': 480000, 'position_ms': 61000, 'at_ms': 1794500000000, 'rate': 1.0,
          'artwork': {'id': 'a1', 'mime': 'image/jpeg', 'bytes': len(art)}}),
        # same artwork id, bytes not repeated: the artwork is kept; paused
        ('{"v":1,"type":"state","app":{"bundle_id":"com.apple.Music"},"playing":false,"title":"Weightless",'
         '"artist":"Marconi Union","album":"Weightless","duration_ms":480000,"elapsed_ms":95500,"rate":0,'
         '"at_unix_ms":1794500040000,"artwork":{"id":"a1","mime":"image/jpeg","len":%d}}' % len(art),
         'state',
         {'app_id': 'com.apple.Music', 'playing': False, 'title': 'Weightless', 'artist': 'Marconi Union',
          'album': 'Weightless', 'duration_ms': 480000, 'position_ms': 95500, 'at_ms': 1794500040000, 'rate': 0.0,
          'artwork': {'id': 'a1', 'mime': 'image/jpeg', 'bytes': len(art)}}),
        # WebKit: the parent app wins; artwork announced but no bytes: none; no duration: no position
        ('{"v":1,"type":"state","app":{"bundle_id":"com.apple.WebKit.GPU","parent_bundle_id":"com.apple.Safari"},'
         '"playing":true,"title":"Night radio","artwork":{"id":"w9","mime":"image/tiff"}}',
         'state',
         {'app_id': 'com.apple.Safari', 'playing': True, 'title': 'Night radio', 'artist': None, 'album': None,
          'duration_ms': None, 'position_ms': None, 'at_ms': None, 'rate': None, 'artwork': None}),
        ('{"v":1,"type":"none"}', 'none', None),
        ('{"v":1,"type":"error","error":"MediaRemote symbols missing"}', 'error', None),
        ('{"v":1,"type":"lyrics","text":"a newer helper"}', 'ignored', None),
        ('not json', 'ignored', None),
    ]
    return {'lines': [{'line': l, 'kind': k, 'now': n} for l, k, n in lines]}


# ---- source labels (README "Source label and app name") -------------------------------------------------------

def labels():
    rows = [
        ('com.apple.Music', 'MUSIC', 'Music'),
        ('com.apple.podcasts', 'PODCASTS', 'Podcasts'),
        ('com.apple.TV', 'TV', 'TV'),
        ('com.spotify.client', 'SPOTIFY', 'Spotify'),
        ('com.google.Chrome', 'CHROME', 'Chrome'),
        ('com.apple.Safari', 'SAFARI', 'Safari'),
        ('com.apple.WebKit.GPU', 'SAFARI', 'Safari'),
        ('org.mozilla.firefox', 'FIREFOX', 'Firefox'),
        ('com.brave.Browser', 'BRAVE', 'Brave'),
        ('com.microsoft.edgemac', 'EDGE', 'Edge'),
        ('Spotify.exe', 'SPOTIFY', 'Spotify'),
        ('Chrome', 'CHROME', 'Chrome'),
        ('MSEdge', 'EDGE', 'Edge'),
        ('AppleInc.AppleMusicWin_nzyj5cx40ttqa!App', 'MUSIC', 'Music'),
        ('308046B0AF4A39CB', 'FIREFOX', 'Firefox'),
        ('org.videolan.vlc', 'VLC', 'vlc'),
        ('Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic', 'ZUNEMUSIC', 'ZuneMusic'),
        ('C:\\Program Files\\Foo\\FooPlayer.exe', 'FOOPLAYER', 'FooPlayer'),
        ('com.example.CaféPlayer', 'CAFPLAYER', 'CaféPlayer'),
        (None, None, None),
    ]
    return {'labels': [{'app_id': a, 'source': s, 'app': n} for a, s, n in rows]}


# ---- IPC --------------------------------------------------------------------------------------------------------

COVER = V.COVER.hex()
BG = V.BG.hex()
NOW_FULL = {'app_id': 'com.apple.Music', 'app': 'Music', 'source': 'MUSIC', 'title': 'Weightless',
            'artist': 'Marconi Union', 'album': 'Weightless', 'playing': True, 'duration_ms': 480000,
            'position_ms': 61000, 'at_ms': V.TS, 'rate': 1.0, 'artwork': {'cover': COVER, 'background': BG}}
CAP_FULL = {'level': 'full', 'reason': None, 'message': None, 'source': 'macos'}
CAP_TRANSPORT = {'level': 'transport', 'reason': 'helper_denied',
                 'message': 'macOS refused the now-playing reader; only the app and the buttons work',
                 'source': 'macos'}


def media(enabled, cap, form, why, now, device):
    return {'enabled': enabled, 'capability': cap, 'form': form, 'why': why, 'now': now, 'device': device}


def ipc_files():
    full = media(True, CAP_FULL, 'full', None, NOW_FULL, {'form': 'full', 'track': 7})
    return {
        'ipc_media_get.json': {'params': None, 'result': full},
        'ipc_media_get_transport.json': {'params': None, 'result': media(
            True, CAP_TRANSPORT, 'transport', 'presence_only',
            {'app_id': 'com.spotify.client', 'app': 'Spotify', 'source': 'SPOTIFY', 'title': None, 'artist': None,
             'album': None, 'playing': None, 'duration_ms': None, 'position_ms': None, 'at_ms': None, 'rate': None,
             'artwork': None},
            {'form': 'transport', 'track': 9})},
        'ipc_media_get_off.json': {'params': None, 'result': media(
            False, {'level': 'unknown', 'reason': 'off', 'message': 'Media is off on this computer',
                    'source': 'macos'}, 'absent', 'off', None, {'form': 'absent', 'track': 0})},
        'ipc_media_get_unavailable.json': {'params': None, 'result': media(
            True, {'level': 'unavailable', 'reason': 'not_supported',
                   'message': 'Now playing is not available on this system', 'source': 'none'},
            'absent', 'unavailable', None, None)},
        'ipc_media_command.json': {'params': {'cmd': 'next'}, 'result': {}},
        'ipc_media_command_error.json': {
            'params': {'cmd': 'play_pause'},
            'error': {'code': -32602, 'message': 'nothing is playing',
                      'data': {'key': 'cmd', 'reason': 'nothing_playing'}}},
        'ipc_media_artwork.json': {
            'params': {'kind': 'cover', 'size': 84},
            'result': {'w': 84, 'h': 84, 'png_base64': b64(png_rgb(84, 84, (52, 61, 88)))}},
        'ipc_media_artwork_error.json': {
            'params': {'kind': 'background'},
            'error': {'code': -32602, 'message': 'the current track has no artwork',
                      'data': {'key': 'kind', 'reason': 'no_artwork'}}},
        'ipc_media_notification.json': media(True, CAP_FULL, 'full', None, dict(NOW_FULL, playing=False,
                                                                                position_ms=95500, at_ms=V.TS + 40000,
                                                                                rate=0.0),
                                             {'form': 'full', 'track': 7}),
        # `can` (decision M13): the live stream of media_state_can_req on Windows, which offers play/pause only
        'ipc_media_get_can.json': {'params': None, 'result': media(
            True, {'level': 'full', 'reason': None, 'message': None, 'source': 'windows'}, 'no_artwork', 'no_artwork',
            {'app_id': 'Chrome', 'app': 'Chrome', 'source': 'CHROME', 'title': V.NOART['title'],
             'artist': V.NOART['artist'], 'album': None, 'playing': True, 'duration_ms': None, 'position_ms': None,
             'at_ms': None, 'rate': None, 'artwork': None, 'can': list(V.NOART_CAN['can'])},
            {'form': 'no_artwork', 'track': V.NOART['track']})},
        'ipc_media_command_not_supported_error.json': {
            'params': {'cmd': 'next'},
            'error': {'code': -32602, 'message': 'the player does not offer that command now',
                      'data': {'key': 'cmd', 'reason': 'not_supported'}}},
    }


def outputs():
    out = {
        'state_full.json': frame('media_state_full_req'),
        'state_paused.json': frame('media_state_paused_req'),
        'state_no_artwork.json': frame('media_state_no_artwork_req'),
        'state_transport.json': frame('media_state_transport_req'),
        'state_transport_bare.json': frame('media_state_transport_bare_req'),
        'state_absent.json': frame('media_state_absent_req'),
        'state_longest.json': frame('media_state_longest_req'),
        'command_next.json': frame('media_command_next_req'),
        'command_ok.json': frame('media_command_ok_rsp'),
        'command_refused.json': frame('media_command_refused_rsp'),
        'state_can.json': frame('media_state_can_req'),
        'state_can_empty.json': frame('media_state_can_empty_req'),
        'command_not_supported.json': frame('media_command_not_supported_rsp'),
        'forms.json': forms(),
        'helper_lines.json': helper_lines(),
        'labels.json': labels(),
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
