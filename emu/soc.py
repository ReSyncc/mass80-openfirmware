"""Assemble the ESP32-P4 SoC + MASS80 screen-module board around a firmware image."""
import hashlib, os, struct
from emu.machine import Machine, fwimage
from emu.flash import Flash, FLASH_SIZE
from emu.periph.uart import Uart
from emu.periph.ledc import Ledc
from emu.periph.mspi import FlashSpi1, Mmu
from emu.periph.psram import HexPsram
from emu.periph.intc import Intc
from emu.periph.timers import Systimer, Timg, LpWdt
from emu.periph.lp_timer import LpTimer, BASE as LP_TIMER_BASE
from emu.periph.gpio import Gpio
from emu.periph.pogo import PogoMux, PANELS
from emu.periph.i2c import I2cMaster, Ft5x06
from emu.periph.dma2d import Dma2d
from emu.periph.sdmmc import SdmmcHost, SdCard
from emu.periph.sha import Sha
from emu.periph.display import DwGdma, DsiHost, Panel
from emu.periph import usb_otg
from emu.periph.usj import UsbSerialJtag
from emu.usbhost import UsbHost

ROOT = os.path.join(os.path.dirname(__file__), '..')
DEFAULT_FW = os.path.join(ROOT, 'smartKeyboard_260302.bin')
DEFAULT_ROM = os.path.join(ROOT, 'third_party/esp-rom-elfs/esp32p4_rev0_rom.elf')
REAL_UNIT_CHIP_REV = (1, 3)       # the owner's unit (re/FINDINGS.md section 9): ESP32-P4 v1.3

# recovered symbol tables, by SHA-256 of the app image (the vendor builds have no ELF)
SYMBOL_FILES = {
    '66585c030d652fdc93250d03005541b84969d739f54e900af251f81871da070b': 're/symbols.json',   # smartKeyboard_260302.bin
    'a2005a2d4094d705d663697dd19307005fd0afd5ad4dd4e4ab694e119f333a14': 're/symbols-0.13.4.json',   # 0.13.4, the owner's unit
}

def elf_symbols(path):
    """addr -> name for the functions/objects of an ELF (used for images we built ourselves)."""
    from elftools.elf.elffile import ELFFile
    out = {}
    with open(path, 'rb') as f:
        st = ELFFile(f).get_section_by_name('.symtab')
        for s in (st.iter_symbols() if st else ()):
            if s.name and s['st_value'] and s['st_info']['type'] in ('STT_FUNC', 'STT_OBJECT'):
                out.setdefault(s['st_value'], s.name)
    return out

def load_symbols(m, fw):
    """Vendor images: the symbols recovered for that build (SYMBOL_FILES, by image hash). Our own builds: the .elf
    next to the .bin."""
    import json
    rel = SYMBOL_FILES.get(hashlib.sha256(m.img.raw).hexdigest())
    if rel:
        try:
            m.add_symbols({int(k, 16): v['name'] for k, v in json.load(open(os.path.join(ROOT, rel))).items()})
        except FileNotFoundError: pass
        return
    if not isinstance(fw, str): return
    elf = os.path.splitext(fw)[0] + '.elf'
    if os.path.exists(elf): m.add_symbols(elf_symbols(elf))

# --- what outlives a chip reset ----------------------------------------------------------------------------------
LP_RAM, LP_RAM_SIZE = 0x50108000, 0x8000          # LP SRAM: RTC_NOINIT_ATTR data, kept unless the power goes
LP_SYS, LP_SYS_SIZE = 0x50110000, 0x400           # LP_SYSTEM_REG: LP_STOREn (reset-reason hint), SYS_CTRL, USB_CTRL
LP_SYS_CTRL = LP_SYS + 0x08                        # bit1 SYS_SW_RST (WT), bit2 FORCE_DOWNLOAD_BOOT
LP_CLKRST_RESET_CAUSE = 0x50111010                 # HPCORE0 cause [12:7], HPCORE1 [19:14]: what rtc_get_reset_reason reads
LP_CLKRST_HPCPU_RESET_CTRL0 = 0x50111014           # HPCORE0_SW_RESET bit13, HPCORE1_SW_RESET bit29 (WT)
USJ_BASE = 0x500D2000
# The USB peripherals a CPU reset (esp_restart() on the P4) or a core reset leaves as they were -- USB_OTG11 (TinyUSB's
# core: still connected, its address and endpoints intact), the USB-Serial-JTAG -- and the registers that keep them
# that way: HP_SYS_CLKRST.SOC_CLK_CTRL1/2 (bus clocks; "reset only by a chip reset"), LP_AON_CLKRST
# HP_USB_CLKRST_CTRL0/1 (PHY clocks, module resets; LP domain) and USB_WRAP (OTG11 pad logic). The unit after flash-1's
# `reboot`: the old link port stayed on the Mac's bus until the new boot started TinyUSB again
# (~/m80-first/m80d-session.log); docs/contracts/safemode "USB in safe mode". [hypothesis from that one observation]
USB_KEEP_REGS = (0x500E6018, 0x500E601C, 0x50111044, 0x50111048)
USB_WRAP_BASE, USB_WRAP_SIZE = 0x50080000, 0x400
EFUSE_RD_MAC_SYS_2 = 0x5012D04C                    # efuse_hal_get_major/minor_chip_version read this word
RST_POWERON, RST_CORE_SW, RST_CPU_SW = 0x01, 0x03, 0x0C
RESET_KINDS = ('cpu', 'system', 'rtc', 'power')


class Board:
    """Everything that is not the ESP32-P4 and therefore outlives a chip reset: the flash chip, the SD card, the
    touch controller (and the finger on it), the M-Panel on the pogo contacts, the LCD's presence, the console
    sink and the USB host on the other end of the cable."""
    def __init__(self, fw, uart_sink, sdcard, flash_data, flash_image=None, chip_rev=None, insn_ns=None):
        self.uart_sink = uart_sink
        if flash_image is not None:         # a whole flash (e.g. read from a real unit): used verbatim
            self.flash = Flash(None, base=flash_image)
        else:
            self.flash = Flash(open(fw, 'rb').read(), base=flash_data)
        self.chip_rev = chip_rev            # (major, minor) in the eFuse wafer-version fields; None: blank eFuses (v0.0)
        self.insn_ns = insn_ns              # virtual ns per instruction (None: Machine default, 10 = 100 MIPS)
        sd_img = sdcard if sdcard is not None else os.path.join(ROOT, 'build/sdcard.img')
        self.sdcard = SdCard(sd_img) if sd_img and os.path.exists(sd_img) else None
        self.touch = Ft5x06()
        self.touch_attached = True          # False: the FT5x06 does not answer (NACK), e.g. not fitted / dead
        self.pogo_value = PANELS['dark']    # M-Panel contacts (bit n = contact n): 0xDF "dark" fitted; 0xFF = no panel
        self.panel_connected = True         # False: the LCD does not answer DSI reads (display bring-up hangs)
        self.usbhost = None


def load_flash_image(src):
    """8 MB flash image from a path or bytes (a full dump of a unit, as esptool read_flash writes it)."""
    data = open(src, 'rb').read() if isinstance(src, (str, os.PathLike)) else bytes(src)
    if len(data) != FLASH_SIZE: raise ValueError(f'flash image must be {FLASH_SIZE} bytes, got {len(data)}')
    return data


def build(fw=DEFAULT_FW, rom=DEFAULT_ROM, trace_mmio=False, uart_sink=None, sdcard=None, flash_data=None,
          flash_image=None, chip_rev=None, insn_ns=None):
    """flash_data: start from this 8 MB flash content (e.g. a previous run's m.flash.data, to keep NVS);
    the partition table and the app image are rewritten on top of it.
    flash_image: boot from a complete flash image instead (path or bytes, e.g. the dump of a real unit): its
    partition table, NVS and the app in its factory partition are used as they are; `fw` is ignored. The 2nd-stage
    bootloader in it is not run (its hand-off is modelled, as for an app image).
    chip_rev: (major, minor) chip revision the eFuses report (REAL_UNIT_CHIP_REV for the owner's unit); default:
    blank eFuses, i.e. v0.0, the emulator's long-standing behaviour.
    insn_ns: virtual nanoseconds per executed instruction (default 10, i.e. 100 MIPS per hart; the chip runs at
    360 MHz). A heavier image can be given a faster virtual CPU (e.g. 3 = 333 MIPS) so that its software timeouts
    (task watchdog, lock waits) relate to its work as on the chip; runs stay deterministic either way.

    The machine powers up (reset cause CHIP_POWER_ON). Chip resets later on (esp_restart, panics, watchdogs,
    m.request_reset(), harness power_cycle()) rebuild it in place through chip_reset()."""
    if flash_image is not None:
        board = Board(None, uart_sink, sdcard, None, flash_image=load_flash_image(flash_image), chip_rev=chip_rev,
                      insn_ns=insn_ns)
        fl = board.flash
        fw = fwimage.loads(fl.data[fl.app_offset:])
    else:
        board = Board(fw, uart_sink, sdcard, flash_data, chip_rev=chip_rev, insn_ns=insn_ns)
    m = Machine(fw, rom, trace_mmio=trace_mmio)
    m.board = board
    m.resets = []
    m.download_mode = m.download_mode_requested = False
    m.force_download_next = False
    _assemble(m, reason=RST_POWERON)
    return m


def chip_reset(m, kind, reason, why):
    """Reset the chip in place (Machine.reset_hook). What survives, by kind:
         cpu     esp_restart() (LP_AON_CLKRST HPCORE0_SW_RESET), MWDT/RWDT "reset CPU": LP RAM, LP_SYS registers
                 (USB PHY mux, reset-reason hint, force-download flag) and the USB peripherals (USB_KEEP_REGS: the
                 OTG cores and the USB-Serial-JTAG go on as they were, the virtual host keeps its view); every other
                 HP peripheral is rebuilt (simplification: on the chip they keep their state until the next boot
                 re-initialises them)
         system  LP_SYS.SYS_SW_RST, watchdog "reset system", the flashing tool's USB-Serial-JTAG reset: the same
         rtc     RWDT "reset RTC": LP RAM only (USB peripherals, PHY mux, clocks rebuilt)
         power   power cycle: nothing but the board (flash, SD card, ...)
       ROM download mode: the P4 ROM picks the boot mode from the strapping value latched in GPIO_STRAP_REG only
       (its main(); it never reads FORCE_DOWNLOAD_BOOT), and a CPU reset does not latch the straps again. So only a
       *system* (core) reset with LP_SYS FORCE_DOWNLOAD_BOOT set -- or the flashing tool's USB-Serial-JTAG reset with
       DTR, `m.request_download_reset()` -- enters the downloader: `m.download_mode` / `m.download_mode_requested`
       are set and no hart runs. The flag is not consumed (the ROM clears it only on its USB-OTG reset path); a CPU
       reset with it set boots the app as usual (seen on the unit: flash-1's REBOOT "bootloader"). Only a power
       cycle leaves the downloader.
       The 2nd-stage bootloader is not run; its effect is modelled: every watchdog starts disabled."""
    assert kind in RESET_KINDS, kind
    carry = {'time_ns': m.time_ns, 'insn_count': m.insn_count, 'resets': m.resets, 'board': m.board,
             'forward_faults': m.forward_faults, 'uart1_tx': bytes(m.uart1.tx_out),
             'download_requested': m.download_mode_requested and kind != 'power'}
    if kind != 'power': carry['lp_ram'] = m.read(LP_RAM, LP_RAM_SIZE)
    # the LP timer (LP-AON, docs/contracts/clock CK4): counts on through CPU and core resets; through the RTC
    # watchdog's full reset per the board switch lp_timer_on_rtc ('keep' | 'zero'); a power cycle starts it at 0
    keep_lp = kind in ('cpu', 'system') or (kind == 'rtc' and getattr(m.board, 'lp_timer_on_rtc', 'keep') == 'keep')
    carry['lp_timer'] = m.lp_timer.carry() if keep_lp else {'rate_hz': m.lp_timer.rate_hz}
    if kind in ('cpu', 'system'):
        carry['lp_sys'] = {a: v for a, v in m.bus.shadow.items() if LP_SYS <= a < LP_SYS + LP_SYS_SIZE}
        carry['usb'] = (m.usb_fs, m.usb_hs, m.usj)
        carry['usb_regs'] = {a: v for a, v in m.bus.shadow.items()
                             if a in USB_KEEP_REGS or USB_WRAP_BASE <= a < USB_WRAP_BASE + USB_WRAP_SIZE}
    forced = getattr(m, 'force_download_next', False)
    m.force_download_next = False
    download = kind == 'system' and (forced or bool(carry['lp_sys'].get(LP_SYS_CTRL, 0) >> 2 & 1))
    if LP_SYS_CTRL in carry.get('lp_sys', {}): carry['lp_sys'][LP_SYS_CTRL] &= ~(1 << 1)   # WT bit
    m.resets.append({'ms': m.time_ns // 1_000_000, 'kind': kind, 'reason': reason, 'why': why, 'download': download})
    if kind == 'power': m.board.touch.power_on()  # the board's parts lose power too (the LCD model is rebuilt anyway)
    sink = m.board.uart_sink
    if sink: sink(f'[emu] chip reset: {why} ({kind}, cause {reason:#04x}){" -> ROM download mode" if download else ""}')

    old = (m.cores, m.ram)                       # alive until the old harts' Unicorn instances are gone
    for c in m.cores: c.running = False
    Machine.__init__(m, m.fw_path, m.rom_path, trace_mmio=m.trace_mmio, ncores=m.ncores)
    m.time_ns, m.insn_count, m.resets, m.board = carry['time_ns'], carry['insn_count'], carry['resets'], carry['board']
    m.forward_faults = carry['forward_faults']
    m.download_mode, m.download_mode_requested = download, download or carry['download_requested']
    if 'lp_ram' in carry:
        m.write(LP_RAM, carry['lp_ram'])
        for s in m.img.segments:                 # the bootloader reloads RTC data segments on every non-wake boot
            if LP_RAM <= s.vaddr < LP_RAM + LP_RAM_SIZE: m.write(s.vaddr, s.data)
    _assemble(m, reason=reason, lp_sys=carry.get('lp_sys'), usb=carry.get('usb'), usb_regs=carry.get('usb_regs'),
              kind=kind, lp_timer=carry['lp_timer'])
    m.uart1.tx_out += carry['uart1_tx']          # already on the wire before the reset
    if download:
        m.halted = True
        for c in m.cores: c.running = False
    del old
    import gc; gc.collect()                      # release the old harts' Unicorn instances and RAM promptly


def request_download_reset(m, why='flashing tool: USB-Serial-JTAG reset into the ROM downloader'):
    """What esptool's USB-Serial-JTAG reset does (RTS reset with DTR set): a core reset that the USJ steers into ROM
    download mode (reset cause CORE_USB_UART). Needs the USJ enumerated by the host (m.usbhost.usj_present)."""
    m.force_download_next = True
    m.request_reset('system', 0x17, why)
Machine.request_download_reset = request_download_reset


def _assemble(m, reason, lp_sys=None, usb=None, usb_regs=None, kind='power', lp_timer=None):
    """Peripherals, board wiring and the state the mask ROM / 2nd-stage bootloader leave behind, around a freshly
    initialised Machine (first power-up or after chip_reset())."""
    board = m.board
    m.reset_hook = chip_reset
    if board.insn_ns: m.ns_per_insn = board.insn_ns
    load_symbols(m, m.fw_path)
    m.uart0 = Uart(board.uart_sink); m.bus.add(0x500CA000, 0x1000, m.uart0)
    m.flash = board.flash
    m.bus.add(0x5008D000, 0x1000, FlashSpi1(m.flash))
    m.mmu_flash = Mmu(m.flash, 0x40000000, 'flash'); m.bus.add(0x5008C000, 0x1000, m.mmu_flash)
    m.mmu_psram = Mmu(None, 0x48000000, 'psram'); m.bus.add(0x5008E000, 0x1000, m.mmu_psram)

    m.intc = Intc(m)
    # UART1: host link (M80 Link protocol). Tests use m.uart1.host_write()/host_read(); emu/linkbridge.py
    # exposes it on a TCP port.
    m.uart1 = Uart(intc=m.intc, irq='UART1', line_mode=False); m.bus.add(0x500CB000, 0x1000, m.uart1)
    m.tickers.append(m.uart1)
    m.ledc = Ledc(); m.bus.add(0x500D3000, 0x1000, m.ledc)
    m.systimer = Systimer(m.intc); m.bus.add(0x500E2000, 0x1000, m.systimer); m.tickers.append(m.systimer)
    # the counters start at 0 at every reset (esp_restart_noos resets SYSTIMER too), so uptime restarts with the boot
    m.systimer.unit_off = [-(m.time_ns * 16 // 1000)] * 2
    # timer groups: MWDT0 = ESP-IDF's task watchdog, MWDT1 = the interrupt watchdog; LP_WDT = the RTC watchdog
    m.timg = [Timg(m.intc, 'TG0_WDT_LEVEL', 'TIMG0'), Timg(m.intc, 'TG1_WDT_LEVEL', 'TIMG1')]
    m.bus.add(0x500C2000, 0x1000, m.timg[0]); m.bus.add(0x500C3000, 0x1000, m.timg[1])
    m.lp_wdt = LpWdt(m.intc); m.bus.add(0x50116000, 0x1000, m.lp_wdt)
    m.lp_timer = LpTimer(m.time_ns, **(lp_timer or {})); m.bus.add(LP_TIMER_BASE, 0x1000, m.lp_timer)   # rtc_time_get()
    m.tickers += [m.timg[0], m.timg[1], m.lp_wdt]
    m.gpio = Gpio(m.intc); m.bus.add(0x500E0000, 0x1000, m.gpio)
    m.pogo = PogoMux(m.gpio, board=board, bus=m.bus)      # valid reads need LDO 4 + GPIO45 pull-down (emu/periph/pogo.py)
    m.panel = Panel(m, m.gpio); m.panel.connected = board.panel_connected; m.tickers.append(m.panel)  # RESX = GPIO27
    m.gdma = DwGdma(m.intc, m.panel); m.bus.add(0x50081000, 0x1000, m.gdma); m.tickers.append(m.gdma)
    m.dsi = DsiHost(m.panel); m.bus.add(0x500A0000, 0x800, m.dsi)
    m.sdcard = board.sdcard
    m.sdmmc = SdmmcHost(m.intc, m.sdcard, clock=lambda: m.time_ns); m.bus.add(0x50083000, 0x1000, m.sdmmc)
    m.tickers.append(m.sdmmc)                             # (the card latency model; nothing to do without it)
    m.dma2d = Dma2d(m.intc); m.bus.add(0x50088000, 0x1000, m.dma2d)
    m.sha = Sha(); m.bus.add(0x50091000, 0x1000, m.sha)   # SHA accelerator, block mode (mbedTLS SHA-256)
    m.touch = board.touch
    m.touch.clock = lambda: m.time_ns
    m.gpio.drive_listeners.append(lambda pin, st: m.touch.on_rst(st) if pin == 22 else None)   # FT5x06 RSTN = GPIO22
    m.i2c = [I2cMaster(m.intc, 'I2C0'), I2cMaster(m.intc, 'I2C1')]
    m.bus.add(0x500C4000, 0x1000, m.i2c[0]); m.bus.add(0x500C5000, 0x1000, m.i2c[1])
    if board.touch_attached:
        for bus in m.i2c: bus.attach(0x38, m.touch)    # which port is used is the firmware's choice
    for i in range(4):                             # HP_SYSTEM.CPU_INT_FROM_CPU_n: software cross-core interrupts
        m.bus.write_hooks[0x500E5010 + 4 * i] = (lambda n: lambda v: m.intc.set(f'FROM_CPU_INTR{n}', v & 1))(i)
    # USB: DWC2 OTG cores (FS = USB_OTG11, used by TinyUSB rhport 0; HS = USB_OTG), the USB-Serial-JTAG, and the
    # virtual host on the board's USB connector.  m.usbhost.cdc is the host side of a CDC-ACM link (emu/usbhost.py).
    if usb:                                        # a CPU / core reset: the same controllers go on (USB_KEEP_REGS)
        m.usb_fs, m.usb_hs, m.usj = usb
        for d in usb: d.intc = m.intc
    else:
        m.usb_fs = usb_otg.DwcOtg(m.intc, usb_otg.FS_CONFIG)
        m.usb_hs = usb_otg.DwcOtg(m.intc, usb_otg.HS_CONFIG)
        m.usj = UsbSerialJtag(None, intc=m.intc)
    m.bus.add(0x50040000, 0x40000, m.usb_fs)
    m.bus.add(0x50000000, 0x40000, m.usb_hs)
    m.bus.add(USJ_BASE, 0x1000, m.usj)
    for a, v in (usb_regs or {}).items(): m.bus.shadow[a] = v
    if board.usbhost is None:
        board.usbhost = UsbHost(m, [m.usb_fs, m.usb_hs])
        board.usbhost.usj = m.usj; m.usj.host = board.usbhost
        board.usbhost.power_on()
    else:
        board.usbhost.chip_reset([m.usb_fs, m.usb_hs], m.usj, kind)
    if usb:
        for c in (m.usb_fs, m.usb_hs): c._update()
        m.usj._update()
    m.usbhost = board.usbhost; m.tickers.append(m.usbhost)
    def usb_rst(v):
        for c in (m.usb_fs, m.usb_hs): c.on_periph_reset(v)
    m.bus.write_hooks[usb_otg.USB_CLKRST_CTRL1] = usb_rst
    for a in (usb_otg.SOC_CLK_CTRL1, usb_otg.USB_WRAP_OTG_CONF, usb_otg.LP_SYS_USB_CTRL):
        m.bus.write_hooks[a] = lambda v: m.usbhost.poke()   # clock gate / pad pull-ups / PHY routing changed

    # --- chip resets the firmware triggers ------------------------------------------------------------------------
    def cpu_reset_ctrl(v):                         # esp_cpu_reset() -> cpu_utility_ll_reset_cpu()
        if v >> 13 & 1: m.request_reset('cpu', RST_CPU_SW, 'software CPU reset (esp_restart)')
        # HPCORE1_SW_RESET alone (esp_restart_noos on the app CPU's side, before the stall): the ROM would restart
        # the app CPU at the boot address; esp_restart_noos stalls it right away, so nothing to model
    m.bus.write_hooks[LP_CLKRST_HPCPU_RESET_CTRL0] = cpu_reset_ctrl
    m.bus.read_clr[LP_CLKRST_HPCPU_RESET_CTRL0] = (1 << 13) | (1 << 29)
    def sys_ctrl(v):                               # LP_SYS.SYS_CTRL: SYS_SW_RST = digital system reset
        if v >> 1 & 1: m.request_reset('system', RST_CORE_SW, 'software system reset (LP_SYS.SYS_SW_RST)')
    m.bus.write_hooks[LP_SYS_CTRL] = sys_ctrl
    m.bus.read_clr[LP_SYS_CTRL] = 1 << 1
    for a, v in (lp_sys or {}).items(): m.bus.shadow[a] = v
    m.bus.shadow[LP_CLKRST_RESET_CAUSE] = (reason & 0x3F) << 7 | (reason & 0x3F) << 14

    # --- state the 2nd-stage bootloader / mask ROM leave behind -------------------------------
    for s in m.img.segments:                       # MMU entries for the flash-mapped app segments
        if (s.vaddr >> 24) == 0x40:
            v0 = (s.vaddr & 0x3FFFFFF) >> 16; p0 = (m.flash.app_offset + s.file_off) >> 16
            for k in range(((s.vaddr & 0xFFFF) + len(s.data) + 0xFFFF) >> 16):
                m.mmu_flash.table[v0 + k] = (p0 + k) | (1 << 12)
                m.uc.mem_write(0x40000000 + (v0 + k) * 0x10000, m.flash.read((p0 + k) * 0x10000, 0x10000))
    LD = m.sym_by_name['rom_default_spiflash_legacy_data']
    m.uc.mem_write(LD, struct.pack('<6I4B', m.flash.JEDEC_ID, m.flash.SIZE, 0x10000, 0x1000, 0x100, 0xFFFF, 0, 0, 0, 0))
    m.w32(m.sym_by_name['rom_spiflash_legacy_data'], LD)
    m.bus.shadow[0x5011003C] = 40 | (40 << 16)     # LP_STORE4 = RTC_XTAL_FREQ_REG: 40 MHz crystal
    if board.chip_rev is not None:                 # EFUSE_RD_MAC_SYS_2: wafer minor [3:0], major [5:4] (+ bit 23 = major bit 2)
        major, minor = board.chip_rev
        m.bus.shadow[EFUSE_RD_MAC_SYS_2] = (minor & 0xF) | (major & 3) << 4 | (major >> 2 & 1) << 23

    m.bus.shadow[0x500E6030] = 1 | (1 << 2) | (1 << 3) | (5 << 4)   # PERI_CLK_CTRL00: flash clk = SPLL(480M)/6 = 80 MHz
    m.bus.shadow[0x3FF1027C] = 1 << 3              # CACHE.L2_CACHE_BLOCKSIZE_CONF: 64-byte lines
    m.bus.shadow[0x3FF10278] = 1 << 10             # CACHE.L2_CACHE_CACHESIZE_CONF: 256K
    # PMU.CPU_SW_STALL (code 0x86 = stalled) is mirrored into HP_SYSTEM.CPU_CORESTALLED_ST; a stalled hart stops
    def stalled():
        v = m.bus.shadow.get(0x50115200, 0)
        return (1 if (v >> 24) & 0xFF == 0x86 else 0) | (2 if (v >> 16) & 0xFF == 0x86 else 0)
    def on_stall(v):
        st = stalled()
        for i, c in enumerate(m.cores): c.stalled = bool(st & (1 << i))
    m.bus.read_hooks[0x500E5064] = stalled
    m.bus.write_hooks[0x50115200] = on_stall
    m.bus.read_clr[0x500E6004] = 1 << 4            # HP_SYS_CLKRST.ROOT_CLK_CTRL0: clock-divider update bit self-clears
    m.bus.read_or[0x500E60BC] = 0x155              # HP_SYS_CLKRST.ANA_PLL_CTRL0: all PLL *_CAL_END set

    m.stub_rom(r'Cache_.*')
    for n, a in list(m.sym_by_name.items()):       # ...but geometry getters stay real (they read CACHE regs)
        if n.startswith('Cache_Get_'): m.unpatch(a)
    # ROM console: route ets_printf character output straight to UART0
    def putc(m): m.uart0.write(0, 4, m.reg('a0'))
    for n in ('ets_write_char_uart', 'uart_tx_one_char', 'uart_tx_one_char2', 'uart_tx_one_char3'):
        m.hle(m.sym_by_name[n], putc)
    m.w32(m.sym_by_name['_putc1'], m.sym_by_name['ets_write_char_uart'])
    # second hart: released when the app registers its entry point with the ROM
    def set_appcpu_boot_addr(m):
        m.app_boot_addr = m.reg('a0')
        # 0 = cleared (call_start_cpu1 does that on the app CPU itself; so does esp_restart_noos()): nothing starts
        if m.app_boot_addr: m.start_core(1, m.app_boot_addr, 0x4FF3EFC0)   # ROM app-cpu stack top
    m.hle(m.sym_by_name['ets_set_appcpu_boot_addr'], set_appcpu_boot_addr)
    def delay_us(m):
        m.time_ns += m.reg('a0') * 1000
        m.cur.yield_quantum = True                 # let the other hart make progress
    m.hle(m.sym_by_name['ets_delay_us'], delay_us)
    m.psram = HexPsram(32); m.psram.install(m)                        # no cache model: all cache maintenance is a no-op
    m.cpu_patch_stats = m.install_cpu_patches()

def debug_state(m):
    from emu.p4_irq import SOURCES
    from unicorn.riscv_const import UC_RISCV_REG_MSTATUS
    out = ['asserted: ' + str([SOURCES.get(s, s) for s in m.intc.asserted])]
    for ci in range(2):
        mat = m.intc.matrix[ci]; bank = m.intc.clic.bank[ci]
        maps = {SOURCES.get(o // 4, o // 4): v for o, v in mat.reg.items() if o < 0x200 and v}
        en = {(o - 0x1000) // 4: hex(v) for o, v in bank.items() if o >= 0x1000 and (v >> 8) & 1}
        out.append(f'core{ci} matrix={maps} thresh={bank.get(8, 0):#x} clic_enabled={en} mintstatus={m.cores[ci].mintstatus:#x} mstatus={m.cores[ci].uc.reg_read(UC_RISCV_REG_MSTATUS):#x} wfi={m.cores[ci].wfi}')
    return '\n'.join(out)
Machine.debug_state = debug_state

def profile(m, top=12):
    """Where each hart spent its quanta (sampled at quantum boundaries), by function."""
    import collections
    out = []
    for c in m.cores:
        agg = collections.Counter()
        for pc, n in c.pc_count.items(): agg[m.symname(pc).split('+')[0]] += n
        out.append(f'hart{c.hartid}: ' + ', '.join(f'{k}×{v}' for k, v in agg.most_common(top)))
    return '\n'.join(out)
Machine.profile = profile
