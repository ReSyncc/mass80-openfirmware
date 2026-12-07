"""Fixtures for the cross-stack suite: real m80d (Rust) <-> real m80fw (emulated) over the TCP link bridge.

One file per feature (tests/crossstack/test_<feature>.py), all sharing one session-wide `stack` (a device without an
SD card); the profile and theme scenarios share a second one, `card_stack` (a device with a persistent SD image and
two m80d instances that take turns, created when first used); a feature whose scenarios need a device of their own
(deck, imaging, fw-update) builds a CardStack for its file alone (`private_card_stack`). Order: tests
marked `first` (the handshake), then every unmarked scenario (file order), then those marked `disruptive` (they
restart m80d or the device) -- so a new feature's file needs no ordering of its own.

Display power: the device dims and sleeps on its own timers and moves its frame (pixel shift, dock auto-hide, static
watchdog), so the session starts by putting it in a known lit, still state through m80d (harness.SESSION_POLICY plus
an `awake` override; `stack.settle_lit()` waits for it). Tests that assert the backlight duty or compare frames start
from that state; tests that change it restore it.

Skipped (not failed) when firmware/build/m80fw.bin is missing, when cargo is not installed, or on Windows (the
suite uses a Unix socket for IPC). If cargo is present but the build fails, the suite fails.
M80_CROSSSTACK_BINS=<dir> uses prebuilt m80d/m80ctl from <dir> instead of `cargo build` (e.g. a release build).
"""
import contextlib, os, shutil, sys
import pytest

sys.path.insert(0, os.path.dirname(__file__))
import harness  # noqa: E402
from harness import EmulatedDevice, M80d  # noqa: E402

LINK_TIMEOUT = 60          # wall seconds; linking normally takes < 2 s


@pytest.hookimpl(hookwrapper=True)
def pytest_runtest_makereport(item, call):
    outcome = yield
    rep = outcome.get_result()
    setattr(item, 'rep_' + rep.when, rep)


@pytest.fixture(scope='session')
def host_bins():
    if os.name == 'nt':
        pytest.skip('cross-stack suite uses Unix sockets')
    if not os.path.exists(harness.FW):
        pytest.skip('firmware/build/m80fw.bin not built (firmware/build.sh)')
    if os.environ.get('M80_CROSSSTACK_BINS'):
        d = os.environ['M80_CROSSSTACK_BINS']
        return {n: os.path.join(d, n) for n in ('m80d', 'm80ctl')}
    if not harness.cargo_available():
        pytest.skip('cargo not installed (needed to build m80d / m80ctl)')
    return harness.build_host_binaries()


class Stack:
    """Device A runs first. B (booted from A's flash, i.e. A after a reboot: boot #2) and C (boot #3) are prepared
    up front so the restart tests do not pause the link while a machine boots."""
    def __init__(self, bins):
        self.dir = harness.short_tempdir()
        self.device = EmulatedDevice.boot()
        kb = self.device.kb
        self.spare = [EmulatedDevice.boot_machine(flash_data=bytes(kb.m.flash.data))]
        self.spare.append(EmulatedDevice.boot_machine(flash_data=bytes(self.spare[0].m.flash.data)))
        self.device.start()
        self.m80d = M80d(bins, self.dir, self.device.port)
        self.m80d.start()

    def diagnostics(self):
        return self.m80d.diagnostics() + '\n' + self.device.diagnostics()

    def wait(self, cond, what, timeout=30):
        """Poll cond() for `timeout` seconds of the device's (emulated) time: see harness.wait_until."""
        return harness.wait_until(cond, timeout, what, self.diagnostics, clock=lambda: self.device.vclock)

    def hold_session_power_state(self):
        """Policy + `awake` override of harness.SESSION_POLICY, through m80d (as a user would)."""
        self.m80d.ipc.call('power.set_policy', {'policy': harness.SESSION_POLICY})
        self.m80d.ipc.call('power.override', {'mode': 'awake'})
        return self.settle_lit()

    def settle_lit(self):
        """Wait for the session's display state (harness.lit_and_still); returns dbg.power."""
        return self.wait(lambda: harness.lit_and_still(self.m80d), 'device lit and still (session power state)')

    def close(self):
        try:
            self.m80d.stop()
        finally:
            self.device.close()
            shutil.rmtree(self.dir, ignore_errors=True)


def pytest_configure(config):
    config.addinivalue_line('markers', 'first: cross-stack scenario that must see the fresh stack (runs first)')
    config.addinivalue_line('markers', 'disruptive: cross-stack scenario that restarts m80d or the device (runs last)')


def pytest_collection_modifyitems(session, config, items):
    def phase(item):
        if item.get_closest_marker('first'): return 0
        if item.get_closest_marker('disruptive'): return 2
        return 1
    items.sort(key=phase)           # stable: file and definition order within a phase


@pytest.fixture(scope='session')
def stack(host_bins):
    s = Stack(host_bins)
    try:
        s.m80d.wait_linked(LINK_TIMEOUT, diag=s.diagnostics)
        s.hold_session_power_state()
        yield s
    finally:
        s.close()
        assert not os.path.exists(s.dir), 'temp dir left behind'


class CardStack:
    """A second device, WITH an SD card (a persistent image in a temp dir: the emulator writes through to it, and a
    restart or another boot of the same flash keeps it), for the profile and theme scenarios. Two m80d instances with
    their own config dirs -- so their own host_id and profile -- take turns on it: A (host name "crossstack-a") and B
    ("crossstack-b"); one is linked at a time (`use`). A WireTap between the bridge and UART1 records the profile and
    files frames both ways (`tap`).

    A feature's file can have a card stack of its own (`private_card_stack`): `prefix` names its temp dir, `files`
    pre-loads the card, `a_config` / `b_config` are appended to each service's config.toml (`M80d(extra_config)`)."""
    def __init__(self, bins, prefix='m80xc-', files=None, a_config='', b_config=''):
        self.dir = harness.short_tempdir(prefix)
        self.img = harness.make_card_image(self.dir, files)
        self.device = EmulatedDevice(harness.Mass80(harness.FW, sdcard=self.img).boot())
        self.tap = harness.TapLog()
        self.device.set_uart_wrap(lambda uart: harness.WireTap(uart, self.tap))
        self.device.start()
        self.a = M80d(bins, os.path.join(self.dir, 'a'), self.device.port, host_name='crossstack-a',
                      extra_config=a_config)
        self.b = M80d(bins, os.path.join(self.dir, 'b'), self.device.port, host_name='crossstack-b',
                      extra_config=b_config)
        self.current = None

    def diagnostics(self):
        out = [s.diagnostics() for s in (self.a, self.b) if s.proc is not None]
        return '\n'.join(out + [self.device.diagnostics()])

    def wait(self, cond, what, timeout=30):
        return harness.wait_until(cond, timeout, what, self.diagnostics, clock=lambda: self.device.vclock)

    def use(self, svc, restart=False):
        """`svc` (self.a / self.b) is the linked service and has finished its handshake sync; returns its profile."""
        if self.current is not svc or restart or not svc.alive():
            for other in (self.a, self.b):
                if other.alive():
                    other.stop()
            svc.start()
            self.current = svc
        svc.wait_linked(LINK_TIMEOUT, diag=self.diagnostics)
        return self.synced(svc)

    def synced(self, svc, rev=None):
        """Wait until `svc`'s profile is on the device and active there (profile.get), optionally with rev."""
        def ok():
            p = svc.ipc.call('profile.get')
            act = p.get('active_on_device') or {}
            return p if (p['synced'] and not p['syncing'] and act.get('host_id') == p['host_id']
                         and act.get('rev') == p['rev'] and (rev is None or p['rev'] == rev)) else None
        return self.wait(ok, f'{"A" if svc is self.a else "B"} profile synced and active on the device', timeout=60)

    def card(self):
        """The card as the device left it (emulator paused while it is read)."""
        with self.device.locked():
            return harness.read_card(self.img)

    def close(self):
        try:
            for s in (self.a, self.b):
                s.stop()
        finally:
            self.device.close()
            shutil.rmtree(self.dir, ignore_errors=True)


@pytest.fixture(scope='session')
def card_stack(host_bins):
    s = CardStack(host_bins)
    try:
        s.use(s.a)
        s.a.ipc.call('power.set_policy', {'policy': harness.SESSION_POLICY})     # a lit, still panel (as `stack`)
        s.a.ipc.call('power.override', {'mode': 'awake'})
        yield s
    finally:
        s.close()
        assert not os.path.exists(s.dir), 'temp dir left behind'


@pytest.fixture(scope='session')
def private_card_stack(host_bins):
    """A factory for a feature file's own CardStack (a module-scoped fixture of that file), so its scenarios neither
    depend on nor change the card the profile and theme scenarios share:

        @pytest.fixture(scope='module')
        def ds(private_card_stack):
            with private_card_stack(prefix='m80xd-', a_config='[deck]\\n...') as cs:
                cs.use(cs.a)
                yield cs

    Such a file marks nothing `disruptive` (its device is its own): a module fixture lives while its items run
    contiguously, and the phase ordering would split a file whose items have different phases."""
    @contextlib.contextmanager
    def make(**kw):
        s = CardStack(host_bins, **kw)
        try:
            yield s
        finally:
            s.close()
            assert not os.path.exists(s.dir), 'temp dir left behind'
    return make


@pytest.fixture(autouse=True)
def _diagnostics_on_failure(request):
    yield
    rep = getattr(request.node, 'rep_call', None)
    if rep is not None and rep.failed:
        for value in getattr(request.node, 'funcargs', {}).values():
            if isinstance(value, (Stack, CardStack)):
                print('\n' + value.diagnostics())
