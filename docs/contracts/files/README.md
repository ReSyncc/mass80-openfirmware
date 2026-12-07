# Contract: file transfer on the device (channel 2)

Interfaces are already fixed: channel 2 in `docs/PROTOCOL.md` including the "v1 clarifications" (MKDIR
parents, wrong-offset ERR 2 with `next`, hash-mismatch ERR 7, 60 s idle discard, discard on HELLO, sizes in
bytes). The service and simulator already implement their side; only the firmware is a stub.

| lane | branch | scope |
|---|---|---|
| firmware | `files-fw` | new files component implementing STAT, LIST (paged with `after`), WRITE_BEGIN/CHUNK/END (temp file + sha256 + atomic rename), READ, DELETE (recursive), MKDIR on the SD card; path validation (absolute, no `..`, no NUL, length limit, stays under the SD root); one transfer at a time (second WRITE_BEGIN → ERR 3 busy); free-space check (ERR 6); advertises cap `"files"` |
| service | `files-host` | expose the remaining operations over IPC: `files.list`, `files.stat`, `files.pull` (to a local path), `files.cancel`, `files.transfers`, `files.clear_finished`, `files.delete`, `files.mkdir`; tie transfer progress notifications to the request (`"xfer_id"` returned immediately and present in every `transfers` notification) |
| ui | `files-ui` | file browser for the device SD card (list, upload with progress, download, delete with confirmation, new folder) |

Paths (template: `docs/contracts/README.md`): firmware `firmware/components/files/**` (new component; its channel 2
registration replaces the built-in "not implemented" stub without touching `services`), `tests/test_m80fw_files*.py`;
service `host/crates/m80d/src/features/files/**`, `host/crates/m80-ipc/src/api/files.rs`,
`host/crates/m80ctl/src/cmd/files.rs`, `host/tests/e2e_files*.rs`, `host/docs/ipc/files.md` (the feature already
exists, so no registry line); ui `host/ui/src/features/files/**`.

Acceptance — firmware (emulator with an SD image): upload → read back byte-identical; hash mismatch leaves
no file; interrupted upload leaves no partial file after timeout/HELLO; wrong offset recovery; LIST paging
over >100 entries; every path-validation rule; SD full; SD absent → ERR 4 on everything. Host unit tests for
the path validator and transfer state machine under ASan. Cross-stack: `m80ctl` pushes a 1 MiB file to
emulated firmware and reads it back.
