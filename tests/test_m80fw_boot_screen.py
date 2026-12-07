"""The start-up screen (design/screens/keyboard/boot.md, design/components/keyboard/boot-ring.md; firmware/components/boot)
on the custom firmware in the emulator: drawn before the backlight turns on, so the first lit frame after power-on is
the start-up screen and never a blank or half-drawn frame or Home; its ring follows the real stages; at least
motion.boot-min on screen and motion.boot-hold with all twelve lit, then Home as a cut in one full repaint; the colours
and corner radius of the built-in theme whose id is stored in NVS (every built-in; anything else is Graphite); touch
does nothing on it; the restart looks before a deliberate restart; never shown by a start that ends in safe mode; the
design's reference renders (design/reference/png/keyboard/<theme>/boot-*.png) and goldens.

Observed on every presented frame (emu Panel.listeners) with the backlight duty at that moment, on the frame buffer at
the instant the backlight turns on, and on every flush into the frame buffer (each LVGL flush is one 2D-DMA copy).
Slow and stuck stages, the long wait and the repaint budget while waiting need the test build's delay hook:
tests/test_m80fw_boot_stages.py.
"""
import hashlib, os, re, struct, sys
import numpy as np
import pytest
from PIL import Image

sys.path.insert(0, os.path.dirname(__file__))
from m80fw_util import (FW, ROOT, requires_fw, Mass80, hello, assert_healthy, check_golden, theme_colors,  # noqa: E402
                        hold_lit, CONTROL, REBOOT, THEMES)
from emu import harness  # noqa: E402
from emu.periph.dma2d import parse_desc  # noqa: E402

W = H = 480
REFERENCE = os.path.join(ROOT, 'design', 'reference', 'png', 'keyboard')
# boot-ring.md "Anatomy": segments 1..12, clockwise from the top-left corner (32 x 32)
SEG_XY = [(164, 136), (204, 136), (244, 136), (284, 136), (284, 176), (284, 216), (284, 256), (244, 256), (204, 256),
          (164, 256), (164, 216), (164, 176)]
STAGES = ('display', 'storage', 'settings', 'profile', 'screens')
NAMES = {'display': 'STARTING THE SCREEN', 'storage': 'READING THE CARD', 'settings': 'LOADING SETTINGS',
         'profile': 'LOADING PROFILE', 'screens': 'DRAWING THE SCREENS'}
FILL = [0, 2, 5, 7, 10, 12]                   # lit segments after k of the five stages (fill rule)
MIN_MS, HOLD_MS, PULSE_MS, HINT_MS, LONG_MS, TRAVEL_MS = 500, 150, 500, 3000, 20000, 1000   # ui_tokens.h UI_MOTION_BOOT_*
SLACK_MS = 45                                 # LVGL timer + FreeRTOS tick (10 ms) + render + the panel's next frame
# boot.md "Layout": where each text part may draw (the wordmark 24 px line at y 316, the 20 px lines at 404/424/440)
# (the second line's box, y 424-444, overlaps the version's, y 440-460: they never show together; the split at 443 is
# below the second line's comma and above the version's digits)
PARTS = {'wordmark': (0, 312, 480, 344), 'line': (0, 402, 480, 424), 'line2': (0, 424, 480, 443),
         'version': (0, 443, 480, 462)}
RADIUS = {'graphite': 6, 'slate': 8, 'midnight': 6, 'ember': 6, 'paper': 6}   # radius.badge of each theme's set
STAGE_LINE = re.compile(r'boot: stage (\w+) (started|done) at (\d+) ms')
BOOT_TAG = re.compile(r'^[IWE] \(\d+\) boot: ')                # a log line of components/boot


# ------------------------------------------------------------------------------------------------ observation
def fb_image(buf):
    px = np.frombuffer(buf[:W * H * 2], dtype='<u2')
    r = ((px >> 11) & 0x1F).astype(np.uint8); g = ((px >> 5) & 0x3F).astype(np.uint8); b = (px & 0x1F).astype(np.uint8)
    rgb = np.stack([(r << 3) | (r >> 2), (g << 2) | (g >> 4), (b << 3) | (b >> 2)], axis=-1).reshape(H, W, 3)
    return Image.fromarray(rgb, 'RGB')


class Watch:
    """Attached to a machine before it boots and again after every chip reset: each presented frame that differs from
    the one before (virtual ms, backlight duty, image), each flush (ms, x, y, w, h), the moment the backlight duty
    leaves 0 and the frame buffer at that instant. `boot` counts chip resets; every record carries it."""
    def __init__(self, kb):
        self.kb, self.frames, self.flushes, self.lit = kb, [], [], []
        self.boot = 0
        self._attach()
        self._hook_resets()

    def _attach(self):
        kb, m, boot = self.kb, self.kb.m, self.boot
        self._last = None
        def frame(p):
            h = hashlib.md5(p.frame).digest()
            if h != self._last:
                self._last = h
                self.frames.append((kb.ms, m.ledc.duty(0), p.image(), boot))
        m.panel.listeners.append(frame)
        orig_copy = m.dma2d._copy
        def copy(out, inn):
            d = parse_desc(m, inn[1])
            self.fb = d['buf']
            self.flushes.append((kb.ms, d['x'], d['y'], d['hb'], d['vb'], boot))
            orig_copy(out, inn)
        m.dma2d._copy = copy
        orig_write = m.ledc.write
        def write(off, size, val):
            before = m.ledc.duty(0)
            orig_write(off, size, val)
            if before == 0 and m.ledc.duty(0) and not any(b == boot for _, _, b in self.lit):
                # the frame buffer's address is learnt from the first flush watched. Safe mode (no start-up screen)
                # lights the panel right after building its screen, which can be before LVGL's first flush (with the
                # 0.2.0 merge it is, for M-Panel removed and boot loop): nothing to record then; frames has the panel
                if getattr(self, 'fb', None) is not None:
                    self.lit.append((kb.ms, fb_image(m.read(self.fb, W * H * 2)), boot))
        m.ledc.write = write

    def _hook_resets(self):
        orig = self.kb.m.reset_hook
        def hook(*a):
            orig(*a)
            self.boot += 1
            self._attach()
            self._hook_resets()
        self.kb.m.reset_hook = hook

    def power_cycled(self):
        self.boot += 1
        self._attach()
        self._hook_resets()

    def lit_at(self, boot=0):
        return next(((ms, img) for ms, img, b in self.lit if b == boot), (None, None))

    def frames_of(self, boot=0, since=0.0):
        return [(ms, d, img) for ms, d, img, b in self.frames if b == boot and ms >= since]

    def flushes_of(self, boot=0, t0=0.0, t1=1e12):
        return [(ms, x, y, w, h) for ms, x, y, w, h, b in self.flushes if b == boot and t0 <= ms < t1]

    def visible(self, t, boot=0):
        """The lit frame on the panel at virtual ms t: the last one presented with the backlight on at or before t
        (frames are recorded only when they change), or None."""
        img = None
        for ms, d, im, b in self.frames:
            if b == boot and ms <= t and d: img = im
        return img


def is_rect(r, x, y, w, h):
    """A flush rectangle (ms, x, y, w, h) is the area (x, y, w, h). LVGL 9.2 invalidates one more column and row than an
    object covers (lv_obj_get_transformed_area turns the inclusive x2/y2 into exclusive ones), so a 32 x 32 segment
    flushes 33 x 33: that pixel is LVGL's, everywhere, and is allowed here."""
    return r[1:3] == (x, y) and r[3] in (w, w + 1) and r[4] in (h, h + 1)


def stage_times(kb, since=0):
    """{(stage, 'started'|'done'): ms} from the firmware's log lines (the last boot's, from line `since`)."""
    out = {}
    for line in kb.lines[since:]:
        m = STAGE_LINE.search(line)
        if m: out[(m.group(1), m.group(2))] = int(m.group(3))
    return out


def log_ms(kb, pattern, since=0):
    rx = re.compile(pattern)
    for line in kb.lines[since:]:
        m = rx.search(line)
        if m: return int(m.group(1))
    return None


# ------------------------------------------------------------------------------------------------ the picture
def hexc(c): return '#%02x%02x%02x' % tuple(c)


def token_of(theme_id):
    """{(r, g, b): token} of the colours the start-up screen uses, in theme_id."""
    tk = theme_colors(theme_id)
    return {tk[k]: k for k in ('accent', 'muted', 'off', 'track', 'bg')}


def ring(img, theme_id='graphite'):
    """The token each segment shows (its centre), None for anything else."""
    names = token_of(theme_id)
    return [names.get(img.getpixel((x + 16, y + 16))) for x, y in SEG_XY]


def is_start_up_screen(img, theme_id='graphite'):
    tk = theme_colors(theme_id)
    r = ring(img, theme_id)
    return (all(t in ('accent', 'muted', 'off', 'track') for t in r)
            and all(img.getpixel(p) == tk['bg'] for p in ((2, 2), (477, 2), (2, 477), (477, 477), (240, 212),
                                                          (230, 200), (160, 380), (240, 380)))
            and ink(img, PARTS['wordmark'], theme_id) is not None)


def lit(img, theme_id='graphite'):
    """Lit segments, which must be the first n (only ever from unlit to lit, in order)."""
    r = ring(img, theme_id)
    n = 0
    while n < 12 and r[n] == 'accent': n += 1
    assert 'accent' not in r[n:], r
    return n


def ink(img, region, theme_id='graphite'):
    """Bounding box (x0, y0, x1, y1) of everything in region that is not the background, or None."""
    x0, y0, x1, y1 = region
    a = np.asarray(img.convert('RGB'), dtype=np.int32)[y0:y1, x0:x1]
    bg = np.array(theme_colors(theme_id)['bg'])
    ys, xs = np.nonzero((a != bg).any(axis=2))
    if not len(xs): return None
    return (x0 + int(xs.min()), y0 + int(ys.min()), x0 + int(xs.max()) + 1, y0 + int(ys.max()) + 1)


def text_colour(img, region, theme_id):
    """Which of the text tokens (text, muted, off) is the most common colour in region: the glyphs' solid cores."""
    a = np.asarray(img.crop(region).convert('RGB'), dtype=np.int32).reshape(-1, 3)
    tk = theme_colors(theme_id)
    counts = {k: int((a == np.array(tk[k])).all(axis=1).sum()) for k in ('text', 'muted', 'off')}
    best = max(counts, key=counts.get)
    return best if counts[best] else None


def segment_corner_radius(img, i, theme_id):
    """Corner radius of segment i, as drawn: how far along the top edge the first pixel of the segment's colour is."""
    x, y = SEG_XY[i]
    c = img.getpixel((x + 16, y + 16))
    for dx in range(16):
        if img.getpixel((x + dx, y)) == c: return dx
    return None


def check_look(img, theme_id, look):
    """`look` is a dict: lit (int), waiting (index or None, colour 'off'), travel (index), line (bool), line2, version
    (bool), wordmark ('text' | 'off')."""
    r = ring(img, theme_id)
    n = look.get('lit', 0)
    want = ['accent'] * n + ['track'] * (12 - n)
    if look.get('waiting') is not None: want[look['waiting']] = 'off'
    if look.get('travel') is not None: want[look['travel']] = 'muted'
    assert r == want, f'{theme_id}: ring {r}, expected {want}'
    assert (ink(img, PARTS['line'], theme_id) is not None) == look.get('line', False)
    assert (ink(img, PARTS['line2'], theme_id) is not None) == look.get('line2', False)
    assert (ink(img, PARTS['version'], theme_id) is not None) == look.get('version', True)
    assert text_colour(img, PARTS['wordmark'], theme_id) == look.get('wordmark', 'text')
    if look.get('line'):
        assert text_colour(img, PARTS['line'], theme_id) == 'muted'
    if look.get('version', True):
        assert text_colour(img, PARTS['version'], theme_id) == 'off'


def no_accent(img, theme_id='graphite'):
    """Not one pixel near the accent colour, anywhere."""
    a = np.asarray(img.convert('RGB'), dtype=np.int32)
    acc = np.array(theme_colors(theme_id)['accent'])
    return int((np.abs(a - acc).max(axis=2) <= 40).sum()) == 0


def matches_reference(img, ref_name, theme_id='graphite', max_mean=3.0):
    """Against the design's reference render: every segment's colour exact and its 32 x 32 square in place, each text
    part's ink box within 1 px vertically, centred on the same x within 2 px and as wide within 5 % + 2 px (the
    compiled-in Geist Mono advances are whole pixels, the browser's fractional: a long mono-s line drifts by about
    0.4 px a character; the version string is "0.4.1" in the reference -- as many characters as this build's), and
    the whole frame close (anti-aliasing apart)."""
    ref = Image.open(os.path.join(REFERENCE, theme_id, ref_name + '.png')).convert('RGB')
    assert ring(img, theme_id) == ring(ref, theme_id), (ring(img, theme_id), ring(ref, theme_id))
    for k, region in PARTS.items():
        got, want = ink(img, region, theme_id), ink(ref, region, theme_id)
        assert (got is None) == (want is None), (ref_name, k, got, want)
        if got:
            assert abs(got[1] - want[1]) <= 1 and abs(got[3] - want[3]) <= 1, (ref_name, k, got, want)
            assert abs((got[0] + got[2]) - (want[0] + want[2])) <= 4, (ref_name, k, got, want)       # centre
            ww, gw = want[2] - want[0], got[2] - got[0]
            assert abs(gw - ww) <= 0.05 * ww + 2, (ref_name, k, got, want)
    for i, (x, y) in enumerate(SEG_XY):
        assert ink(img, (x - 4, y - 4, x + 36, y + 36), theme_id) == (x, y, x + 32, y + 32), i
    a = np.asarray(img.convert('L'), dtype=np.float64)
    b = np.asarray(ref.convert('L'), dtype=np.float64)
    keep = np.ones((H, W), dtype=bool)
    keep[443:462, :] = False                                      # (the version string's digits)
    mean = float(np.abs(a - b)[keep].mean())
    assert mean < max_mean, f'{ref_name}: mean difference {mean:.2f} from the reference'


# ------------------------------------------------------------------------------------------------ NVS
NVS_SZ = 0x21


def nvs_set_str(kb, namespace, key, text):
    """namespace/key = text as an NVS string (type SZ: a header entry with the data size and CRC, then the text and its
    NUL in the entries after it), written into the board's NVS partition the way ESP-IDF's NVS would -- as if an earlier
    boot had stored it. Between boots only (harness.nvs_set_u8's rules); any older value of the key is erased."""
    flash, base, size = kb.m.flash.data, harness.NVS_OFFSET, harness.NVS_SIZE
    data = text.encode() + b'\0'
    span = 1 + (len(data) + 31) // 32
    def part(): return bytes(flash[base:base + size])
    def program(off, b):
        for k, x in enumerate(b): flash[base + off + k] &= x
    def mark(po, i, state):
        program(po + 32 + i // 4, bytes([0xFF & ~((~state & 3) << ((i % 4) * 2))]))
    pages = [(po,) + struct.unpack_from('<II', flash, base + po) for po in range(0, size, harness.NVS_PAGE)]
    active = next((po for po, st, _ in pages if st == harness.NVS_ACTIVE), None)
    if active is None:
        active = next(po for po, st, _ in pages if st == harness.NVS_EMPTY_PAGE)
        seq = max([s for _, st, s in pages if st != harness.NVS_EMPTY_PAGE] or [-1]) + 1
        hdr = bytearray(struct.pack('<II', harness.NVS_ACTIVE, seq) + bytes([0xFE]) + b'\xFF' * 19 + b'\0\0\0\0')
        struct.pack_into('<I', hdr, 28, harness._nvs_crc(hdr[4:28]))
        program(active, hdr)
    def free(n):
        page = flash[base + active:base + active + harness.NVS_PAGE]
        used = [i for i in range(harness.NVS_ENTRIES) if harness._nvs_state(page, i) != 3]
        i = used[-1] + 1 if used else 0
        if i + n > harness.NVS_ENTRIES: raise RuntimeError('NVS test helper: the active page is full')
        return i
    def entry(ns, typ, sp, k, data8):
        e = bytearray(bytes([ns, typ, sp, 0xFF]) + b'\0' * 4 + k.encode().ljust(16, b'\0') + data8)
        struct.pack_into('<I', e, 4, harness._nvs_crc(e[0:4] + e[8:32]))
        return bytes(e)
    ns = harness._nvs_ns_index(part(), namespace)
    if ns is None:
        taken = {e[24] for _, _, _, e in harness._nvs_live(part()) if e[0] == 0 and e[1] == harness.NVS_U8}
        ns = next(n for n in range(1, 255) if n not in taken)
        i = free(1)
        program(active + 64 + 32 * i, entry(0, harness.NVS_U8, 1, namespace, bytes([ns]) + b'\xFF' * 7))
        mark(active, i, 2)
    for po, _, i, e in list(harness._nvs_live(part())):
        if e[0] == ns and harness._nvs_key(e) == key:
            for j in range(max(1, e[2])): mark(po, i + j, 0)
    i = free(span)
    hdr = entry(ns, NVS_SZ, span, key, struct.pack('<HHI', len(data), 0xFFFF, harness._nvs_crc(data)))
    program(active + 64 + 32 * i, hdr + data.ljust(32 * (span - 1), b'\xFF'))
    for j in range(span): mark(active, i + j, 2)
    return kb


THEME_NS, THEME_KEY = 'theme', 'neutral'      # the neutral-profile theme id (components/boot/boot_esp.c)


def store_theme(kb, theme_id):
    return nvs_set_str(kb, THEME_NS, THEME_KEY, theme_id)


# ------------------------------------------------------------------------------------------------ boots
def watched(fw=FW, theme=None, **kw):
    """A fresh machine with a Watch, the stored theme id written if given; not booted."""
    kb = Mass80(fw, **kw)
    if theme is not None: store_theme(kb, theme)
    return kb, Watch(kb)


def boot_to_home(fw=FW, theme=None, **kw):
    kb, w = watched(fw, theme, **kw)
    kb.boot()                                                    # app_main returns once Home is on the panel
    kb.run_ms(100)
    return kb, w


@pytest.fixture(scope='module')
def plain():
    """One power-on with nothing stored, watched from reset to Home."""
    return boot_to_home()


def cut_frame(w, boot=0):
    """(ms, index) of the first frame of this boot that is not the start-up screen (lit), i.e. Home after the cut."""
    fr = w.frames_of(boot)
    for i, (ms, d, img) in enumerate(fr):
        if d and not is_start_up_screen(img): return ms, i
    return None, None


# ------------------------------------------------------------------------------------------------ tests
pytestmark = requires_fw


def test_drawn_before_the_backlight_turns_on(plain):
    """The backlight leaves 0 only once the start-up screen is in the frame buffer -- its first full repaint has been
    flushed -- and that is its start look (segment 1 waiting, nothing lit, wordmark, version)."""
    kb, w = plain
    assert_healthy(kb)
    t_lit, fb = w.lit_at()
    assert t_lit is not None
    assert is_start_up_screen(fb)
    check_look(fb, 'graphite', {'lit': 0, 'waiting': 0})
    before = w.flushes_of(0, 0, t_lit)
    from test_m80fw_theme_seam import full_passes
    assert full_passes(before) >= 1                              # a whole frame drawn before the backlight
    shown = log_ms(kb, r'boot: start-up screen drawn at (\d+) ms')
    on = log_ms(kb, r'boot: backlight on at (\d+) ms')
    assert shown is not None and on is not None and shown <= on
    assert any(BOOT_TAG.match(l) for l in kb.lines)              # (what the safe-mode tests look for, absent there)


def test_first_lit_frame_is_the_start_up_screen(plain):
    """From power-on: no frame is ever presented lit before the start-up screen; the first lit one is the start-up
    screen (not blank, not half-drawn, not Home); every lit frame before the cut is the start-up screen."""
    kb, w = plain
    frames = w.frames_of(0)
    lit_frames = [(ms, img) for ms, d, img in frames if d]
    assert lit_frames
    ms0, first = lit_frames[0]
    assert is_start_up_screen(first)
    check_look(first, 'graphite', {'lit': 0, 'waiting': 0})
    t_cut, i_cut = cut_frame(w)
    assert t_cut is not None
    for ms, d, img in frames:
        if d and ms < t_cut: assert is_start_up_screen(img), ms
    assert all(not d for ms, d, img in frames if ms < ms0)       # dark before


def test_ring_follows_the_stages_then_holds_then_cuts(plain):
    """Each lit frame shows no more than the stages completed by then (fill rule), the count only grows; all twelve
    after the last stage, for at least motion.boot-hold, the start-up screen up at least motion.boot-min from the
    backlight; then Home in exactly one full repaint, with nothing of the start-up screen left."""
    kb, w = plain
    st = stage_times(kb)
    assert [s for s in STAGES if (s, 'done') in st] == list(STAGES)
    done = [st[(s, 'done')] for s in STAGES]
    assert done == sorted(done)
    t_lit, _ = w.lit_at()
    t_cut, i_cut = cut_frame(w)
    prev = 0
    for ms, d, img in w.frames_of(0):
        if not d or ms >= t_cut: continue
        n = lit(img)
        k = sum(1 for t in done if t <= ms)
        assert n <= FILL[k], (ms, n, k)                          # never ahead of the real stages
        assert n >= prev
        prev = n
    assert prev == 12                                            # the done look was shown
    all_lit = [ms for ms, d, img in w.frames_of(0) if d and ms < t_cut and lit(img) == 12]
    t_done = log_ms(kb, r'boot: start-up done at (\d+) ms')
    assert t_done is not None and all_lit[0] >= t_done
    cut_ms = log_ms(kb, r'boot: cut to Home at (\d+) ms')
    assert cut_ms - t_lit >= MIN_MS and cut_ms - t_done >= HOLD_MS
    assert cut_ms <= max(t_done + HOLD_MS, t_lit + MIN_MS) + SLACK_MS
    assert t_cut - all_lit[0] >= HOLD_MS - 17                    # all twelve on the panel for the hold (frame steps)
    # the cut: one full repaint, and then Home. The panel scans the frame buffer out while LVGL writes the repaint's
    # strips, so a refresh may catch it half-way (more of the UI exists since the wave-2 integration, and a strip takes
    # longer): such frames are row for row the start-up screen's or Home's, nothing else
    from test_m80fw_theme_seam import assert_one_full_repaint
    import numpy as np
    fr = w.frames_of(0)
    final = kb.image()
    i_home = next(i for i in range(i_cut, len(fr)) if fr[i][2].tobytes() == final.tobytes())
    before_cut = np.asarray(fr[i_cut - 1][2].convert('RGB'))
    after_cut = np.asarray(final.convert('RGB'))
    for ms, d, img in fr[i_cut:i_home]:
        a = np.asarray(img.convert('RGB'))
        rows_ok = [(a[y] == before_cut[y]).all() or (a[y] == after_cut[y]).all() for y in range(H)]
        assert all(rows_ok), f'frame at {ms} ms is neither the start-up screen nor Home, row for row'
    assert i_home - i_cut <= 1                                   # caught half-way at most once
    rects = w.flushes_of(0, cut_ms - 1, fr[i_home][0])
    assert_one_full_repaint([r for r in rects if r[0] >= cut_ms - 1], 'cut to Home')
    assert fr[-1][2].tobytes() == final.tobytes()                # and it stays: Home, unchanged
    hello(kb)
    d = kb.link_get('dbg.boot')
    assert d['look'] == 'home' and d['theme'] == 'graphite' and d['stored'] is None and d['lit'] == 0
    assert [s[0] for s in d['stages']] == list(STAGES)
    assert all(s[1] is not None and s[2] is not None and s[1] <= s[2] for s in d['stages'])
    assert abs(d['lit_ms'] - t_lit) <= 2
    assert d['home_ms'] == cut_ms


def test_start_up_ends_with_home_on_the_panel(plain):
    """app_main returns ("ready") only once the cut is drawn: the frame then is Home, in the default theme."""
    kb, w = plain
    ready = next(i for i, l in enumerate(kb.lines) if 'm80fw: ready' in l)
    cut = next(i for i, l in enumerate(kb.lines) if 'boot: cut to Home at' in l)
    assert cut < ready
    hello(kb)
    assert kb.link_get('dbg.screen') == 'home'
    assert kb.link_get('dbg.theme')['repaints'] == 0             # the start-up screen never touches the theme seam


@pytest.mark.parametrize('theme_id', THEMES)
def test_colours_and_radius_of_the_stored_builtin(theme_id):
    """The stored built-in theme id (NVS theme/neutral, a string) colours the start-up screen from its first frame,
    corners from its radius set; Home is not affected by it here (applying it to the UI is the theme component's)."""
    kb, w = watched(theme=theme_id)
    kb.boot()
    t, fb = w.lit_at()
    tk = theme_colors(theme_id)
    assert is_start_up_screen(fb, theme_id)
    check_look(fb, theme_id, {'lit': 0, 'waiting': 0})
    assert fb.getpixel((5, 5)) == tk['bg']
    assert segment_corner_radius(fb, 1, theme_id) in (RADIUS[theme_id] - 2, RADIUS[theme_id] - 1)
    assert any(f'boot: theme {theme_id} (stored id: "{theme_id}")' in l for l in kb.lines)
    hello(kb)
    d = kb.link_get('dbg.boot')
    assert (d['theme'], d['stored']) == (theme_id, theme_id)
    done = [img for ms, dd, img in w.frames_of(0) if dd and is_start_up_screen(img, theme_id) and
            lit(img, theme_id) == 12]
    assert done and ring(done[0], theme_id) == ['accent'] * 12


@pytest.mark.parametrize('case', ['nothing', 'unknown', 'empty', 'too_long', 'wrong_type', 'user_theme_id'])
def test_anything_else_stored_is_graphite(case):
    """No key, an id that is not a built-in (a user theme's included), an empty one, one longer than 32 bytes, a value
    of another type: Graphite, and start-up goes on as usual. Reading never writes NVS (no namespace is created)."""
    kb = Mass80(FW)
    stored = {'nothing': None, 'unknown': 'aurora', 'empty': '', 'too_long': 'x' * 40, 'wrong_type': None,
              'user_theme_id': 'tide'}[case]
    if stored is not None: store_theme(kb, stored)
    if case == 'wrong_type': kb.nvs_set_u8(THEME_NS, THEME_KEY, 1)
    w = Watch(kb)
    kb.boot()
    t, fb = w.lit_at()
    check_look(fb, 'graphite', {'lit': 0, 'waiting': 0})
    assert fb.getpixel((5, 5)) == theme_colors('graphite')['bg']
    hello(kb)
    d = kb.link_get('dbg.boot')
    assert d['theme'] == 'graphite'
    assert d['stored'] == ({'unknown': 'aurora', 'empty': '', 'user_theme_id': 'tide'}.get(case))
    if case == 'nothing':
        part = bytes(kb.m.flash.data[harness.NVS_OFFSET:harness.NVS_OFFSET + harness.NVS_SIZE])
        assert harness._nvs_ns_index(part, THEME_NS) is None
    assert d['look'] == 'home'
    assert_healthy(kb)


def test_touch_does_nothing_on_it():
    """A swipe across the start-up screen does not turn a page, and a finger still down at the cut does not press
    anything on Home: Home after the cut is exactly the Home of an untouched start."""
    kb, w = watched()
    kb.wait_log(r'boot: backlight on at')                        # (after the safe-mode decision: not a finger hold)
    for i in range(13):
        kb.touch_down(420 - 30 * i, 240).run_ms(20)              # right to left, as a page swipe
    kb.touch_down(186, 446)                                      # held on Home's indicator band through the cut
    kb.wait_log(r'boot: cut to Home at', timeout_ms=5000)
    kb.run_ms(300)
    kb.touch_up()
    kb.run_ms(600)
    hello(kb)
    assert kb.link_get('dbg.screen') == 'home'
    assert kb.reset_count == 0
    assert_healthy(kb)


# ------------------------------------------------------------------------------------------------ restart looks
def restart(mode, theme=None):
    """Boot to Home, then control.REBOOT `mode`: the machine, its Watch and the virtual ms of the request."""
    kb, w = boot_to_home(theme=theme, faults='firmware')
    hello(kb)
    hold_lit(kb)
    kb.run_ms(300)
    t = kb.ms
    assert kb.link_request(CONTROL, REBOOT, {'mode': mode}) == {}
    return kb, w, t


@pytest.mark.parametrize('mode', ['normal', 'safe', 'bootloader'])
def test_restart_look_before_the_reset(mode):
    """REBOOT: the start-up screen with no waiting segment and "RESTARTING" ("RESTARTING IN SAFE MODE"; "bootloader":
    "RESTARTING IN FLASH MODE", boot.md "Flash mode requested"), drawn as one full repaint while the reply leaves, on
    the panel before the reset -- which comes when it always did (200 ms after the request); the next start begins at
    the start look (safe mode: the safe-mode screen, never this one; flash mode, "bootloader": the flash-mode
    screen)."""
    kb, w, t = restart(mode)
    n = len(kb.lines)
    r = kb.wait_reset(timeout_ms=3000)
    assert r['kind'] == 'cpu'
    reset_ms = r['ms']
    assert 200 <= reset_ms + 1 - t <= 200 + 60, reset_ms - t      # not delayed by the restart look (resets are
                                                                  # recorded in whole ms, rounded down)
    before = [(ms, img) for ms, d, img in w.frames_of(0) if ms >= t]
    assert before, 'no frame between the request and the reset'
    look = before[-1][1]
    check_look(look, 'graphite', {'lit': 0, 'line': True})
    want = {'normal': 'RESTARTING', 'safe': 'RESTARTING IN SAFE MODE', 'bootloader': 'RESTARTING IN FLASH MODE'}[mode]
    assert [l.split('boot: restart look: ', 1)[1].strip() for l in kb.lines if 'boot: restart look: ' in l] == [want]
    x0, _, x1, _ = ink(look, PARTS['line'])
    assert abs((x0 + x1) / 2 - 240) <= 1.5                        # centred
    assert 8 * len(want) <= x1 - x0 <= 10 * len(want), (x0, x1)  # one line, every character (Geist Mono, ~9 px)
    from test_m80fw_theme_seam import assert_one_full_repaint
    assert_one_full_repaint(w.flushes_of(0, t, reset_ms + 1), f'restart look ({mode})')
    if mode == 'normal':
        check_golden(look, 'boot_restart')
        matches_reference(look, 'boot-restart')
        kb.wait_log(r'boot: cut to Home at', timeout_ms=10_000)
        t1, fb = w.lit_at(1)
        check_look(fb, 'graphite', {'lit': 0, 'waiting': 0})      # the next start begins at boot-start
    elif mode == 'safe':
        check_golden(look, 'boot_restart_safe')
        kb.wait_log(r'safemode: safe mode screen up', timeout_ms=10_000)
        kb.run_ms(500)
        safe = max(i for i, l in enumerate(kb.lines) if 'safemode: boot:' in l)
        assert not any(BOOT_TAG.match(l) for l in kb.lines[safe:]), 'the start-up screen ran in safe mode'
        assert not any(is_start_up_screen(img) for ms, d, img in w.frames_of(1))
    else:                                     # flash mode (hw-fix1, 0.1.1): safe mode for the flashing tool, no ROM flag
        check_golden(look, 'boot_restart_flash')
        matches_reference(look, 'boot-restart-flash')
        assert not kb.m.download_mode_requested
        kb.wait_log(r'safemode: flash mode screen up', timeout_ms=10_000)
        kb.run_ms(500)
        safe = max(i for i, l in enumerate(kb.lines) if 'safemode: boot:' in l)
        assert not any(BOOT_TAG.match(l) for l in kb.lines[safe:]), 'the start-up screen ran in flash mode'
        assert not any(is_start_up_screen(img) for ms, d, img in w.frames_of(1))


# ------------------------------------------------------------------------------------------------ safe mode
def enter_safe(cause):
    """Power on into safe mode by `cause`, watched from reset; returns (kb, watch, boot index of the safe boot)."""
    from test_m80fw_safemode import armed, rtc_record
    kb = Mass80(FW, sdcard='')
    if cause == 'panel_removed':
        armed(kb).set_panel(False)
    elif cause == 'finger_held':
        kb.touch_down(240, 240)
    elif cause == 'boot_loop':
        rtc_record(kb, boot_count=3)
        kb.m.request_reset('cpu', 0x0C, 'test: restart')         # boot 4 of a loop: a panic-like CPU reset
        kb.m.apply_reset()
    w = Watch(kb)
    kb.wait_log(r'safemode: safe mode screen up', timeout_ms=15_000)
    if cause == 'finger_held': kb.touch_up()
    kb.run_ms(1000)
    return kb, w


@pytest.mark.parametrize('cause', ['panel_removed', 'finger_held', 'boot_loop'])
def test_never_shown_by_a_start_that_ends_in_safe_mode(cause):
    """The safe-mode decision comes first and never returns into the normal start-up: the start-up screen is never
    drawn, its code never runs (no log line, no flush of it), and the first lit frame is the safe-mode screen.
    (Requested safe mode: test_restart_look_before_the_reset[safe].)"""
    kb, w = enter_safe(cause)
    start = max(i for i, l in enumerate(kb.lines) if 'safemode: boot:' in l)
    assert not any(BOOT_TAG.match(l) for l in kb.lines[start:]), 'the start-up screen component ran'
    lit_frames = [img for ms, d, img in w.frames_of(w.boot) if d]
    assert lit_frames
    assert not any(is_start_up_screen(img) for img in lit_frames)
    from test_m80fw_theme_seam_protect import fixed_colors
    assert lit_frames[0].getpixel((5, 5)) == fixed_colors()['bg']  # safe mode's own fixed black
    assert kb.reset_count in (0, 1)


# ------------------------------------------------------------------------------------------------ goldens
def test_start_and_done_match_the_design(plain):
    """The start look (the frame buffer as the backlight turns on) and the done look (all twelve lit) against the
    reference renders boot-start and boot-done (Graphite), and the goldens."""
    kb, w = plain
    t, start = w.lit_at()
    check_golden(start, 'boot_start')
    matches_reference(start, 'boot-start')
    t_cut, _ = cut_frame(w)
    done = [img for ms, d, img in w.frames_of(0) if d and ms < t_cut and lit(img) == 12][-1]
    check_golden(done, 'boot_done')
    matches_reference(done, 'boot-done')


@pytest.mark.parametrize('theme_id', ['slate', 'paper'])
def test_done_matches_the_design_in_other_themes(theme_id):
    kb, w = boot_to_home(theme=theme_id)
    done = [img for ms, d, img in w.frames_of(0) if d and is_start_up_screen(img, theme_id) and
            lit(img, theme_id) == 12][-1]
    check_golden(done, f'boot_done_{theme_id}')
    matches_reference(done, 'boot-done', theme_id)
