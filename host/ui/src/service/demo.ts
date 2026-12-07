// Fake core data for the mock client (tests, browser demo). Plain data with no imports of the
// feature registry, so feature mock slices may import from here without an import cycle.
import type { DevicesList, LinkStatus, StatsSnapshot } from "./types";

export const DEMO_DEVICE_LINK: LinkStatus = {
  state: "linked",
  endpoint: "tcp://127.0.0.1:7880",
  generation: 1,
  device: {
    fw: "m80sim",
    fw_ver: "0.1.0",
    device_id: "5e1180000001",
    proto: 1,
    max_frame: 4096,
    caps: ["stats", "files", "plugins"],
    linked_at_ms: 1_794_528_614_558,
    status: {
      uptime_ms: 836_835,
      heap_free: 312_000,
      psram_free: 29_360_128,
      sd_total: 8_589_934_592,
      sd_free: 6_442_450_944,
      brightness: 80,
      boot_count: 0,
      reset_reason: "poweron",
    },
    page: "home",
  },
};

export const DEMO_WAITING_LINK: LinkStatus = {
  state: "waiting",
  endpoint: "auto (usb 303a:4001)",
  generation: 0,
  attempt: 3,
  retry_in_ms: 1000,
  last_error: "no USB serial device with VID:PID 303a:4001",
};

export const DEMO_STATS: StatsSnapshot = {
  cpu: 584,
  cpu_cores: [1000, 1000, 770, 667],
  cpu_mhz: 3228,
  cpu_temp: 563,
  mem_used: 27958,
  mem_total: 32768,
  net_up: 1059,
  net_down: 1026,
  ts: 1_794_528_616_567,
};

/** `devices.list` answers for the browser demo (`?demo=nodevice&ports=two|safe`), from gaps1's `ipc_devices_list.json`. */
export const DEMO_PORTS: Record<"two" | "safe", DevicesList> = {
  two: {
    endpoint: "auto",
    usb_filter: "303a:4001",
    usb_product: "MASS80 Screen (m80fw)",
    selected: "a1b2c3d4e5f6",
    ports: [
      { path: "/dev/cu.usbmodem1101", vid: 0x303a, pid: 0x4001, manufacturer: "Espressif", product: "MASS80 Screen (m80fw)", serial_number: "M80-A1B2C3D4E5F6", matches: true, device_id: "a1b2c3d4e5f6", role: "keyboard" },
      { path: "/dev/cu.usbmodem2101", vid: 0x303a, pid: 0x4001, manufacturer: "Espressif", product: "MASS80 Screen (m80fw)", serial_number: "M80-0A0B0C0D0E0F", matches: true, device_id: "0a0b0c0d0e0f", role: "keyboard" },
      { path: "/dev/cu.usbmodem3101", vid: 0x303a, pid: 0x1001, manufacturer: "Espressif", product: "USB JTAG/serial debug unit", serial_number: "60:55:F9:00:00:01", matches: false, device_id: null, role: "chip_port" },
      { path: "/dev/cu.Bluetooth-Incoming-Port", vid: null, pid: null, manufacturer: null, product: null, serial_number: null, matches: false, device_id: null, role: "other" },
    ],
  },
  safe: {
    endpoint: "auto",
    usb_filter: "303a:4001",
    usb_product: "MASS80 Screen (m80fw)",
    selected: null,
    ports: [
      { path: "/dev/cu.usbmodem3101", vid: 0x303a, pid: 0x1001, manufacturer: "Espressif", product: "USB JTAG/serial debug unit", serial_number: "60:55:F9:00:00:01", matches: false, device_id: null, role: "chip_port" },
    ],
  },
};
