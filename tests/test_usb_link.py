"""M80 Link over USB CDC-ACM: the transport-independent tests of test_m80fw_link.py, run unchanged against the hw build
(firmware/build-hw) through the virtual USB host, plus USB versions of the few tests that are UART-specific there
(they read UART1 directly or boot the UART build again).

The imported test functions use this module's `kb` fixture and share one firmware instance in file order, exactly
like in test_m80fw_link.py (pytest collects module attributes in definition/import order)."""
import pytest
from m80fw_util import assert_healthy, hello, m80link, CONTROL, INFO
from usb_util import requires_hw_fw, boot_usb

pytestmark = requires_hw_fw


@pytest.fixture(scope='module')
def kb():
    return boot_usb()


def test_usb_boot_state_before_any_host(kb):
    """Counterpart of test_boot_state_before_any_host (runs first): same firmware state, USB transport."""
    assert_healthy(kb)
    text = '\n'.join(kb.lines)
    assert 'Project name:     m80fw' in text
    assert 'm80link: transport usb-cdc open' in text and 'transport uart open' not in text
    assert 'm80fw: ready' in text
    kb.run_ms(300)
    assert kb.link.name == 'usb-cdc'
    assert kb.link_get('dbg.clock') == '--:--'
    ui = kb.link_get('dbg.ui')
    assert ui['link'] == 'NO COMPUTER' and ui['screen'] == 'home' and ui['date'] == 'TIME NOT SET'   # (Home's chip)
    assert kb.link_get('dbg.stats')['gen'] == 0


from test_m80fw_link import (  # noqa: E402,F401  (collected here, with the USB fixture, in this order)
    test_hello_round_trip, test_ping_echo, test_ping_echo_is_byte_exact, test_info,
    test_time_set_changes_rendered_clock, test_time_set_posix_tz_and_validation,
    test_stats_event_updates_model_and_ui, test_stats_replace_and_partial, test_brightness_set_get_and_ledc_duty,
    test_errors, test_garbage_does_not_break_the_link as _garbage_burst, _vector,
)


def test_garbage_burst_does_not_break_the_link(kb):
    """test_garbage_does_not_break_the_link, verbatim, over USB: its ~9 KB burst arrives in one host write, more than
    the CDC RX FIFO holds; whatever the link has not consumed yet waits in TinyUSB (the endpoint NAKs), nothing is
    lost, so the delimiters survive and the next request is answered."""
    _garbage_burst(kb)


from test_m80fw_link import (  # noqa: E402,F401
    test_frames_split_across_writes, test_max_size_frame_and_negotiated_limit, test_link_indicator_times_out,
    test_boot_id_in_hello_and_info, test_hello_session_identity_exposed_via_get,
    test_retried_request_is_answered_from_cache_until_hello, test_max_frame_floor_is_256, test_time_set_posix_rules,
)


def _raw_reply(kb, frame):
    kb.link_poll(); kb.link_rx.clear()
    kb.link_send(frame)
    raw = b''
    for _ in range(100):
        kb.run_ms(5)
        raw += kb.link.host_read()
        if raw.endswith(b'\x00'): break
    return raw


def test_usb_err_frame_matches_golden_vector(kb):
    raw = _raw_reply(kb, m80link.encode(CONTROL, m80link.REQ, 9, 999))
    assert raw.hex() == '02010303091fe703a2636d73676e756e6b6e6f776e206d6574686f6464636f6465012a9b00'


def test_usb_unknown_channel_err_matches_golden_vector(kb):
    raw = _raw_reply(kb, m80link.encode(42, m80link.REQ, 5, 1))
    assert raw.hex() == _vector('err_unknown_channel')['wire_hex']


def test_usb_brightness_and_boot_id_survive_reboot(kb):
    """Second machine from the first one's flash: NVS brightness kept, boot counter advanced, USB re-enumerated."""
    kb.link_set('brightness', 37)
    first = kb.link_request(CONTROL, INFO)['boot_id']
    kb2 = boot_usb(flash_data=bytes(kb.m.flash.data))
    assert_healthy(kb2)
    assert kb2.link_get('brightness') == 37
    assert kb2.m.ledc.duty(0) == round(8191 * 37 / 100)
    second = hello(kb2)['boot_id']
    assert second != first and second & 0xFFFF == 2
    assert kb2.usb.enumerations == 1 and kb2.usb.desc['device'] == kb.usb.desc['device']


from test_m80fw_link import test_reboot_normal_replies_then_restarts  # noqa: E402,F401  (runs last, as there)
