#!/usr/bin/env python3
"""Boot an image in the emulator and print a timeline of what it does to the board's hardware.

    hwtrace.py [--fw app.bin | --flash-image dump.bin --chip-rev 1.3] [--ms 40000] [--after-boot-ms 2000] [--out log.txt]

Driver calls are hooked by symbol name (re/symbols*.json for vendor builds, the ELF for our own), so the same script
works on every image that has the names: gpio_config / gpio_set_level / gpio_get_level / gpio_set_direction /
gpio_set_pull_mode / gpio_reset_pin / gpio_pullup/pulldown_en/dis / gpio_set_intr_type, esp_ldo_acquire_channel,
ledc_timer_config / ledc_channel_config / ledc_set_duty, i2c_param_config, esp_lcd_new_dsi_bus, esp_lcd_new_panel_dpi,
tinyusb_driver_install, usb_serial_jtag_driver_install, esp_restart. Register-level effects are recorded as well:
every GPIO output-level and output-enable change, LP_SYS.USB_CTRL (USB PHY routing), USB_SERIAL_JTAG.CONF0, the DCS
commands the panel receives, LEDC duty latches, and at the end the IO MUX pad configuration (function, pulls, input
enable) of the pins the board uses. Each line: virtual ms, what, the caller (return address) when known.

Struct layouts decoded are ESP-IDF v5.5's (gpio_config_t with hys_ctrl_mode, esp_ldo_channel_config_t,
ledc_timer_config_t, ledc_channel_config_t, i2c_config_t, esp_lcd_dsi_bus_config_t, esp_lcd_dpi_panel_config_t).
Analysis helper: it only reads the emulated machine.
"""
import argparse, os, struct, sys
ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..')
sys.path.insert(0, ROOT)
from emu.harness import Mass80  # noqa: E402

IO_MUX = 0x500E1000
PINS = (7, 8, 17, 20, 21, 22, 23, 24, 25, 26, 27, 37, 38, 39, 40, 41, 42, 43, 44, 45, 46, 47, 48)
LP_SYS_USB_CTRL = 0x50110100


class Trace:
    def __init__(self, kb):
        self.kb = kb; self.m = m = kb.m; self.events = []
        self.install()

    def ev(self, what, caller=None):
        m = self.m
        who = f'  <- {m.symname(caller)}' if caller else ''
        self.events.append((m.time_ns / 1e6, f'{what}{who}'))

    def u32(self, a, n=1): return struct.unpack(f'<{n}I', self.m.read(a, 4 * n))

    def hook(self, name, fmt):
        a = self.m.sym_by_name.get(name)
        if a is None: return False
        def fn(m):
            try: self.ev(f'{name}({fmt(m)})', m.reg('ra'))
            except Exception as e: self.ev(f'{name}(<{e}>)', m.reg('ra'))
        self.m.tracepoint(a, fn)
        return True

    def install(self):
        m = self.m; r = lambda n: m.reg(n)
        def mask_pins(lo, hi): return [p for p in range(64) if ((hi << 32 | lo) >> p) & 1]
        def gpio_cfg(m):
            lo, hi, mode, pu, pd, intr, hys = self.u32(r('a0'), 7)
            modes = {0: 'disable', 1: 'input', 2: 'output', 3: 'input_output', 6: 'output_od', 7: 'input_output_od'}
            return f'pins={mask_pins(lo, hi)} mode={modes.get(mode, mode)} pull_up={pu} pull_down={pd} intr={intr} hys={hys}'
        self.hook('gpio_config', gpio_cfg)
        self.hook('gpio_set_level', lambda m: f'{r("a0")}, {r("a1")}')
        self.hook('gpio_get_level', lambda m: f'{r("a0")}')
        self.hook('gpio_set_direction', lambda m: f'{r("a0")}, mode={r("a1")}')
        self.hook('gpio_set_pull_mode', lambda m: f'{r("a0")}, pull={["pullup", "pulldown", "pullup+down", "floating"][r("a1") & 3]}')
        for n in ('gpio_reset_pin', 'gpio_pullup_en', 'gpio_pullup_dis', 'gpio_pulldown_en', 'gpio_pulldown_dis',
                  'gpio_intr_enable', 'gpio_input_enable', 'gpio_output_enable'):
            self.hook(n, lambda m: f'{r("a0")}')
        self.hook('gpio_set_intr_type', lambda m: f'{r("a0")}, type={r("a1")}')
        self.hook('gpio_isr_handler_add', lambda m: f'{r("a0")}, handler={m.symname(r("a1"))}')
        def ldo(m):
            chan, mv, flags = self.u32(r('a0'), 3)
            return f'chan={chan}, {mv} mV, flags={flags:#x}'
        self.hook('esp_ldo_acquire_channel', ldo)
        def ledc_timer(m):
            speed, res, timer, freq, clk, deconf = self.u32(r('a0'), 6)
            return f'speed_mode={speed} duty_resolution={res} bits timer={timer} freq={freq} Hz clk_cfg={clk}'
        self.hook('ledc_timer_config', ledc_timer)
        def ledc_ch(m):
            gpio, speed, ch, intr, timer, duty, hpoint, sleep_mode, flags = self.u32(r('a0'), 9)
            return f'gpio={gpio} speed_mode={speed} channel={ch} timer={timer} duty={duty} hpoint={hpoint} flags={flags:#x} (bit0 = output_invert)'
        self.hook('ledc_channel_config', ledc_ch)
        self.hook('ledc_set_duty', lambda m: f'mode={r("a0")} ch={r("a1")} duty={r("a2")}')
        def i2c(m):
            mode, sda, scl = self.u32(r('a1'), 3)
            pu = m.read(r('a1') + 12, 2)
            clk, = self.u32(r('a1') + 16); flags, = self.u32(r('a1') + 24)
            return f'port={r("a0")} mode={mode} sda={sda} scl={scl} sda_pullup={pu[0]} scl_pullup={pu[1]} clk_speed={clk} Hz clk_flags={flags:#x}'
        self.hook('i2c_param_config', i2c)
        def dsi_bus(m):
            bus_id, lanes, clk_src, mbps = self.u32(r('a0'), 4)
            fl = struct.unpack('<f', struct.pack('<I', mbps))[0]      # float in IDF v5.5 (uint32 before)
            return f'bus_id={bus_id} num_data_lanes={lanes & 0xFF} phy_clk_src={clk_src} lane_bit_rate_mbps={fl:g} (raw {mbps:#x})'
        self.hook('esp_lcd_new_dsi_bus', dsi_bus)
        def dpi(m):
            w = self.u32(r('a1'), 16)
            f = struct.unpack('<f', struct.pack('<I', w[2]))[0]
            return (f'virtual_channel={w[0] & 0xFF} dpi_clk_src={w[1]} dpi_clock_freq_mhz={f:g} pixel_format={w[3]} '
                    f'in/out_color={w[4]}/{w[5]} num_fbs={w[6] & 0xFF} h/v={w[7]}/{w[8]} hsync={w[9]} hbp={w[10]} '
                    f'hfp={w[11]} vsync={w[12]} vbp={w[13]} vfp={w[14]} flags={w[15]:#x}')
        self.hook('esp_lcd_new_panel_dpi', dpi)
        for n in ('tinyusb_driver_install', 'usb_serial_jtag_driver_install', 'esp_restart', 'usb_new_phy',
                  'tusb_cdc_acm_init', 'esp_vfs_fat_sdmmc_mount', 'esp_lcd_panel_reset', 'esp_lcd_panel_init',
                  'esp_lcd_touch_new_i2c_ft5x06'):
            self.hook(n, lambda m: '')
        self.hook('esp_lcd_panel_disp_on_off', lambda m: f'on={r("a1")}')
        # register-level effects
        g = m.gpio
        g.out_listeners.append(lambda pin, lvl: self.ev(f'GPIO{pin} out latch -> {lvl}', None) if pin in PINS else None)
        old_write = g.write
        def gwrite(off, size, val):
            en0 = g.enable
            old_write(off, size, val)
            ch = g.enable ^ en0
            for p in range(64):
                if (ch >> p) & 1 and p in PINS:
                    self.ev(f'GPIO{p} output {"enabled" if (g.enable >> p) & 1 else "disabled"} (latch {(g.out >> p) & 1})')
        g.write = gwrite
        prev = m.bus.write_hooks.get(LP_SYS_USB_CTRL)
        def usb_ctrl(v):
            self.ev(f'LP_SYS.USB_CTRL = {v:#x} (sw_hw_usb_phy_sel={v & 1} sw_usb_phy_sel={(v >> 1) & 1})')
            if prev: prev(v)
        m.bus.write_hooks[LP_SYS_USB_CTRL] = usb_ctrl
        uw = m.usj.write
        def usj_write(off, size, val):
            if off == 0x18: self.ev(f'USB_SERIAL_JTAG.CONF0 = {val:#x} (usb_pad_enable={(val >> 14) & 1} dp_pullup={(val >> 9) & 1})')
            uw(off, size, val)
        m.usj.write = usj_write
        n0 = [0]
        def on_frame(panel):
            cmds = panel.commands
            for t, dt, d in cmds[n0[0]:]:
                self.events.append((t, f'DCS dt={dt:#04x} {d.hex(" ")}'))
            n0[0] = len(cmds)
        m.panel.listeners.append(on_frame)

    def flush_dcs(self):
        for fn in self.m.panel.listeners: fn(self.m.panel)

    def pad_report(self):
        out = []
        for p in PINS:
            v = self.m.bus.shadow.get(IO_MUX + 4 + 4 * p)
            if v is None: continue
            out.append(f'GPIO{p}: IO_MUX={v:#06x} mcu_sel={(v >> 12) & 7} fun_ie={(v >> 9) & 1} fun_wpu={(v >> 8) & 1} '
                       f'fun_wpd={(v >> 7) & 1} drv={(v >> 10) & 3} | output_en={(self.m.gpio.enable >> p) & 1} '
                       f'latch={(self.m.gpio.out >> p) & 1} level={self.m.gpio.level(p)}')
        return out

    def text(self):
        self.flush_dcs()
        return '\n'.join(f'{t:10.3f} {s}' for t, s in sorted(self.events, key=lambda e: e[0]))


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--fw', default=None)
    ap.add_argument('--flash-image', default=None)
    ap.add_argument('--chip-rev', default=None)
    ap.add_argument('--ms', type=float, default=None, help='run this long instead of until app_main returns')
    ap.add_argument('--after-boot-ms', type=float, default=1000)
    ap.add_argument('--out', default=None)
    ap.add_argument('--log', default=None, help='also write the firmware console log here')
    a = ap.parse_args()
    kw = {}
    if a.fw: kw['fw'] = a.fw
    kb = Mass80(flash_image=a.flash_image, chip_rev=tuple(int(x) for x in a.chip_rev.split('.')) if a.chip_rev else None, **kw)
    tr = Trace(kb)
    if a.ms: kb.run_ms(a.ms, wall=3600)
    else: kb.wait_log(r'main_task: Returned from app_main', timeout_ms=120_000, wall=3600).run_ms(a.after_boot_ms, wall=3600)
    out = tr.text() + '\n\n-- pads at the end --\n' + '\n'.join(tr.pad_report())
    if a.out: open(a.out, 'w').write(out + '\n')
    else: print(out)
    if a.log: open(a.log, 'w').write('\n'.join(kb.lines) + '\n')


if __name__ == '__main__':
    main()
