# Contract: GPU statistics (service only)

No protocol change: fills the existing optional `gpu`, `gpu_temp`, `gpu_mem_used`, `gpu_mem_total` STATS keys.

| lane | branch | scope |
|---|---|---|
| service | `gpu-stats` | implementations of the existing GPU source trait in `m80d`: macOS Apple Silicon (IOReport / IOAccelerator performance statistics via IOKit — no `sudo`, no spawning `powermetrics`), macOS Intel (IOAccelerator), Windows (D3DKMT / PDH "GPU Engine" counters for utilisation and adapter memory; NVML when an NVIDIA driver is present for temperature) |

Paths: `host/crates/m80d/src/features/stats/source/gpu.rs` (the `GpuSource` trait and the platform selection) and
new per-platform modules next to it (`features/stats/source/gpu/<platform>.rs` or similar); no registry line.

Rules: sampling must not raise idle cost measurably (target < 0.1 % of a core added; no subprocesses; no
elevated privileges); any failure degrades to "absent", never an error or a stall; values use protocol units
(percent ×10, °C ×10, MiB). `unsafe` FFI is allowed here, confined to one module per platform with safe
wrappers. Tests: pure parsing/normalisation logic unit-tested with recorded samples; a live smoke test that
is skipped unless `M80_LIVE_GPU=1`; Windows code compiled in CI configuration but marked untested until run
on a Windows machine.
