#!/usr/bin/env python3
"""Interactive MASS80 screen emulator: shows the panel in a window, mouse = finger.

  .venv/bin/python emu/gui.py [--fw firmware.bin] [--sdcard build/sdcard.img] [--scale 1.5] [--link-port 5580]
  .venv/bin/python emu/gui.py --flash-image dump.bin --chip-rev 1.3 --insn-ns 3   # a real unit's whole flash (NVS included)

--link-port N bridges the M80 Link (custom firmware; UART1 for firmware/build, USB CDC for firmware/build-hw, chosen
automatically or with --link uart|usb) to tcp://127.0.0.1:N so a host service (e.g. tools/m80link.py based scripts or
the Rust host) can talk to the emulated firmware.

Keys:  S = save screenshot to build/shot-N.png     Q / Esc = quit
       0 = M-Panel removed (pogo contacts low)    1 = M-Panel fitted (contacts high)
"""
import sys, os, time, argparse
sys.path.insert(0, os.path.join(os.path.dirname(__file__), '..'))
os.environ.setdefault('PYGAME_HIDE_SUPPORT_PROMPT', '1')
import pygame
from emu import soc
from emu.harness import Mass80

ap = argparse.ArgumentParser()
ap.add_argument('--fw', default=soc.DEFAULT_FW)
ap.add_argument('--sdcard', default=None)
ap.add_argument('--flash-image', default=None, help='boot a full 8 MB flash image (e.g. a unit\'s dump) instead of --fw')
ap.add_argument('--chip-rev', default=None, help='chip revision the eFuses report, e.g. 1.3 (the real unit); default v0.0')
ap.add_argument('--insn-ns', type=int, default=None, help='virtual ns per instruction (default 10 = 100 MIPS; 3 for the 0.13.4 vendor build)')
ap.add_argument('--scale', type=float, default=1.5)
ap.add_argument('--quiet', action='store_true', help='do not echo the firmware UART log')
ap.add_argument('--link-port', type=int, default=None, help='bridge the M80 Link to tcp://127.0.0.1:PORT')
ap.add_argument('--link', choices=('auto', 'uart', 'usb'), default='auto', help='host-link transport (default: auto)')
a = ap.parse_args()

kb = Mass80(a.fw, sdcard=a.sdcard, echo=not a.quiet, link=a.link, flash_image=a.flash_image,
           chip_rev=tuple(int(x) for x in a.chip_rev.split('.')) if a.chip_rev else None, insn_ns=a.insn_ns)
m = kb.m
bridge = None
if a.link_port:
    from emu.linkbridge import LinkBridge
    bridge = LinkBridge(kb.link, a.link_port)
S = a.scale; W = int(480 * S)
pygame.init()
win = pygame.display.set_mode((W, W + 24))
pygame.display.set_caption('MASS80 screen emulator (booting...)')
font = pygame.font.SysFont('menlo', 12)
clock = pygame.time.Clock()
shots = 0; down = False; last_frames = -1; surf = None
t0 = time.time(); v0 = m.time_ns
while True:
    for ev in pygame.event.get():
        if ev.type == pygame.QUIT or (ev.type == pygame.KEYDOWN and ev.key in (pygame.K_q, pygame.K_ESCAPE)):
            pygame.quit(); sys.exit(0)
        if ev.type == pygame.MOUSEBUTTONDOWN and ev.pos[1] < W:
            down = True; m.touch.press(ev.pos[0] / S, ev.pos[1] / S)
        elif ev.type == pygame.MOUSEMOTION and down and ev.pos[1] < W:
            m.touch.press(ev.pos[0] / S, ev.pos[1] / S)
        elif ev.type == pygame.MOUSEBUTTONUP and down:
            down = False; m.touch.release()
        elif ev.type == pygame.KEYDOWN and ev.key == pygame.K_s:
            shots += 1; p = os.path.join(soc.ROOT, f'build/shot-{shots}.png'); kb.screenshot(p); print('saved', p)
        elif ev.type == pygame.KEYDOWN and ev.key in (pygame.K_0, pygame.K_1):
            m.pogo.set_value(0xFF if ev.key == pygame.K_1 else 0x00)
    # run the machine for one UI frame, never letting virtual time run ahead of wall time
    target = v0 + int((time.time() - t0) * 1e9)
    if m.stop_reason is None:
        m.run(until=lambda: m.time_ns >= target, wall=0.03)
    if bridge: bridge.poll()
    if m.panel.frames != last_frames and m.panel.frame:
        last_frames = m.panel.frames
        img = m.panel.image()
        surf = pygame.image.frombuffer(img.tobytes(), img.size, 'RGB')
        if S != 1: surf = pygame.transform.smoothscale(surf, (W, W))
    win.fill((20, 20, 20))
    if surf: win.blit(surf, (0, 0))
    lag = (time.time() - t0) - (m.time_ns - v0) / 1e9
    status = f't={m.time_ns/1e9:6.1f}s  frames={m.panel.frames}  speed={"realtime" if lag < 0.2 else f"{lag:.1f}s behind"}'
    if m.stop_reason: status = 'FIRMWARE FAULT: ' + m.stop_reason[:90]
    win.blit(font.render(status, True, (200, 200, 200)), (6, W + 5))
    pygame.display.flip()
    if m.panel.frames > 0: pygame.display.set_caption('MASS80 screen emulator')
    clock.tick(60)
