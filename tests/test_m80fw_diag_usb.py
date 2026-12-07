"""Diagnostics over the link on the hardware profile (firmware/build-hw, the image that goes on the keyboard): the link
runs over TinyUSB CDC-ACM to the virtual USB host, as on the real unit, where the start-up log stops being visible
once the connector moves to the link port. A host that attaches only after 40 s still gets the start-up lines and the
ones printed at the 30 s confirmation through the link, and the build id names the hw image."""
import pytest
from usb_util import requires_hw_fw, boot_usb, HW_FW
from m80fw_util import hello, assert_healthy, m80link, LinkError, CONTROL, INFO, FW_VERSION
from test_m80fw_diag import image_build, collect, lines_of, console, SM_BOOT

pytestmark = requires_hw_fw


def test_late_attach_over_usb_delivers_the_first_flash_lines():
    kb = boot_usb()
    assert kb.link.name == 'usb-cdc'
    kb.run_ms(40_000 - kb.ms, wall=1800)
    kb.link_poll()
    assert [f for f in kb.link_rx if f['chan'] == m80link.CH_LOG] == []       # nothing without a HELLO
    build = image_build(HW_FW, 'hw')
    assert hello(kb)['build'] == build
    frames = collect(kb, 3000)
    assert kb.link_request(CONTROL, INFO)['build'] == build
    msgs = [(t, m) for _, _, t, m in lines_of(frames)]
    k = next(i for i, (t, _) in enumerate(msgs) if t == 'm80fw')       # after safe mode's start-up lines
    assert ('m80fw', 'version %s, build %s' % (FW_VERSION, build)) == msgs[k] and k == 4
    assert any(t == 'safemode' and SM_BOOT.match(m) and SM_BOOT.match(m).group(1) == 'poweron' for t, m in msgs)
    for want in (('safemode', 'M-Panel at start-up: early 0xDF, late - (not sampled), seen -, armed no'),
                 ('board.usb', 'USB_OTG11 -> FSLS PHY 0 (GPIO24/25), USB-Serial-JTAG pads off'),
                 ('m80fw', 'pogo contacts: 0xDF (M-Panel present)'),
                 ('safemode', 'boot confirmed (30 s healthy: UI and link tasks alive)'),
                 ('safemode', 'M-Panel at confirmation: early 0xDF, late 0xDF, seen 0xDF, armed yes')):
        assert want in msgs, want
    # verbatim, timestamps included -- except a message with line breaks (esp_tinyusb's descriptor table), which the
    # console shows as several lines and the link as one, breaks turned into spaces and cut at 180 bytes
    con = console(kb)
    for lvl, ms, tag, msg in lines_of(frames)[k:]:
        assert (lvl, ms, tag, msg) in con or any(c[:3] == (lvl, ms, tag) and msg.startswith(c[3] + ' ') for c in con)
    assert all('dropped' not in f['payload'] for _, f in frames)
    d = kb.link_get('dbg.log')
    assert (d['dropped'], d['retries'], d['pending']) == (0, 0, 0) and d['sent'] == d['captured']
    with pytest.raises(LinkError) as e:                                       # no flood generator in the hw image
        kb.link_set('dbg.log', {'flood': 10})
    assert e.value.code == 8
    assert_healthy(kb)
