"""Atomic profile replacement in the emulator (docs/contracts/profiles/README.md "Device storage", acceptance "Atomic
replacement"): the real firmware on a real FAT image, the power cut at every step of a COMMIT.

The emulator build's test hook (SET dbg.profile {"halt_at": k}; not in the hardware build) stops the link task right
after the k-th mutating card operation of the next COMMIT and logs it; the test then cuts the power (power_cycle: the
card keeps exactly what FatFs had written by then, anything still in its buffers is lost), boots, and checks that the
card holds exactly the previous or the new profile, complete, with no staging or temporary directory left -- the
previous one before the commit point dbg.profile reports, the new one from there on. Host tests cut at every step of
the recovery too (firmware/components/profile/test_host/test_profile_power.c)."""
import os, shutil
import pytest
from m80fw_util import requires_fw, Mass80, FW, assert_healthy, m80link
from test_m80fw_files import make_sd, fat_tree, upload
from test_m80fw_profile import (CHAN, STATE, BEGIN, COMMIT, WORK, STUDIO, REV_OLD, REV_NEW, REV_STUDIO, GRAPHITE,
                                PAPER, STUDIO_USED, hello, actives, rq, dbg, hdir, sha, profile_files, card_has,
                                no_temporaries)

pytestmark = requires_fw

OLD = {'theme.cbor': GRAPHITE, 'keep.cbor': b'keep me', 'drop.cbor': b'drop me'}
NEW = {'theme.cbor': PAPER, 'keep.cbor': b'keep me'}           # keep.cbor is kept, not uploaded
CARD = {**profile_files(WORK, REV_OLD, 'Work Mac', OLD, 100),
        **profile_files(STUDIO, REV_STUDIO, 'Studio Mac', {'theme.cbor': PAPER}, STUDIO_USED)}
COMMIT_REQ = {'rev': REV_NEW, 'manifest': {p: sha(b) for p, b in NEW.items()}}


@pytest.fixture(scope='module')
def template(tmp_path_factory):
    img = make_sd(str(tmp_path_factory.mktemp('profile-power')), CARD)
    yield img
    shutil.rmtree(os.path.dirname(img), ignore_errors=True)


def begun(img, halt_at):
    """A machine on a fresh copy of the card: Work Mac's session has BEGUN, uploaded theme.cbor and some junk."""
    kb = Mass80(FW, sdcard=img).boot()
    hello(kb, WORK)
    actives(kb)
    assert rq(kb, BEGIN, {'rev': REV_NEW, 'name': 'Work Mac'}) == {}
    assert upload(kb, hdir(WORK) + '/.incoming/theme.cbor', PAPER) == {}
    assert upload(kb, hdir(WORK) + '/.incoming/junk.cbor', b'junk') == {}
    if halt_at: assert kb.link_set('dbg.profile', {'halt_at': halt_at}) == {}
    return kb


def fresh(template, work):
    shutil.copyfile(template, work)
    return work


def done(kb):
    kb.m.sdcard.f.close()


def test_power_cut_at_every_step_of_a_commit(template, tmp_path):
    work = str(tmp_path / 'card.img')
    kb = begun(fresh(template, work), 0)
    assert rq(kb, COMMIT, COMMIT_REQ) == {}
    d = dbg(kb)
    total, point = d['commit_steps'], d['commit_point']
    assert 5 < point < total, d
    tree = fat_tree(work)
    assert card_has(tree, WORK, NEW) and no_temporaries(tree)
    done(kb)
    seen = []
    for k in range(1, total + 1):
        kb = begun(fresh(template, work), k)
        kb.link_send(m80link.encode(CHAN, m80link.REQ, kb.next_seq(), COMMIT, COMMIT_REQ))
        kb.wait_log(rf'test hook: COMMIT halted after step {k} ', timeout_ms=15_000)
        kb.power_cycle().boot()
        hello(kb, WORK)
        [f] = actives(kb)
        st = rq(kb, STATE)
        tree = fat_tree(work)
        assert no_temporaries(tree), (k, sorted(p for p in tree if p.startswith('/hosts/')))
        assert card_has(tree, STUDIO, {'theme.cbor': PAPER})
        new = st['rev'] == REV_NEW
        assert card_has(tree, WORK, NEW if new else OLD), (k, st)
        assert st['rev'] == (REV_NEW if new else REV_OLD)
        assert f['payload'] == {'host_id': WORK, 'rev': st['rev'], 'source': 'cache'}
        assert new == (k >= point), (k, point, total)
        assert dbg(kb)['incoming'] is False
        assert_healthy(kb)
        seen.append(new)
        done(kb)
    assert seen == [False] * (point - 1) + [True] * (total - point + 1)
