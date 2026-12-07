#!/usr/bin/env python3
"""Render the keyboard and desktop reference pages and review boards to PNG with headless Chrome.

    .venv/bin/python design/reference/render.py --all
    .venv/bin/python design/reference/render.py --screen deck --theme slate
    .venv/bin/python design/reference/render.py --board home --theme paper
    .venv/bin/python design/reference/render.py --desktop
    .venv/bin/python design/reference/render.py --desktop --page files --theme paper

Outputs, under design/reference/png/:
    keyboard/<theme>/<screen>.png      480 x 480, quantised to RGB565 with a 4 x 4 ordered dither
    keyboard/<theme>/<screen>-dim.png  the same at 15 % backlight (linear light x 0.15, gamma 2.2)
    review/keyboard-<theme>-<board>.png review board at device scale 2, not quantised, cropped to its content (for
                                       the owner; not committed)
    desktop/<theme>/<page>.png         one desktop window, 1200 x 760 at device scale 1, not quantised
    review/desktop-<theme>-<page>.png  the window on a dark board with a caption, device scale 2 (for the owner;
                                       not committed)

--desktop without --page renders every desktop page in graphite and, in the extra themes, the pages listed in
pages.js (RENDER_POLICY); with --page / --theme it renders exactly those (default theme graphite). The page list
comes from desktop/index.html?manifest=1.

--all renders every screen and board in graphite, and for the other themes the boards listed in screens.js
(RENDER.allThemesBoards) plus the screens on them, RENDER.allThemesScreens and RENDER.themeScreens[theme]. The screen,
board and theme lists come from screens.js
(index.html?manifest=1), so nothing here needs editing when a screen is added.

Chrome: $CHROME, else the macOS default location. Exits 77 when Chrome is not found. The keyboard pages use the
vendored fonts (design/assets/fonts/) and Lucide icons (design/assets/icons/), so keyboard rendering needs no network.
"""
import argparse
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import numpy as np
from PIL import Image

HERE = Path(__file__).resolve().parent
INDEX = HERE / 'keyboard' / 'index.html'
DESKTOP_INDEX = HERE / 'desktop' / 'index.html'
OUT = HERE / 'png'
DEFAULT_CHROME = '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome'
BOARD_BG = (0x0c, 0x0d, 0x10)
BOARD_W, BOARD_H, BOARD_PAD = 1040, 1400, 32  # CSS px; the window is taller than any board, then cropped
BAYER4 = np.array([[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]], dtype=np.float64)
DIM_LEVEL, GAMMA = 0.15, 2.2
WIN_W, WIN_H = 1200, 760          # desktop window, CSS px
DBOARD_PAD, DBOARD_CAP = 32, 32   # desktop board: margin, caption line (12 gap + 20 line)


def find_chrome():
    c = os.environ.get('CHROME') or DEFAULT_CHROME
    path = c if os.path.sep in c else shutil.which(c)
    if path and os.path.isfile(path) and os.access(path, os.X_OK):
        return path
    return None


def chrome_cmd(chrome, profile, extra, url):
    return [chrome, '--headless=new', '--disable-gpu', '--hide-scrollbars', '--no-first-run',
            '--no-default-browser-check', '--disable-extensions', '--user-data-dir=' + profile] + extra + [url]


def page_url(query, index=INDEX):
    return index.as_uri() + '?' + query


def _complete_png(path, w, h):
    """True when `path` is a whole PNG of w x h pixels (Chrome writes the screenshot before it tears down)."""
    try:
        with Image.open(path) as im:
            im.load()
            return im.size == (w, h)
    except Exception:
        return False


def screenshot(chrome, query, w, h, scale, out, attempts=3, index=INDEX):
    """One headless Chrome screenshot; retried, since parallel Chrome start-ups occasionally fail. On a loaded
    machine Chrome may also time out or trip its teardown watchdog after writing the screenshot; a complete PNG
    of the right size is accepted then."""
    out.parent.mkdir(parents=True, exist_ok=True)
    why = ''
    for _ in range(attempts):
        if out.exists():
            out.unlink()
        with tempfile.TemporaryDirectory(prefix='m80-chrome-') as profile:
            extra = ['--force-device-scale-factor=%d' % scale, '--window-size=%d,%d' % (w, h),
                     '--virtual-time-budget=6000', '--screenshot=' + str(out)]
            try:
                r = subprocess.run(chrome_cmd(chrome, profile, extra, page_url(query, index)),
                                   stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True, timeout=120)
            except subprocess.TimeoutExpired:
                if out.exists() and _complete_png(out, w * scale, h * scale):
                    return out
                why = 'timed out'
                continue
        if r.returncode == 0 and out.exists() and out.stat().st_size > 0:
            return out
        if out.exists() and _complete_png(out, w * scale, h * scale):
            return out  # written in full, then Chrome failed while shutting down
        tail = (r.stderr or '').strip().splitlines()[-1:] or ['']
        why = 'exit %d %s' % (r.returncode, tail[0][:200])
    raise RuntimeError('chrome failed for ?%s after %d attempts (%s)' % (query, attempts, why))


def manifest(chrome, index=INDEX):
    with tempfile.TemporaryDirectory(prefix='m80-chrome-') as profile:
        r = subprocess.run(chrome_cmd(chrome, profile, ['--virtual-time-budget=2000', '--dump-dom'], page_url('manifest=1', index)),
                           capture_output=True, text=True, timeout=120)
    m = re.search(r'<pre id="manifest">(.*?)</pre>', r.stdout, re.S)
    if not m:
        raise RuntimeError('could not read the manifest from %s' % index.relative_to(HERE))
    return json.loads(m.group(1).replace('&lt;', '<').replace('&gt;', '>').replace('&amp;', '&'))


# ---------- image processing ----------

def _levels(bits):
    """The 8-bit values a channel of `bits` bits expands to: (q << (8 - bits)) | (q >> (2 * bits - 8))."""
    return np.array([(q << (8 - bits)) | (q >> (2 * bits - 8)) for q in range(1 << bits)], dtype=np.float64)


def quantise565(img):
    """RGB565 with a 4 x 4 ordered (Bayer) dither. Between the two nearest representable levels, a pixel takes
    the upper one when its position in the interval exceeds the Bayer threshold. A colour already on an RGB565
    level (every token colour is snapped) stays exactly flat."""
    a = np.asarray(img.convert('RGB'), dtype=np.float64)
    h, w, _ = a.shape
    thr = np.tile((BAYER4 + 0.5) / 16.0, (h // 4 + 1, w // 4 + 1))[:h, :w]
    out = np.empty_like(a)
    for c, bits in enumerate((5, 6, 5)):
        lv = _levels(bits)
        v = a[..., c]
        idx = np.clip(np.searchsorted(lv, v, side='right') - 1, 0, len(lv) - 2)
        lo, hi = lv[idx], lv[idx + 1]
        frac = (v - lo) / (hi - lo)
        out[..., c] = np.where(frac > thr, hi, lo)
    return Image.fromarray(out.astype(np.uint8), 'RGB')


def dim(img, level=DIM_LEVEL, gamma=GAMMA):
    """Simulated backlight: to linear light (gamma 2.2), scale by `level`, back to gamma-encoded 8-bit."""
    a = np.asarray(img.convert('RGB'), dtype=np.float64) / 255.0
    d = np.power(np.power(a, gamma) * level, 1.0 / gamma)
    return Image.fromarray(np.clip(np.round(d * 255.0), 0, 255).astype(np.uint8), 'RGB')


def crop_board(img, scale, height=None):
    """Crop a board screenshot to its content height: the height the page measured (CSS px), else the last
    row that differs from the page background plus the bottom padding."""
    if height:
        return img.crop((0, 0, img.width, min(img.height, int(height) * scale)))
    a = np.asarray(img.convert('RGB'), dtype=np.int16)
    diff = np.abs(a - np.array(BOARD_BG, dtype=np.int16)).max(axis=2)
    rows = np.nonzero(diff.max(axis=1) > 8)[0]
    bottom = int(rows[-1]) + 1 if len(rows) else img.height
    return img.crop((0, 0, img.width, min(img.height, bottom + BOARD_PAD * scale)))


# ---------- jobs ----------

def render_screen(chrome, theme, screen, tmp):
    raw = screenshot(chrome, 'screen=%s&theme=%s' % (screen, theme), 480, 480, 1, Path(tmp) / ('%s-%s.png' % (theme, screen)))
    with Image.open(raw) as im:
        im = im.convert('RGB')
        if im.size != (480, 480):
            raise RuntimeError('%s/%s rendered at %dx%d, expected 480x480' % (theme, screen, im.width, im.height))
        q = quantise565(im)
    d = OUT / 'keyboard' / theme
    d.mkdir(parents=True, exist_ok=True)
    q.save(d / ('%s.png' % screen), optimize=True)
    dim(q).save(d / ('%s-dim.png' % screen), optimize=True)
    return 'keyboard/%s/%s.png (+ -dim)' % (theme, screen)


def render_board(chrome, theme, board, tmp, height=None):
    win_h = max(BOARD_H, int(height) + 8) if height else BOARD_H  # boards with more than two rows need a taller window
    raw = screenshot(chrome, 'board=%s&theme=%s' % (board, theme), BOARD_W, win_h, 2, Path(tmp) / ('board-%s-%s.png' % (theme, board)))
    with Image.open(raw) as im:
        out = crop_board(im.convert('RGB'), 2, height)
    d = OUT / 'review'  # ignored by git: review boards are for the owner, not the record
    d.mkdir(parents=True, exist_ok=True)
    name = 'keyboard-%s-%s.png' % (theme, board)
    out.save(d / name, optimize=True)
    return 'review/%s (%dx%d)' % (name, out.width, out.height)


def render_desktop_page(chrome, theme, page, tmp):
    raw = screenshot(chrome, 'page=%s&theme=%s' % (page, theme), WIN_W, WIN_H, 1, Path(tmp) / ('d-%s-%s.png' % (theme, page)),
                     index=DESKTOP_INDEX)
    with Image.open(raw) as im:
        im = im.convert('RGB')
        if im.size != (WIN_W, WIN_H):
            raise RuntimeError('desktop %s/%s rendered at %dx%d, expected %dx%d' % (theme, page, im.width, im.height, WIN_W, WIN_H))
        d = OUT / 'desktop' / theme
        d.mkdir(parents=True, exist_ok=True)
        im.save(d / ('%s.png' % page), optimize=True)
    return 'desktop/%s/%s.png' % (theme, page)


def render_desktop_board(chrome, theme, page, tmp):
    w, h = WIN_W + 2 * DBOARD_PAD, WIN_H + 2 * DBOARD_PAD + DBOARD_CAP
    raw = screenshot(chrome, 'page=%s&theme=%s&board=1' % (page, theme), w, h, 2, Path(tmp) / ('db-%s-%s.png' % (theme, page)),
                     index=DESKTOP_INDEX)
    with Image.open(raw) as im:
        im = im.convert('RGB')
        if im.size != (2 * w, 2 * h):
            raise RuntimeError('desktop board %s/%s rendered at %dx%d, expected %dx%d' % (theme, page, im.width, im.height, 2 * w, 2 * h))
        d = OUT / 'review'
        d.mkdir(parents=True, exist_ok=True)
        name = 'desktop-%s-%s.png' % (theme, page)
        im.save(d / name, optimize=True)
    return 'review/%s (%dx%d)' % (name, 2 * w, 2 * h)


def plan_desktop(m, pages, themes):
    """[(theme, page)]: the requested pages and themes, or the default policy (every page in the main theme, the
    extra pages in the extra themes)."""
    if pages or themes:
        return [(t, p) for t in (themes or ['graphite']) for p in (pages or m['pages'])]
    pol = m['render']
    jobs = [(pol['allPagesTheme'], p) for p in m['pages']]
    jobs += [(t, p) for t in pol['extraThemes'] for p in pol['extraPages']]
    return jobs


def run_desktop(chrome, args, ap):
    m = manifest(chrome, DESKTOP_INDEX)
    for t in args.theme:
        if t not in m['themes']:
            ap.error('unknown theme %s (themes: %s)' % (t, ', '.join(m['themes'])))
    for p in args.page:
        if p not in m['pages']:
            ap.error('unknown page %s (pages: %s)' % (p, ', '.join(m['pages'])))
    jobs = plan_desktop(m, args.page, args.theme)
    failed = 0
    with tempfile.TemporaryDirectory(prefix='m80-render-') as tmp, ThreadPoolExecutor(max_workers=max(1, args.jobs)) as pool:
        futs = [pool.submit(render_desktop_page, chrome, t, p, tmp) for t, p in jobs]
        if not args.no_review:
            futs += [pool.submit(render_desktop_board, chrome, t, p, tmp) for t, p in jobs]
        for f in futs:
            try:
                print('wrote ' + f.result())
            except Exception as e:  # report every failure, then exit non-zero
                failed += 1
                print('error: %s' % e, file=sys.stderr)
    print('render: %d desktop pages, %d review boards, %d failed' % (len(jobs), 0 if args.no_review else len(jobs), failed))
    return 1 if failed else 0


def plan_all(m):
    screens, boards = [], []
    fixed = set(m['render']['fixedScreens'])
    for theme in m['themes']:
        if theme == 'graphite':
            names = list(m['screens'])
            bnames = list(m['boards'])
        else:
            bnames = list(m['render']['allThemesBoards'])
            names = [s for b in bnames for s in m['boards'][b] if s not in fixed]
            names += [s for s in m['render'].get('allThemesScreens', []) if s not in fixed]
            names += [s for s in m['render'].get('themeScreens', {}).get(theme, []) if s not in fixed]
        seen = set()
        screens += [(theme, s) for s in names if not (s in seen or seen.add(s))]
        boards += [(theme, b) for b in bnames]
    return screens, boards


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split('\n\n')[0])
    ap.add_argument('--all', action='store_true', help='render every screen and board (see the policy above)')
    ap.add_argument('--screen', action='append', default=[], help='screen id (repeatable)')
    ap.add_argument('--board', action='append', default=[], help='board name (repeatable)')
    ap.add_argument('--theme', action='append', default=[], help='theme id (repeatable; default graphite)')
    ap.add_argument('--desktop', action='store_true', help='render the desktop pages instead of the keyboard screens')
    ap.add_argument('--page', action='append', default=[], help='desktop page id (repeatable; with --desktop)')
    ap.add_argument('--no-review', action='store_true', help='with --desktop: skip the 2x review boards')
    ap.add_argument('-j', '--jobs', type=int, default=4, help='parallel Chrome processes (default 4)')
    args = ap.parse_args(argv)

    chrome = find_chrome()
    if not chrome:
        print('render.py: Google Chrome not found (set $CHROME to its executable); skipping', file=sys.stderr)
        return 77
    if args.desktop:
        if args.all or args.screen or args.board:
            ap.error('--desktop cannot be combined with --all, --screen or --board')
        return run_desktop(chrome, args, ap)
    if args.page or args.no_review:
        ap.error('--page and --no-review need --desktop')
    if not (args.all or args.screen or args.board):
        ap.error('nothing to do: give --all, --screen, --board or --desktop')

    m = manifest(chrome)
    if args.all:
        screens, boards = plan_all(m)
    else:
        themes = args.theme or ['graphite']
        for t in themes:
            if t not in m['themes']:
                ap.error('unknown theme %s (themes: %s)' % (t, ', '.join(m['themes'])))
        for s in args.screen:
            if s not in m['screens']:
                ap.error('unknown screen %s' % s)
        for b in args.board:
            if b not in m['boards']:
                ap.error('unknown board %s (boards: %s)' % (b, ', '.join(m['boards'])))
        screens = [(t, s) for t in themes for s in args.screen]
        boards = [(t, b) for t in themes for b in args.board]

    failed = 0
    with tempfile.TemporaryDirectory(prefix='m80-render-') as tmp, ThreadPoolExecutor(max_workers=max(1, args.jobs)) as pool:
        heights = m.get('boardHeights', {})
        futs = [pool.submit(render_screen, chrome, t, s, tmp) for t, s in screens]
        futs += [pool.submit(render_board, chrome, t, b, tmp, heights.get(b)) for t, b in boards]
        for f in futs:
            try:
                print('wrote ' + f.result())
            except Exception as e:  # report every failure, then exit non-zero
                failed += 1
                print('error: %s' % e, file=sys.stderr)
    print('render: %d screens, %d boards, %d failed' % (len(screens), len(boards), failed))
    return 1 if failed else 0


if __name__ == '__main__':
    sys.exit(main())
