# Channel 1: system

Host metrics pushed to the device (built-in "system stats" data source). Capability: `"stats"`.
Framing and shared rules: [`README.md`](README.md). Golden frames: [`vectors/system.json`](vectors/system.json).

| method | name | dir | payload |
|---|---|---|---|
| 1 | STATS | host→dev EVT | map; every key optional — the device shows what it gets |
| 2 | SUBSCRIBE | dev→host REQ | `{"interval_ms": uint, "keys": [text]?}` → `{}`; interval 0 stops the stream |

STATS keys: `cpu` (percent ×10, uint 0–1000), `cpu_cores` ([uint] per-core ×10), `cpu_mhz`, `cpu_temp`
(°C ×10, int), `gpu` (×10), `gpu_temp` (×10), `gpu_mem_used`/`gpu_mem_total` (MiB), `mem_used`/`mem_total`
(MiB), `net_up`/`net_down` (bytes/s), `ts` (unix ms). Default cadence when the device has not subscribed: 1 s.
