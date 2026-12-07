"""What the unit printed on the guided update, 2026-11-14 (m80fw 0.1.1; ~/m80-update-0.1.1/), verbatim: the fixtures for
the false STOP at U7.4 (a designed full reset read as a watchdog problem) and U7.1's "appeared, 0 lines"."""

# button.log, the second session: Flash mode tapped, then m80fw's full-reset fallback (layer b) back to SAFE MODE
BUTTON_LAYER_B = '''\
=== bootlog session 2026-11-14T22:35:24: console /dev/cu.usbmodem21401 303a:1001 "USB JTAG/serial debug unit" ===
=== console gone after 16.11 s ===
=== console back after 0.68 s (/dev/cu.usbmodem21401) ===
[  16.789] I (530) MSPI DQS: tuning success, best delayline id is 17
[  17.564] I (1487) esp_psram: SPI SRAM memory test OK
[  17.573] I (1497) cpu_start: Pro cpu start user code
[  17.574] I (1497) cpu_start: cpu freq: 360000000 Hz
[  17.574] I (1497) app_init: Application information:
[  17.577] I (1498) app_init: Project name:     m80fw
[  17.581] I (1501) app_init: App version:      0.1.1
[  17.586] I (1505) app_init: Compile time:     Nov 15 2026 02:29:41
[  17.591] I (1510) app_init: ELF file SHA256:  70e208be3...
[  17.595] I (1514) app_init: ESP-IDF:          v5.5.1
[  17.599] I (1518) efuse_init: Min chip rev:     v0.1
[  17.603] I (1522) efuse_init: Max chip rev:     v1.99 
[  17.607] I (1526) efuse_init: Chip rev:         v1.3
[  17.613] I (1530) heap_init: Initializing. RAM available for dynamic allocation:
[  17.618] I (1537) heap_init: At 4FF254F0 len 00015AD0 (86 KiB): RAM
[  17.623] I (1542) heap_init: At 4FF3AFC0 len 00004BF0 (18 KiB): RAM
[  17.629] I (1547) heap_init: At 4FF40000 len 00060000 (384 KiB): RAM
[  17.634] I (1553) heap_init: At 501080B4 len 00007F4C (31 KiB): RTCRAM
[  17.639] I (1558) heap_init: At 30100068 len 00001F98 (7 KiB): TCM
[  17.646] I (1563) esp_psram: Adding pool of 32768K of PSRAM memory to heap allocator
[  17.650] I (1570) spi_flash: detected chip: generic
[  17.653] I (1573) spi_flash: flash io: dio
[  17.656] I (1577) main_task: Started on CPU0
[  17.664] I (1587) esp_psram: Reserving pool of 32K of internal memory for DMA/internal allocations
[  17.667] I (1587) main_task: Calling app_main()
[  17.678] I (1597) safemode: boot: reset wdt, record kept, failed starts 0 -> requested (M-Panel 0x00, 0 ms; touch not_checked, 0 ms)
[  17.688] I (1597) safemode: M-Panel at start-up: early - (not sampled), late - (not sampled), seen 0xDF, armed yes
[  17.702] I (1607) safemode: USB at start-up: power_on (USB_CTRL 0, USJ CONF0 0x4200, OTG11 off, DCTL 0x00000000, OTG_CONF 0x00000) -> untouched; after a full reset (layer b)
[  17.717] W (1627) safemode: SAFE MODE (requested): USB-Serial-JTAG on the connector, no SD / link / NVS. Flash with the flashing tool now, or use the screen: Start normally / Flash mode
[  17.725] I (1637) safemode: safe mode: USB console: on the cable after a full reset, no host yet
[  17.733] I (1647) safemode: safe mode: USB console: on the cable after a full reset, host connected
[  17.744] I (1667) st7701: version: 1.1.5
[  17.904] I (1827) st7701_mipi: LCD ID: FF FF FF
[  17.904] I (1827) st7701_mipi:  st7701->madctl_val: 0x0, st7701->colmod_val: 0x55
[  18.444] I (2367) board.lcd: ST7701 480x480 up (40 vendor init commands)
[  18.664] I (2587) LVGL: Starting LVGL task
[  18.677] E (2597) lcd_panel: esp_lcd_panel_swap_xy(50): swap_xy is not supported by this panel
[  18.694] I (2617) safemode: safe mode screen up
=== ended: stopped with Ctrl-C ===
'''

# restart.log (U7.1, a plain reboot): the console came back, its lines were gone before the port was open
RESTART_ZERO_LINES = '''\
=== bootlog session 2026-11-14T22:30:18: console /dev/cu.usbmodem21401 303a:1001 "USB JTAG/serial debug unit" ===
=== console gone after 0.01 s ===
=== link port: /dev/cu.usbmodem21401 303a:4001 "MASS80 Screen (m80fw)" ===
=== ended: the console went away ===
'''
