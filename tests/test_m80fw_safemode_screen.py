"""The safe-mode screen (design/components/keyboard/safe-mode-screen.md) for every cause the firmware reports -- boot
loop, requested, M-Panel removed, finger held -- and the flash-mode screen
(design/components/keyboard/flash-mode-screen.md: REBOOT "bootloader", Settings' "Enter flash mode", safe mode's
Flash mode button): fixed colours and rectangles only, compiled-in Geist only, the layout of the design to the pixel
where LVGL can match it, against the design's reference renders (design/reference/png/
keyboard/graphite/safe-mode*.png) for the three causes that have one (the home hold's too); the pressed look and a
press that slides off.
Triggers and the buttons' effects: tests/test_m80fw_safemode.py."""
import os, re, sys
import numpy as np
import pytest
from PIL import Image

sys.path.insert(0, os.path.dirname(__file__))
from m80fw_util import FW, ROOT, requires_fw, Mass80, hello, check_golden, assert_healthy, CONTROL, REBOOT  # noqa
from test_m80fw_safemode import rtc_record, in_safe_mode, armed, touch_ready, START_NORMALLY, FLASH_MODE  # noqa: E402
from test_m80fw_theme_seam_protect import fixed_colors, flat_colors, rgb  # noqa: E402

pytestmark = requires_fw
W = H = 480
REFERENCE = os.path.join(ROOT, 'design', 'reference', 'png', 'keyboard', 'graphite')
CAUSES = ('boot_loop', 'requested', 'panel_removed', 'finger_held')
WHY = {'boot_loop': '3 failed starts', 'requested': 'requested', 'panel_removed': 'M-Panel removed',
       'finger_held': 'finger held', 'home_hold': 'held on Home'}
REF = {'boot_loop': 'safe-mode.png', 'panel_removed': 'safe-mode-panel.png', 'home_hold': 'safe-mode-home-hold.png'}
# the reference draws another start's USB line than the emulator's (the M-Panel one: "back on the cable after 1.0 s off",
# where the emulator's power-on reads "on the cable"; the home hold's restart takes the connector back as the
# reference's does)
REF_USB_DIFFERS = {'panel_removed'}
# the whole frame's mean difference from the reference: text a pixel or two off (LVGL places glyphs on whole pixels,
# the browser on fractions), so it grows with the amount of text -- the home hold's title and line 2 are the table's
# widest (354 and 394 px, safe-mode-screen.md; measured 4.99 where the boot loop's screen gives 4.10)
REF_MEAN_MAX = {'home_hold': 5.5}
BUTTONS = ((16, 312, 464, 384), (16, 392, 464, 464))                         # x0, y0, x1, y1 (exclusive)
# the parts of the screen and where the design puts them (header row 16-40, the USB line 48-68, title 196-220, lines
# 228-288)
PARTS = {'label': (0, 8, 240, 46), 'version': (240, 8, 480, 46), 'usb': (0, 46, 480, 70), 'title': (0, 190, 480, 224),
         'line 1': (0, 226, 480, 248), 'line 2': (0, 248, 480, 268), 'line 3': (0, 268, 480, 290),
         'start': (20, 316, 460, 380), 'flash': (20, 396, 460, 460)}


def enter(cause, theme=None):
    """A machine in safe mode for `cause` (theme: applied before, where the cause allows a normal boot first), its
    screen up."""
    kb = Mass80(FW, sdcard='')
    n = 0
    if cause == 'panel_removed':
        armed(kb).set_panel(False)                           # the trigger only fires on a unit that has seen a panel
    elif cause == 'finger_held':
        kb.touch_down(240, 240)
        kb.wait_log(re.escape('SAFE MODE (finger held)'), timeout_ms=10_000)
        kb.touch_up()
    elif cause == 'home_hold':                               # trigger 5: 3 s still on Home after the start-up
        kb.wait_log(r'safemode: home hold: armed for 10 s on Home', timeout_ms=15_000)
        n = len(kb.lines)
        kb.touch_down(240, 200)
        kb.wait_reset(timeout_ms=4000)
        kb.touch_up()
    else:
        kb.boot()
        hello(kb)
        if theme:
            assert kb.link_set('dbg.theme', {'id': theme}) == {}
            kb.run_ms(300)
        n = len(kb.lines)
        if cause == 'requested':
            assert kb.link_request(CONTROL, REBOOT, {'mode': 'safe'}) == {}
            kb.wait_reset(timeout_ms=2000)
        else:
            rtc_record(kb, boot_count=3)
            kb.m.request_reset('cpu', 0x0C, 'test: restart')
            kb.m.apply_reset()
    in_safe_mode(kb, WHY[cause], after=n)
    kb.wait_log(r'safemode: safe mode screen up')
    if kb.m.board.touch_attached: touch_ready(kb)              # the screen reset it (unless the finger check had)
    kb.run_ms(500)
    return kb


@pytest.fixture(scope='module')
def screens():
    return {c: enter(c).image() for c in CAUSES + ('home_hold',)}


def ink(img, region):
    x0, y0, x1, y1 = region
    a = np.asarray(img.convert('RGB'), dtype=np.int32)[y0:y1, x0:x1]
    ys, xs = np.nonzero((a != a[0, 0]).any(axis=2))
    if not len(xs):
        return None
    return (x0 + int(xs.min()), y0 + int(ys.min()), x0 + int(xs.max()) + 1, y0 + int(ys.max()) + 1)


@pytest.mark.parametrize('cause', CAUSES)
def test_golden(screens, cause):
    check_golden(screens[cause], 'safemode_' + cause)


@pytest.mark.parametrize('cause', CAUSES + ('home_hold',))
def test_fixed_colours_and_rectangles_only(screens, cause):
    img = screens[cause]
    fixed = fixed_colors()
    bg, text, muted = (np.array(fixed[k], dtype=np.float64) for k in ('bg', 'text', 'muted'))
    assert set(flat_colors(img)) <= {rgb(fixed['bg']), rgb(fixed['text']), rgb(fixed['muted'])}
    a = np.asarray(img.convert('RGB'), dtype=np.float64).reshape(-1, 3)

    def off_line(fg):                                    # distance from the bg -> fg blend line, per pixel
        d = fg - bg
        t = np.clip(((a - bg) @ d) / (d @ d), 0, 1)
        return np.abs(a - (bg + t[:, None] * d)).max(axis=1)
    assert (np.minimum(off_line(text), off_line(muted)) <= 8).all()   # anti-aliased text, no other colour
    px = {c for _, c in img.getcolors(W * H)}
    assert fixed['text'] in px and fixed['muted'] in px and fixed['bg'] in px


@pytest.mark.parametrize('cause', CAUSES + ('home_hold',))
def test_layout(screens, cause):
    """Everything left-aligned at x 16 within the margins; square 2 px outlines drawn inside 448 x 72 boxes 8 px
    apart, no fill; the message block directly above the buttons; one line per idea, none cut or wrapped."""
    img = screens[cause]
    a = np.asarray(img.convert('RGB'), dtype=np.int32)
    text, bg = np.array(fixed_colors()['text']), np.array(fixed_colors()['bg'])
    is_text = (a == text).all(axis=2)
    is_bg = (a == bg).all(axis=2)
    # the margins and the empty bands are background
    for region in ((0, 0, 480, 16), (0, 464, 480, 480), (0, 0, 16, 480), (464, 0, 480, 480), (16, 40, 464, 48),
                   (16, 68, 464, 196), (16, 288, 464, 312), (16, 384, 464, 392)):
        x0, y0, x1, y1 = region
        assert is_bg[y0:y1, x0:x1].all(), f'{cause}: something drawn in {region}'
    for x0, y0, x1, y1 in BUTTONS:
        for t in (0, 1):                                 # the outline: 2 px, square corners
            assert is_text[y0 + t, x0:x1].all() and is_text[y1 - 1 - t, x0:x1].all()
            assert is_text[y0:y1, x0 + t].all() and is_text[y0:y1, x1 - 1 - t].all()
        inner = is_bg[y0 + 2:y1 - 2, x0 + 2:x1 - 2]
        assert inner[:, :20].all() and inner[:, -20:].all() and inner[:4, :].all()   # no fill (label inside)
    boxes = {k: ink(img, r) for k, r in PARTS.items()}
    assert all(boxes.values()), boxes
    assert 16 <= boxes['label'][0] <= 17 and boxes['label'][1] >= 16 and boxes['label'][3] <= 40
    assert 460 <= boxes['version'][2] <= 464 and boxes['version'][1] >= 16 and boxes['version'][3] <= 40
    assert 16 <= boxes['usb'][0] <= 18 and boxes['usb'][1] >= 48 and boxes['usb'][3] <= 68 and boxes['usb'][2] <= 456
    assert 16 <= boxes['title'][0] <= 18 and boxes['title'][1] >= 196 and boxes['title'][3] <= 220
    for k, (top, bottom) in (('line 1', (228, 248)), ('line 2', (248, 268)), ('line 3', (268, 288))):
        x0, y0, x1, y1 = boxes[k]
        assert 16 <= x0 <= 18 and top <= y0 and y1 <= bottom, (k, boxes[k])
        assert x1 <= 456, (k, boxes[k])                  # fits 448 px with room to spare: never cut with "..."
    assert boxes['title'][2] <= 456
    assert 40 <= boxes['start'][0] <= 42 and 40 <= boxes['flash'][0] <= 42   # labels 24 px in
    for k, (y0, y1) in (('start', (312, 384)), ('flash', (392, 464))):       # vertically centred
        assert abs((boxes[k][1] - y0) - (y1 - boxes[k][3])) <= 4, (k, boxes[k])


@pytest.mark.parametrize('cause', sorted(REF))
def test_matches_the_design_reference(screens, cause):
    """Part by part against the reference render: tops, bottoms and left edges within a pixel; right edges within
    6 px (LVGL places glyphs on whole pixels, the browser on fractions); the version string differs ("0.4.1" in
    the reference, the build's own here) and is checked for its right edge only. Since the design hand-off of
    2026-11-15 the references draw the USB line and line 3 as the firmware writes them ("Flash mode gets the keyboard
    ready for the flashing tool."): both compared like the rest -- except where the reference's USB line is another
    start's (back on the cable after 1.0 s off) than the emulator's (on the cable), whose left edge, top and bottom
    only are. The home hold's screen (safe-mode-home-hold) is compared too; it has no golden of its own."""
    img, ref = screens[cause], Image.open(os.path.join(REFERENCE, REF[cause]))
    for k, region in PARTS.items():
        got, want = ink(img, region), ink(ref, region)
        if k == 'usb' and cause in REF_USB_DIFFERS:
            assert abs(got[0] - want[0]) <= 2 and abs(got[1] - want[1]) <= 1 and abs(got[3] - want[3]) <= 1, (got,
                                                                                                           want)
            continue
        if k == 'version':
            assert abs(got[2] - want[2]) <= 2 and abs(got[1] - want[1]) <= 1 and abs(got[3] - want[3]) <= 1, (got,
                                                                                                           want)
            continue
        assert abs(got[0] - want[0]) <= 2 and abs(got[1] - want[1]) <= 1 and abs(got[3] - want[3]) <= 1 \
            and abs(got[2] - want[2]) <= 6, f'{cause} {k}: ink {got}, reference {want}'
    a = np.asarray(img.convert('L'), dtype=np.float64)
    b = np.asarray(ref.convert('L'), dtype=np.float64)
    keep = np.ones((H, W), dtype=bool)
    keep[8:46, 240:480] = False                                               # (the version)
    if cause in REF_USB_DIFFERS: keep[46:70, :] = False                       # (another start's USB line)
    assert np.abs(a - b)[keep].mean() < REF_MEAN_MAX.get(cause, 4.5)          # (text a pixel or two off)


def test_causes_have_their_own_words(screens):
    """Each cause has its own title (the first idea line differs where the state differs)."""
    titles = {c: np.asarray(screens[c].convert('L'))[190:224].tobytes() for c in CAUSES}
    assert len(set(titles.values())) == len(CAUSES)
    lines = {c: np.asarray(screens[c].convert('L'))[226:290].tobytes() for c in CAUSES}
    assert lines['boot_loop'] != lines['panel_removed'] and lines['requested'] != lines['panel_removed']


def test_ignores_the_typeface():
    """Slate (typeface alexandria) applied before the restart: the screen is Geist, pixel for pixel the same as after
    graphite."""
    a = enter('requested', theme='slate').image()
    b = enter('requested', theme='graphite').image()
    assert a.tobytes() == b.tobytes()


def test_pressed_inverts_and_a_slide_off_cancels():
    """Held: the button fills with the text colour and its label turns background; sliding off lets go at once and
    the release does nothing; a press released inside acts (Start normally: a restart)."""
    kb = enter('panel_removed')
    fixed = fixed_colors()
    before = kb.image()
    kb.touch_down(*START_NORMALLY)
    kb.run_ms(300)
    img = kb.image()
    x0, y0, x1, y1 = BUTTONS[0]
    a = np.asarray(img.convert('RGB'), dtype=np.int32)
    assert (a[y0:y1, x0:x0 + 20] == fixed['text']).all() and (a[y0:y1, x1 - 20:x1] == fixed['text']).all()
    label = a[y0 + 20:y1 - 20, 40:200]
    assert (label == fixed['bg']).all(axis=2).sum() > 100                     # the label, inverted
    assert np.array_equal(a[BUTTONS[1][1]:BUTTONS[1][3]],
                          np.asarray(before.convert('RGB'), dtype=np.int32)[BUTTONS[1][1]:BUTTONS[1][3]])
    for y in range(340, 180, -20):                                            # slide up, off the button
        kb.touch_down(240, y)
        kb.run_ms(40)
    kb.run_ms(300)
    assert kb.image().tobytes() == before.tobytes()                           # not pressed any more
    kb.touch_up()
    kb.run_ms(1500)
    assert kb.reset_count == 0 and kb.image().tobytes() == before.tobytes()  # the release did nothing
    kb.tap(*START_NORMALLY)
    kb.wait_reset(timeout_ms=2000, since=0)
    assert any('start normally: restarting' in l for l in kb.lines)
    assert_healthy(kb)


# ------------------------------------------------------------------------------------------------ flash mode
FLASH_PARTS = {'label': (0, 8, 240, 46), 'version': (240, 8, 480, 46), 'title': (0, 270, 480, 304),
               'line 1': (0, 306, 480, 328), 'line 2': (0, 328, 480, 348), 'line 3': (0, 348, 480, 370)}
LEAVE = (240, 428)                                                           # "Leave flash mode", the lower box


def enter_flash(touch=True):
    """REBOOT bootloader from a normal boot: the flash-mode screen up (touch=False: the controller absent, the form
    without the button)."""
    kb = Mass80(FW, sdcard='')
    if not touch: kb.set_touch_controller(False)
    kb.boot()
    hello(kb)
    assert kb.link_request(CONTROL, REBOOT, {'mode': 'bootloader'}) == {}
    kb.wait_reset(timeout_ms=2000)
    kb.wait_log(re.escape('SAFE MODE (requested, flash mode)'), timeout_ms=10_000)
    kb.wait_log(r'safemode: flash mode screen up', timeout_ms=10_000)
    if touch: touch_ready(kb)
    kb.run_ms(500)
    return kb


@pytest.fixture(scope='module')
def flash_screens():
    return {'button': enter_flash(True).image(), 'plain': enter_flash(False).image()}


@pytest.mark.parametrize('form', ['button', 'plain'])
def test_flash_golden(flash_screens, form):
    check_golden(flash_screens[form], 'flashmode' if form == 'button' else 'flashmode_plain')


@pytest.mark.parametrize('form', ['button', 'plain'])
def test_flash_layout_and_colours(flash_screens, form):
    """The safe-mode screen's language: fixed colours, Geist, square corners; "FLASH MODE" and the version in the
    header row, the title at 276, three lines at 308-368, the one button in the lower safe-mode button's box -- only
    when touch works; otherwise y 392-464 stays empty. Nothing else on the screen."""
    img = flash_screens[form]
    fixed = fixed_colors()
    assert set(flat_colors(img)) <= {rgb(fixed['bg']), rgb(fixed['text']), rgb(fixed['muted'])}
    a = np.asarray(img.convert('RGB'), dtype=np.int32)
    is_text = (a == np.array(fixed['text'])).all(axis=2)
    is_bg = (a == np.array(fixed['bg'])).all(axis=2)
    empty = [(0, 0, 480, 16), (0, 464, 480, 480), (0, 0, 16, 480), (464, 0, 480, 480), (16, 40, 464, 276),
             (16, 368, 464, 392)]
    if form == 'plain': empty.append((16, 368, 464, 480))
    for x0, y0, x1, y1 in empty:
        assert is_bg[y0:y1, x0:x1].all(), f'{form}: something drawn in {(x0, y0, x1, y1)}'
    boxes = {k: ink(img, r) for k, r in FLASH_PARTS.items()}
    assert all(boxes.values()), boxes
    assert 16 <= boxes['label'][0] <= 17 and boxes['label'][1] >= 16 and boxes['label'][3] <= 40
    assert 460 <= boxes['version'][2] <= 464 and boxes['version'][1] >= 16 and boxes['version'][3] <= 40
    assert 16 <= boxes['title'][0] <= 18 and boxes['title'][1] >= 276 and boxes['title'][3] <= 300
    for k, (top, bottom) in (('line 1', (308, 328)), ('line 2', (328, 348)), ('line 3', (348, 368))):
        x0, y0, x1, y1 = boxes[k]
        assert 16 <= x0 <= 18 and top <= y0 and y1 <= bottom and x1 <= 456, (k, boxes[k])
    if form == 'button':
        x0, y0, x1, y1 = BUTTONS[1]
        for t in (0, 1):
            assert is_text[y0 + t, x0:x1].all() and is_text[y1 - 1 - t, x0:x1].all()
            assert is_text[y0:y1, x0 + t].all() and is_text[y0:y1, x1 - 1 - t].all()
        label = ink(img, (20, 396, 460, 460))
        assert 40 <= label[0] <= 42 and abs((label[1] - 392) - (464 - label[3])) <= 4


@pytest.mark.parametrize('form', ['button', 'plain'])
def test_flash_matches_the_design_reference(flash_screens, form):
    """Part by part against the design's reference renders (design/reference/png/keyboard/graphite/flash-mode.png,
    flash-mode-plain.png), with the safe-mode screen's tolerances: tops, bottoms and left edges within a pixel or two,
    right edges within 6 px; the version string differs ("0.4.1" in the reference) and is checked for its right edge,
    top and bottom only."""
    img = flash_screens[form]
    ref = Image.open(os.path.join(REFERENCE, 'flash-mode.png' if form == 'button' else 'flash-mode-plain.png'))
    parts = dict(FLASH_PARTS)
    if form == 'button': parts['button'] = (20, 396, 460, 460)
    for k, region in parts.items():
        got, want = ink(img, region), ink(ref, region)
        if k == 'version':
            assert abs(got[2] - want[2]) <= 2 and abs(got[1] - want[1]) <= 1 and abs(got[3] - want[3]) <= 1, (got,
                                                                                                           want)
            continue
        assert abs(got[0] - want[0]) <= 2 and abs(got[1] - want[1]) <= 1 and abs(got[3] - want[3]) <= 1 \
            and abs(got[2] - want[2]) <= 6, f'{form} {k}: ink {got}, reference {want}'
    a = np.asarray(img.convert('L'), dtype=np.float64)
    b = np.asarray(ref.convert('L'), dtype=np.float64)
    keep = np.ones((H, W), dtype=bool)
    keep[8:46, 240:480] = False                                               # (the version)
    assert np.abs(a - b)[keep].mean() < 4.5                                   # (text a pixel or two off)


def test_flash_forms_differ_only_in_lines_2_3_and_the_button(flash_screens):
    a = np.asarray(flash_screens['button'].convert('L'))
    b = np.asarray(flash_screens['plain'].convert('L'))
    assert (a[:328] == b[:328]).all()                                         # header, title, line 1 the same
    assert (a[328:368] != b[328:368]).any() and (a[392:464] != b[392:464]).any()


def test_safe_mode_flash_button_leads_to_the_flash_screen(flash_screens):
    """Safe mode's Flash mode: the same flash mode, in place (no restart): the flash-mode screen, pixel for pixel the
    one REBOOT bootloader shows."""
    kb = enter('panel_removed')
    kb.tap(*FLASH_MODE)
    kb.wait_log(r'safemode: flash mode screen up', timeout_ms=2000)
    kb.run_ms(1500)
    assert kb.reset_count == 0
    assert kb.image().tobytes() == flash_screens['button'].tobytes()


def test_leave_flash_mode_restarts_normally():
    kb = enter_flash(True)
    n0 = kb.reset_count
    kb.tap(*LEAVE)
    r = kb.wait_reset(timeout_ms=2000, since=n0)
    assert r['kind'] == 'cpu' and any('leave flash mode: restarting normally' in l for l in kb.lines)
    n = len(kb.lines)
    kb.wait_log(r'ui: screen: home', timeout_ms=10_000)
    assert not any('SAFE MODE' in l for l in kb.lines[n:])
    assert_healthy(kb)
