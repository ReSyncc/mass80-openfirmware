"""ui_page on the custom firmware in the emulator (docs/contracts/gaps1/README.md "Row 3", device side; "Acceptance
tests", gaps1-stats-fw): control GET `ui.page` answers the pager page shown now (switched with dbg.screen, a swipe,
the navigation strip), a Settings sub-page counts as Settings and the display being off changes nothing; SET `ui.page` is ERR 4
"unknown key"; PAGE_SHOWN {"page"} (control method 9) follows a change within 200 ms while a session is live, the
golden frames' payloads byte for byte; nothing before the HELLO, nothing after a HELLO by itself, nothing for a change
while the link is lost -- not even once it is back. The test acts as the computer's service."""
import cbor2
import pytest
from m80fw_util import (requires_fw, boot, hold_lit, assert_healthy, LinkError, m80link, CONTROL, HELLO, GET, POWER,
                        OVERRIDE)
from test_m80fw_power import settle_off, settle_on

pytestmark = requires_fw

PAGE_SHOWN = 9


def vec(name): return m80link.vector(name)


def hello(kb):
    return kb.link_request(CONTROL, HELLO, {'proto': 1, 'host': 'pytest', 'host_ver': '0.0.1', 'max_frame': 4096})


def shown(kb):
    """The PAGE_SHOWN EVTs received so far, consumed: [(virtual ms when read, frame)]."""
    kb.link_poll()
    got = [f for f in kb.link_rx if f['chan'] == CONTROL and f['kind'] == m80link.EVT and f['method'] == PAGE_SHOWN]
    kb.link_rx[:] = [f for f in kb.link_rx if f not in got]
    return [(kb.ms, f) for f in got]


def page(kb): return kb.link_get('ui.page')


def switch(kb, name, settle_ms=600):
    kb.link_set('dbg.screen', name)
    kb.run_ms(settle_ms)
    assert kb.link_get('dbg.screen') == name


@pytest.fixture(scope='module')
def kb():
    kb = boot()
    kb.run_ms(500)
    return kb


def test_get_before_any_hello_and_set_refused(kb):
    """Before any HELLO: GET ui.page answers the page shown, as the golden frames' request and answer, byte for byte;
    switching pages sends nothing (no session); SET is ERR 4 "unknown key" and changes nothing."""
    req = vec('gaps1_control_get_ui_page_req')
    f = kb.link_call(CONTROL, GET, raw_payload=bytes.fromhex(req['payload_hex']))
    assert f['kind'] == m80link.RSP and f['raw'] == bytes.fromhex(vec('gaps1_control_get_ui_page_rsp')['payload_hex'])
    assert cbor2.loads(f['raw']) == {'value': 'home'}
    switch(kb, 'stats')
    assert page(kb) == 'stats'
    with pytest.raises(LinkError) as e:
        kb.link_set('ui.page', 'home')
    assert (e.value.code, e.value.msg) == (4, 'unknown key')
    kb.run_ms(400)
    assert page(kb) == 'stats' and kb.link_get('dbg.screen') == 'stats'
    switch(kb, 'home')
    assert shown(kb) == []                               # not linked: nothing was sent
    assert_healthy(kb)


def test_nothing_after_a_hello_by_itself(kb):
    hello(kb)
    hold_lit(kb)
    kb.run_ms(1500)
    assert shown(kb) == []
    assert page(kb) == 'home'


def test_page_shown_follows_each_switch_within_200_ms(kb):
    """Every page by name (UI_SCREEN .name: home, stats, deck, settings): PAGE_SHOWN {"page"} once, within 200 ms of
    the value changing (bounded by the last poll that still read the old value); GET agrees."""
    shown(kb)
    for name in ('stats', 'deck', 'settings', 'home'):
        before = page(kb)
        kb.link_set('dbg.screen', name)
        last_old, got = kb.ms, []
        end = kb.ms + 1500
        while not got and kb.ms < end:
            kb.run_ms(10)
            got = shown(kb)
            if not got and kb.link_get('dbg.screen') == before:
                last_old = kb.ms
        assert len(got) == 1, (name, got)
        at, f = got[0]
        assert f['payload'] == {'page': name}, f
        assert at - last_old <= 200, f'{name}: PAGE_SHOWN {at - last_old:.0f} ms after the change'
        kb.run_ms(500)
        assert shown(kb) == [] and page(kb) == name      # once
    # the golden frames' payloads, byte for byte
    for name, v in (('stats', 'gaps1_control_page_shown_evt'), ('settings', 'gaps1_control_page_shown_settings_evt')):
        switch(kb, name)
        [(_, f)] = shown(kb)
        assert (f['chan'], f['kind'], f['method']) == (vec(v)['chan'], vec(v)['kind'], vec(v)['method'])
        assert f['raw'] == bytes.fromhex(vec(v)['payload_hex'])
    switch(kb, 'home')
    shown(kb)
    assert_healthy(kb)


def test_swipe_and_strip_are_changes_too(kb):
    kb.swipe(420, 200, 60, 200, ms=300)                  # Home -> Stats
    kb.run_ms(800)
    assert page(kb) == 'stats'
    assert [f['payload'] for _, f in shown(kb)] == [{'page': 'stats'}]
    kb.swipe(60, 200, 420, 200, ms=300)                  # back to Home
    kb.run_ms(800)
    assert page(kb) == 'home'
    assert [f['payload'] for _, f in shown(kb)] == [{'page': 'home'}]
    kb.swipe(240, 470, 240, 400, ms=150, steps=6)        # the navigation strip (a swipe up), its Settings target
    kb.run_ms(300)
    kb.tap(408, 432)
    kb.run_ms(800)
    assert page(kb) == 'settings'
    assert [f['payload'] for _, f in shown(kb)] == [{'page': 'settings'}]
    kb.link_set('dbg.screen', 'home')
    kb.run_ms(600)
    assert page(kb) == 'home'
    assert [f['payload'] for _, f in shown(kb)] == [{'page': 'home'}]


def test_sub_page_and_display_off_keep_the_page(kb):
    """A Settings sub-page (Keyboard) counts as Settings; the display turning off and on changes nothing."""
    switch(kb, 'settings')
    shown(kb)
    assert kb.link_set('dbg.settings', {'open': 'keyboard'}) == {}
    kb.run_ms(600)
    assert kb.link_get('dbg.settings')['open'] == 'keyboard'
    assert page(kb) == 'settings' and shown(kb) == []
    assert kb.link_set('dbg.settings', {'close': True}) == {}
    kb.run_ms(600)
    assert page(kb) == 'settings' and shown(kb) == []
    assert kb.link_request(POWER, OVERRIDE, {'mode': 'sleep'}) == {}    # the display off (the host's override)
    settle_off(kb)
    assert kb.link_get('dbg.power')['state'] == 'off'
    assert page(kb) == 'settings' and shown(kb) == []
    assert kb.link_request(POWER, OVERRIDE, {'mode': 'awake'}) == {}
    settle_on(kb)
    assert kb.link_get('dbg.power')['state'] == 'on'
    assert page(kb) == 'settings' and shown(kb) == []
    switch(kb, 'home')
    shown(kb)
    assert_healthy(kb)


def test_change_while_the_link_is_lost_is_not_sent_later(kb):
    """15 s without a frame: the session is not live. A swipe to Stats then sends nothing, and nothing follows when
    frames come again (the host reads ui.page after its handshake); the next change while linked is sent."""
    switch(kb, 'home')
    shown(kb)
    kb.run_ms(16000)                                     # no frame from the host
    kb.swipe(420, 200, 60, 200, ms=300)                  # the person pages to Stats meanwhile
    kb.run_ms(1000)
    assert shown(kb) == []
    assert page(kb) == 'stats'                           # (this request is a frame: the session is live again)
    kb.run_ms(1000)
    assert shown(kb) == []                               # the change made while not linked is not sent later
    hello(kb)
    kb.run_ms(1000)
    assert shown(kb) == []                               # nor after a HELLO
    switch(kb, 'home')
    assert [f['payload'] for _, f in shown(kb)] == [{'page': 'home'}]
    assert_healthy(kb)
