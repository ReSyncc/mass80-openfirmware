#!/usr/bin/env python3
import sys, os, argparse
sys.path.insert(0, os.path.join(os.path.dirname(__file__), '..'))
from emu import soc
ap = argparse.ArgumentParser()
ap.add_argument('--fw', default=soc.DEFAULT_FW)
ap.add_argument('--flash-image', default=None, help='boot a full 8 MB flash image (e.g. a unit\'s dump) instead of --fw')
ap.add_argument('--chip-rev', default=None, help='chip revision the eFuses report, e.g. 1.3 (the real unit); default v0.0')
ap.add_argument('--insn-ns', type=int, default=None, help='virtual ns per instruction (default 10 = 100 MIPS; 3 for the 0.13.4 vendor build)')
ap.add_argument('--max', type=float, default=1e12)
ap.add_argument('--trace-mmio', action='store_true')
ap.add_argument('--wall', type=float, default=60)
ap.add_argument('-v', action='store_true')
ap.add_argument('--png', default=os.path.join(soc.ROOT, 'build/frame.png'))
ap.add_argument('--link-port', type=int, default=None,
                help='bridge the M80 Link (UART1 or USB CDC) to tcp://127.0.0.1:PORT (custom firmware; not deterministic)')
ap.add_argument('--link', choices=('auto', 'uart', 'usb'), default='auto',
                help='host-link transport for --link-port (auto: whichever the firmware brings up)')
ap.add_argument('--usb-trace', action='store_true', help='log what the virtual USB host does')

a = ap.parse_args()
rev = tuple(int(x) for x in a.chip_rev.split('.')) if a.chip_rev else None
m = soc.build(a.fw, trace_mmio=a.trace_mmio, flash_image=a.flash_image, chip_rev=rev, insn_ns=a.insn_ns)
m.usbhost.verbose = a.usb_trace
import time; t0 = time.time()
if a.link_port:
    from emu.linkbridge import LinkBridge, AutoLink
    bridge = LinkBridge(AutoLink(m, a.link), a.link_port)
    r = None
    while r is None and time.time() - t0 < a.wall and m.insn_count < a.max:
        nxt = m.time_ns + 5_000_000                  # poll the socket every 5 ms of virtual time
        r = m.run(until=lambda: m.time_ns >= nxt, wall=max(0.0, a.wall - (time.time() - t0)))
        bridge.poll()
else:
    r = m.run(int(a.max), wall=a.wall)
print(f'{m.insn_count/1e6/(time.time()-t0):.1f} M insn/s; patches {dict(m.cpu_patch_stats)}; traps {sum(m.trap_count.values())}')
print(f'virtual time {m.time_ns/1e6:.1f} ms, insns {m.insn_count}, irqs taken {m.intc.taken}')
print(r)
if a.v or True:
    for c in m.cores: print(f'hart{c.hartid} running={c.running} last pcs:', ' '.join(f'{p:#x}' for p in list(c.pc_hist)[-6:]))
    print('recent mmio reads:', sorted({(hex(a), p) for a, p in m.mmio_recent})[-12:])
    print(m.profile())
    try:
        p = m.r32(0x4FF532D8)
        if p: print('abort msg:', repr(m.cstr(p)))
    except Exception: pass
if a.v: print(m.debug_state())
print(f'dma2d copies={m.dma2d.copies} sd cmds={(m.sdcard.log[:12] if m.sdcard else None)}')
print(f'usb: {m.usbhost.state}' + (f' {m.usbhost.desc["device"]["idVendor"]:04x}:{m.usbhost.desc["device"]["idProduct"]:04x}'
                                   f' {m.usbhost.desc["strings"]}' if m.usbhost.desc else '') + f' stats={m.usb_fs.stats}')
print(f'panel: frames={m.panel.frames} display_on={m.panel.display_on} dcs_cmds={len(m.panel.commands)} err={m.panel.error}')
img = m.panel.image()
if img: img.save(a.png); print('saved', a.png)
