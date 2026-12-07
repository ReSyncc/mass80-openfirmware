"""Cross-stack, firmware update (docs/contracts/fw-update "Acceptance tests", Cross-stack; integration's per the lanes
table): the real m80d against the emulated m80fw, as far as both can go without a chip and without real devices.

Real devices: the harness gives every m80d the inert firmware-update environment (harness module docs, "Real
devices": `FwEnv::real()` falls back to `FwEnv::inert` because its data directory cannot be created, before it enables
the m80-flash guard's real devices; `M80d.wait_linked` checks the log for it on every start). So this process lists
no USB bus and opens no port, and `fw.start` would be refused `unavailable`. Even so this file calls neither
`fw.check` nor `fw.start`: `m80d run` has no switch for a fake environment (`m80_flash::fake`, `FakeChip`), and the
two calls are where a real environment lists and opens this computer's ports.

What runs here:
* `fw.status` (through `m80ctl fw status`) against the linked emulated keyboard: the keyboard record (`device_id`,
  `fw_ver`, INFO `build`, `recorded`), no job, no recovery, no bundled image (a service started outside the app has no
  bundled directory), so `offer` `none`.
* `devices.reboot {"mode": "bootloader"}` (`m80ctl reboot --mode bootloader`, the REBOOT a `command` route sends):
  the firmware restarts into flash mode (safe mode's flash-mode screen, the USB-Serial-JTAG on the connector), the
  link goes down and `fw.status` no longer names a keyboard (no bus listing: nothing is identified); the emulated
  flashing tool's reset then reaches the ROM downloader, as far as the emulator models it (it has no ROM serial
  protocol); a power cycle brings m80fw back and m80d links again with the same keyboard record.

What waits (a safe design for it is in the integration report): verdicts of `fw.check` with a test image and manifest,
the job's stages, and the link hold/release around REBOOT bootloader (`m80_link` hold: only a running `fw.start` job
takes it). They need an m80d whose `FwEnv` is a fake world (`m80_flash::fake` ports, `FakeChip`) -- a test-only
switch the binary does not have.

Runs on a device of its own (`private_card_stack`, service A only): the reboots never touch the session-wide stacks,
so nothing is marked `disruptive`."""
import os, sys
import pytest

import harness
sys.path.insert(0, os.path.join(os.path.dirname(__file__), '..'))
from m80fw_util import FW_VERSION  # noqa: E402  (PROJECT_VER, firmware/CMakeLists.txt)


@pytest.fixture(scope='module')
def fws(private_card_stack):
    with private_card_stack(prefix='m80xf-') as cs:
        cs.use(cs.a)
        cs.a.ipc.call('power.set_policy', {'policy': harness.SESSION_POLICY})
        cs.a.ipc.call('power.override', {'mode': 'awake'})
        yield cs


def fw_status(svc):
    """`m80ctl --json fw status` (one fw.status call)."""
    return svc.ctl('fw', 'status')


def usj_present(cs):
    """cond(): the emulated host sees the keyboard's USB-Serial-JTAG now."""
    def cond():
        with cs.device.locked() as kb:
            return kb.usb.usj_present
    return cond


def tool_reset(cs):
    """cond(): the flashing tool's USB-Serial-JTAG reset into the ROM downloader, made only while the USJ is on the
    bus; returns the reset count before it (truthy: it was taken), else None (try again)."""
    def cond():
        with cs.device.locked() as kb:
            if kb.usb.usj_present:
                count = kb.reset_count
                if kb.esptool_reset():
                    return count or -1
        return None
    return cond


def inert(svc):
    """This process has the inert firmware-update environment and never enabled real devices (harness docs)."""
    lines = svc.this_start_log()
    return any(harness.INERT_FW_LINE in l for l in lines) and not any(harness.REAL_DEVICES_LINE in l for l in lines)


def test_fw_status_names_the_linked_keyboard(fws):
    """`fw.status` with the emulated keyboard linked: its record (written at the link), nothing else."""
    cs, a = fws, fws.a
    assert inert(a)
    link = a.link()
    dev = link['device']
    build = cs.wait(lambda: (dev.get('status') or a.link()['device'].get('status') or {}).get('extra', {}).get('build'),
                    'INFO build')
    s = cs.wait(lambda: (lambda s: s if s['keyboard'] and s['keyboard']['recorded'] else None)(fw_status(a)),
                'fw.status names the recorded keyboard')
    assert (s['v'], s['job'], s['recovery'], s['bundled'], s['previous'], s['offer']) == (1, None, None, None, None,
                                                                                      'none'), s
    assert s['keyboard'] == {'device_id': dev['device_id'], 'linked': True, 'fw': 'm80fw', 'fw_ver': FW_VERSION,
                             'build': build, 'console': False, 'recorded': True}, s
    assert build.endswith('-emu'), build                                 # the emulator profile's build id


def test_reboot_bootloader_reaches_flash_mode_and_the_keyboard_comes_back(fws):
    """`m80ctl reboot --mode bootloader`: the firmware restarts (a CPU reset, not the ROM's download boot) into flash
    mode; m80d loses the link; `fw.status` names no keyboard while it is gone; the emulated flashing tool's reset
    reaches the ROM downloader; after a power cycle m80fw links again and `fw.status` names the same keyboard."""
    cs, a = fws, fws.a
    before = a.link()
    dev_id = before['device']['device_id']
    with cs.device.locked() as kb:
        resets0 = kb.reset_count
    n = len(cs.device.uart_lines())
    a.ctl('reboot', '--mode', 'bootloader')                             # m80ctl -> devices.reboot -> control.REBOOT
    harness.wait_until(lambda: any('SAFE MODE (requested, flash mode)' in l for l in cs.device.uart_lines()[n:]), 60,
                       'the device restarted into flash mode', cs.diagnostics)
    harness.wait_until(lambda: any('safemode: flash mode screen up' in l for l in cs.device.uart_lines()[n:]), 60,
                       'the flash-mode screen', cs.diagnostics)
    with cs.device.locked() as kb:
        r = kb.resets[resets0]
        assert (r['kind'], r['download']) == ('cpu', False), kb.resets
        assert not any('m80link: transport' in l for l in kb.lines[n:]), 'flash mode opened the link'
    cs.wait(usj_present(cs), 'the USB-Serial-JTAG on the connector in flash mode')
    harness.wait_until(lambda: a.link()['state'] != 'linked', 60, 'm80d notices the keyboard is gone', cs.diagnostics)
    s = fw_status(a)
    assert (s['keyboard'], s['job'], s['offer']) == (None, None, 'none'), s       # unlinked, no bus listed: no one

    # the flashing tool's reset (what espflash does next; the emulator stops at the ROM downloader). Flash mode puts
    # the USB back with one full reset when no host reset the console within 3 s (safemode: "no host reset the
    # console within 3000 ms"), which may fall in the time m80d takes to notice the link loss; the tool waits for its
    # port, so its reset is made while the USJ is on the bus (checked and done under one lock).
    resets1 = cs.wait(tool_reset(cs), "the flashing tool's reset taken")
    harness.wait_until(lambda: cs.device.kb.reset_count > resets1 or cs.device.kb.m.download_mode, 30,
                       'the ROM downloader', cs.diagnostics)
    with cs.device.locked() as kb:
        assert kb.m.download_mode and kb.resets[-1]['download'] is True, kb.resets[-1]
        lines0 = len(kb.lines)
    t0 = cs.device.vclock
    cs.wait(lambda: cs.device.vclock - t0 >= 1, 'a second in the downloader')
    assert len(cs.device.uart_lines()) == lines0, 'the ROM downloader, not the app'
    assert a.link()['state'] != 'linked'

    with cs.device.locked() as kb:
        kb.power_cycle()                                                # the user unplugs and replugs the keyboard
    link = a.wait_linked(120, min_generation=before['generation'] + 1, diag=cs.diagnostics)
    assert link['device']['device_id'] == dev_id and link['device']['boot_id'] != before['device']['boot_id']
    s = cs.wait(lambda: (lambda s: s if s['keyboard'] and s['keyboard']['linked'] else None)(fw_status(a)),
                'fw.status names the keyboard again')
    assert (s['keyboard']['device_id'], s['keyboard']['fw_ver'], s['keyboard']['recorded'], s['job']) == (
        dev_id, FW_VERSION, True, None), s
    assert inert(a)
