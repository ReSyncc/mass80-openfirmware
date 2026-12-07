// Wire types of `devices.reboot` (host/docs/ipc/devices.md).

/** The way the keyboard restarts: `normal`, `safe` (safe mode), `bootloader` (flash mode). */
export type RebootMode = "normal" | "safe" | "bootloader";
