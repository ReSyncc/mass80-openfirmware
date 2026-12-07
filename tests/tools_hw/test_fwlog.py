"""The firmware's words the tools read (tools/hw/hw_fwlog.py) are still the firmware's: every log format, screen text,
id, dbg.safemode key and timing constant in the table is checked against the C source that prints it, after the
compiler's own concatenation of adjacent string literals (PRIu32 & co. as their conversion). A changed sentence in the
firmware fails here, not as a silent "not seen" on the keyboard. The 0.1.0 formats are checked against what the unit
really printed on the first flash (copied below from ~/m80-first/boot1.log and m80d-session.log)."""
import os
import re

import pytest

import hw_bootlog as B
import hw_fwlog as L

REPO = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
FW = os.path.join(REPO, "firmware")

PRI = {"PRIu32": "u", "PRId32": "d", "PRIX32": "X", "PRIx32": "x", "PRIu8": "u", "PRIu16": "u", "PRId64": "lld",
       "PRIu64": "llu"}
_TOKEN = re.compile(r'"(?:[^"\\\n]|\\.)*"|\b(?:%s)\b' % "|".join(PRI))
_ESC = {"n": "\n", "t": "\t", "\\": "\\", '"': '"', "'": "'", "0": "\0"}


def strip_comments(src):
    """C source without comments; string and character literals are kept as they are."""
    out, i, n = [], 0, len(src)
    while i < n:
        c = src[i]
        if c == '"' or c == "'":
            j = i + 1
            while j < n and src[j] != c:
                j += 2 if src[j] == "\\" else 1
            out.append(src[i:j + 1])
            i = j + 1
        elif src.startswith("/*", i):
            j = src.find("*/", i + 2)
            i = n if j < 0 else j + 2
            out.append(" ")
        elif src.startswith("//", i):
            j = src.find("\n", i)
            i = n if j < 0 else j
        else:
            out.append(c)
            i += 1
    return "".join(out)


def literals(path):
    """Every string the C compiler sees: runs of adjacent literals and PRI macros, concatenated."""
    src = strip_comments(open(path, encoding="utf-8").read())
    runs, cur, end = [], [], None
    for m in _TOKEN.finditer(src):
        if cur and src[end:m.start()].strip():
            runs.append("".join(cur))
            cur = []
        t = m.group(0)
        if t.startswith('"'):
            cur.append(re.sub(r"\\(.)", lambda e: _ESC.get(e.group(1), e.group(1)), t[1:-1]))
        else:
            cur.append(PRI[t])
        end = m.end()
    if cur:
        runs.append("".join(cur))
    return set(runs)


_CACHE = {}


def lits(rel):
    p = os.path.normpath(os.path.join(FW, rel))
    if p not in _CACHE:
        _CACHE[p] = literals(p)
    return _CACHE[p]


def test_the_extractor_concatenates_like_the_compiler(tmp_path):
    p = tmp_path / "x.c"
    p.write_text('ESP_LOGI(TAG, "a %" PRIu32 " b" /* c */ "d", x);\nputs("e\\"f"); // "g"\nchar *y = "h" ? "i" : "j";\n')
    assert literals(str(p)) == {"a %u bd", 'e"f', "h", "i", "j"}


@pytest.mark.parametrize("key", sorted(L.FORMATS))
def test_every_log_format_is_printed_by_its_source(key):
    f = L.FORMATS[key]
    assert f.fmt in lits(f.src), "%s: %r is no longer a format in firmware/%s" % (key, f.fmt, f.src)
    if f.groups is not None:
        assert len(f.groups) == len(L.conversions(f.fmt)), key


@pytest.mark.parametrize("key", sorted(L.TEXTS))
def test_every_fixed_text_is_in_its_source(key):
    text, src = L.TEXTS[key]
    assert text in lits(src), "%s: %r is no longer a string in firmware/%s" % (key, text, src)


def test_ids_and_dbg_keys_are_the_firmwares():
    for kind, ids in (("reason", L.REASON_IDS), ("touch", L.TOUCH_IDS), ("usb_found", L.USB_FOUND_IDS),
                      ("home_state", L.HOME_STATE_IDS), ("home_end", L.HOME_END_IDS)):
        src = lits(L.ID_SOURCES[kind])
        for i in ids:
            assert i in src, (kind, i)
    src = lits(L.DBG_SRC)
    for k in L.DBG_KEYS + L.DBG_USB_KEYS:
        assert k in src, "dbg.safemode key %r is no longer set in %s" % (k, L.DBG_SRC)
    # and nothing new appeared in get_dbg that the table does not know of
    body = open(os.path.join(FW, L.DBG_SRC), encoding="utf-8").read().split("static int get_dbg(", 1)[1]
    body = body.split("M80_SETTING(safemode_dbg_key", 1)[0]
    keys = set(re.findall(r'm80_cbor_(?:kv_\w+|put_text)\(&r->w, "(\w+)"', body))
    assert keys == set(L.DBG_KEYS) | set(L.DBG_USB_KEYS), keys ^ (set(L.DBG_KEYS) | set(L.DBG_USB_KEYS))
    # 0.2.0: the home hold's map, which get_dbg has safemode_home_dbg() write into the same reply
    assert "safemode_home_dbg(&r->w)" in body
    home = open(os.path.join(FW, L.DBG_HOME_SRC), encoding="utf-8").read().split("void safemode_home_dbg(", 1)[1]
    hkeys = set(re.findall(r'm80_cbor_(?:kv_\w+|put_text)\(w, "(\w+)"', home))
    assert hkeys == set(L.DBG_HOME_KEYS), hkeys ^ set(L.DBG_HOME_KEYS)


@pytest.mark.parametrize("name", sorted(L.CONSTANTS))
def test_the_contract_timing_is_the_headers(name):
    value, hdr = L.CONSTANTS[name]
    src = open(os.path.join(FW, hdr), encoding="utf-8").read()
    m = re.search(r"^#define %s\s+(\d+)u?\b" % name, src, re.M)
    assert m and int(m.group(1)) == value, "%s in %s" % (name, hdr)


def test_the_no_finger_bound_is_the_headers_expression():
    src = open(os.path.join(FW, L.SM + "include/safemode_core.h"), encoding="utf-8").read()
    m = re.search(r"#define SM_TOUCH_NO_FINGER_MAX_MS\s+(\(.*?\))\s*$", src, re.M)
    assert m and m.group(1) == L.TOUCH_NO_FINGER_MAX_EXPR
    assert L.TOUCH_NO_FINGER_MAX_MS == 1650


def test_the_version_is_the_projects():
    src = open(os.path.join(FW, L.CMAKELISTS), encoding="utf-8").read()
    assert re.search(r'set\(PROJECT_VER "%s"\)' % re.escape(L.PROJECT_VER), src)


def test_legacy_formats_are_gone_from_the_sources():
    for f in list(L.LEGACY_010.values()) + list(L.LEGACY_011.values()) + list(L.LEGACY_020.values()):
        assert f.fmt not in lits(f.src), f.key
    for text, src in (list(L.LEGACY_010_TEXTS.values()) + list(L.LEGACY_011_TEXTS.values())
                      + list(L.LEGACY_020_TEXTS.values())):
        assert text not in lits(src), text
    # and none of them is in the current tables any more
    assert not {f.fmt for f in L.LEGACY_020.values()} & {f.fmt for f in L.FORMATS.values()}
    assert not {t for t, _ in L.LEGACY_020_TEXTS.values()} & {t for t, _ in L.TEXTS.values()}


# ---- what the formats parse: rendered lines round-trip, real 0.1.0 lines still parse ---------------------------------

SAMPLES = {
    "boot": ("poweron", "new", 0, "", "none", 0xDF, 47, "no_finger", 1312, "; touch first report 302 ms, finger -, "
             "id 55/10/79"),
    "usb": ("released", 3, 0x4200, "on", 0x2, 0x18000, "released, USB-Serial-JTAG attached 1003 ms later"),
    "usb_also": ("after a full reset (layer b)",),
    "touch_trace": ("ms after reset", "10 nack, 1600 00 643111", "; ", 77, 2, ""),
    "home_armed": (10, 3000, 8, ""),
    "home_over": (2, 2900, "released"),
    "home_fired": (3010, 1200, 2),
    "flash_button": ("a host has it",),
    "safe": ("requested", ", flash mode"),
    "usb_line_back": (1, 0, "host connected"),
    "usb_line_back_over": ("host connected",),
    "screen_up": ("flash mode", " (no touch)"),
    "dropped": (3, "s"),
}


@pytest.mark.parametrize("key", sorted(SAMPLES))
def test_rendered_lines_parse_back(key):
    f = L.FORMATS[key]
    line = f.render(*SAMPLES[key])
    m = f.match(line)
    assert m, line
    assert [str(x) for x in m.groups()][:1] == [str(SAMPLES[key][0])]


def test_touch_suffix_and_usb_action():
    assert L.parse_touch_suffix("; touch first report 302 ms, finger -, id 55/10/79") == {
        "ready": 302, "finger": None, "id": "55/10/79", "reset": True}
    assert L.parse_touch_suffix("; touch first report none, finger -") == {"ready": None, "finger": None, "id": None,
                                                                           "reset": True}
    assert L.parse_touch_suffix("") is None
    assert L.parse_usb_action("released, USB-Serial-JTAG attached 1003 ms later") == ("attached", 1003)
    assert L.parse_usb_action("untouched") == ("untouched", None)
    assert L.usb_line_kind("USB console: back on the cable after 1.0 s off, host connected") == ("back", 1.0, True)
    assert L.usb_line_kind("USB console: on the cable after a full reset, no host yet") == ("full", None, False)
    assert L.usb_line_kind("USB console: something else") is None
    # an off time of 100 s or more reads ">99" (no number to read); 0.2.0 cut it with "..." (LEGACY_020)
    assert L.usb_line_kind("USB console: back on the cable after >99 s off, host connected") == ("back", None, True)
    assert L.usb_line_kind("USB console: back on the cable after >99 s off, no host yet") == ("back", None, False)
    assert L.usb_line_kind("USB console: back on the cable after 1... s off, host connected") == ("back", None, True)
    assert L.usb_line_kind("USB console: reconnected after 1.0 s off, no host yet") == ("button", 1.0, False)  # 0.1.1
    texts = [t for _, t in L.usb_line_choices()]
    assert "USB console: back on the cable after N.N s off, host connected" in texts and len(texts) == 6
    assert not any("reconnected" in t for t in texts)                 # 0.2.0's Flash mode changes the screen only


def test_0_2_0_lines_parse():
    """What 0.2.0 adds: ', not reset', the touch trace, the USB notes on their own line, the home hold."""
    assert L.parse_touch_suffix("; touch first report 4 ms, finger -, id 64/31/11, not reset") == {
        "ready": 4, "finger": None, "id": "64/31/11", "reset": False}
    assert L.parse_touch_suffix("; touch first report 302 ms, finger -, id 55/10/79")["reset"] is True   # 0.1.1
    assert L.parse_touch_suffix("; touch not reset") is None                  # no controller: no timing
    tr = L.parse_touch_trace("touch trace, ms, not reset: 0 00 643111, 1180 01 643111; 52 reads, 0 no answer")
    assert tr == {"kind": "not_reset", "entries": [(0, (0, "64/31/11")), (1180, (1, "64/31/11"))], "reads": 52,
                  "nacks": 0, "so_far": False}
    more = L.parse_touch_trace("touch trace, more: 1700 00 643111; 90 reads, 3 no answer (so far)")
    assert more["kind"] == "more" and more["so_far"]
    m = L.F("usb").match("USB at start-up: power_on (USB_CTRL 0, USJ CONF0 0x4200, OTG11 off, DCTL 0x00000000, "
                         "OTG_CONF 0x00000) -> untouched; after a full reset (layer b)")
    assert L.usb_action_notes(m.group(7)) == ("untouched", True, False)
    assert L.F("usb_also").match("USB at start-up, also: after a full reset (layer b); stale force-download flag "
                                 "cleared")
    assert L.F("home_armed").match(L.F("home_armed").render(10, 3000, 8, L.T("home_lift_first")))
    assert L.F("restart").match("restart (into safe mode: home hold)").group(1) == L.T("restart_home_hold")


def test_0_2_0_forms_still_parse():
    """0.2.0's forms that 0.3.0 no longer prints (LEGACY_020): the cut off time and the never-drawn title."""
    cut = L.LEGACY_020["usb_line_back_cut"]
    m = cut.match("USB console: back on the cable after 2... s off, no host yet")
    assert m and m.groups() == ("2", "no host yet")
    assert cut.match(cut.render("4", "host connected"))
    assert not L.F("usb_line_back_over").match("USB console: back on the cable after 1... s off, host connected")
    assert not cut.match("USB console: back on the cable after >99 s off, host connected")
    assert L.LEGACY_020_TEXTS["title_flash_fallback"][0] == "Asked for flash mode"


def test_0_1_1_lines_still_parse():
    """0.1.1's forms that 0.2.0 no longer prints (LEGACY_011): the unit's update session printed them."""
    old = ("USB at start-up: link_port (USB_CTRL 3, USJ CONF0 0x0200, OTG11 on, DCTL 0x00000000, OTG_CONF 0x18000) -> "
           "released, USB-Serial-JTAG attached 1000 ms later; after a full reset (layer b)")
    assert L.LEGACY_011["usb"].match(old) and L.F("usb").match(old)    # the new format reads the old line too
    assert L.LEGACY_011["flash_button"].match("Flash mode: USB console off the bus for 1000 ms, then attached again "
                                              "(no restart)")


# What the unit printed with m80fw 0.1.0 on the first flash (~/m80-first/boot1.log, m80d-session.log), verbatim.
REAL_010_CONSOLE = """\
[   0.391] I (1662) safemode: boot: reset poweron, record new, failed starts 0 -> none (M-Panel 0xDF, 47 ms; touch no_finger, 20 ms)
[   0.399] I (1662) safemode: M-Panel at start-up: early 0xDF, late - (not sampled), seen -, armed no
[   0.405] I (1662) m80fw: version 0.1.0, build e82efec393f8f089-hw
[   0.561] I (1832) st7701_mipi: LCD ID: FF FF FF
[   0.700] I (1972) board.lcd: ST7701 480x480 up (40 vendor init commands)
[   0.748] I (2012) ui: screen: home
[   0.748] I (2012) ui: UI ready (2 screens)
[   0.781] I (2052) m80fw: pogo contacts: 0xDF (M-Panel present)
"""
REAL_010_LINK = [
    ("safemode", "boot: reset sw, record kept, failed starts 0 -> none (M-Panel 0xDF, 45 ms; touch no_finger, 20 ms)"),
    ("board.usb", "USB_OTG11 -> FSLS PHY 0 (GPIO24/25), USB-Serial-JTAG pads off"),
    ("svc.control", "reboot requested by host (mode normal)"),
    ("safemode", "boot confirmed (30 s healthy: UI and link tasks alive)"),
    ("safemode", "M-Panel trigger armed: panel_seen 0xDF (was -)"),
    ("safemode", "M-Panel at confirmation: early 0xDF, late 0xDF, seen 0xDF, armed yes"),
]


def test_real_010_lines_still_parse():
    lines = [(float(m.group(1)), m.group(2)) for m in
             (B.LINE_RE.match(x) for x in REAL_010_CONSOLE.splitlines())]
    f = B.parse_lines(lines)
    b = f.sm_boots[0]
    assert (b["reset"], b["decision"], b["touch"], b["touch_ms"], b["timing"]) == ("poweron", "none", "no_finger", 20,
                                                                                  None)
    assert f.build == "e82efec393f8f089-hw" and f.fw_version == "0.1.0" and f.lcd_id == "FF FF FF"
    assert f.display_up and f.pogo == 0xDF and f.home_ms == 2012 and f.sm_panel["early"] == 0xDF
    assert f.usb_starts == []                                    # 0.1.0 has no "USB at start-up" line
    import hw_firstboot
    lf = hw_firstboot.link_facts([(3, t, m) for t, m in REAL_010_LINK])
    assert lf.sm_boots[0]["reset"] == "sw" and lf.usb_switch_t is not None and lf.reboot_requested == ["normal"]
    assert lf.confirmed and lf.armed_now == 0xDF and lf.sm_panel_late["late"] == 0xDF
