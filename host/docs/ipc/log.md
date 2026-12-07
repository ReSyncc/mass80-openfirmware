# IPC: the `log` topic

Part of the m80d IPC API; framing, conventions and error codes: [`../IPC.md`](../IPC.md). Types: `m80_ipc::api::log` (`host/crates/m80-ipc/src/api/log.rs`); served by `host/crates/m80d/src/features/log/`.

## Topic `log`

| topic | method | params | when |
|---|---|---|---|
| `log` | `device.log` | `{"lvl": int, "tag": string, "msg": string}` | device log lines (lvl: 1 error, 2 warn, 3 info, 4 debug, 5 verbose) |
