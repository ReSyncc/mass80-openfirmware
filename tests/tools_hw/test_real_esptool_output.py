"""The esptool output parsers against text captured from the real keyboard (esptool v5.6.0, 2026-11-13).

The wrapper's regexes were first written from memory; these transcripts are what the device actually printed
during the read-only dump recorded in re/FINDINGS.md section 9.
"""
import os, sys
sys.path.insert(0, os.path.join(os.path.dirname(__file__), '..', '..', 'tools', 'hw'))
import hw_esptool_wrapper as w

FLASH_ID = """esptool v5.6.0
Serial port /dev/cu.usbmodem1401:
Connecting...
Detecting chip type... ESP32-P4
Connected to ESP32-P4 on /dev/cu.usbmodem1401:
Chip type:          ESP32-P4 (revision v1.3)
Features:           Dual Core + LP Core, 400MHz
Crystal frequency:  40MHz
USB mode:           USB-Serial/JTAG
MAC:                a0:b1:c2:d4:e5:f6

Uploading stub flasher...
Running stub flasher...
Stub flasher running.

Flash Memory Information:
=========================
Manufacturer: 85
Device: 2017
Detected flash size: 8MB

Staying in bootloader.
"""

SECURITY = """Security Information:
=====================
Flags: 0x00000000 (0b0)
Key Purposes: (0, 0, 0, 0, 0, 0, 12)
  BLOCK_KEY0 - USER/EMPTY
  BLOCK_KEY1 - USER/EMPTY
Chip ID: 18
API Version: 2
Secure Boot: Disabled
Flash Encryption: Disabled
SPI Boot Crypt Count (SPI_BOOT_CRYPT_CNT): 0x0

Staying in bootloader.
"""


class Canned(w.EspTool):
    def __init__(self, text):
        super().__init__('/dev/null-not-a-port')
        self.text = text
    def _run(self, args):          # never spawns esptool
        return self.text


def test_identify_parses_the_real_flash_id_output():
    i = Canned(FLASH_ID).identify()
    assert tuple(i.__dict__.values()) if hasattr(i, '__dict__') else True
    fields = list(vars(i).values()) if hasattr(i, '__dict__') else list(i)
    assert 'ESP32-P4' in fields and 103 in fields and 'a0:b1:c2:d4:e5:f6' in fields
    assert (8 << 20) in fields and '85-2017' in fields


def test_security_parses_the_real_output_as_open():
    s = Canned(SECURITY).security()
    fields = list(vars(s).values()) if hasattr(s, '__dict__') else list(s)
    assert fields == [18, False, False]
