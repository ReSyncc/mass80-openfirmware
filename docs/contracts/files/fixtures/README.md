Example payloads for `files` as JSON (`../ipc.md`); every lane's tests load these files.

| file | what |
|---|---|
| `ipc_files_<method>_params.json` | params of `files.<method>` |
| `ipc_files_<method>_result.json` | its result (`ipc_files_empty_result.json`: `files.mkdir`, `files.delete`, `files.cancel`, `files.clear_finished`) |
| `ipc_files_list_truncated_result.json` | a `files.list` result cut at `limit` |
| `ipc_transfer_<state>.json` | one `Transfer` per state (the params of a `transfers` notification); `ipc_transfer_failed.json` was rejected by the device (`error.code` = device ERR code 7, hash mismatch), `ipc_transfer_failed_local.json` failed locally (`error.code` = JSON-RPC `-32004`) |
| `ipc_transfers_sequence_push.json` | the notification lines of one push, in order (progress rows are examples) |
| `ipc_files_error_<kind>.json` | the JSON-RPC `error` object of a failed call (`message` is for humans and varies) |

`paths.json` is not an IPC payload: the device path rules as a case table (accepted, or refused with the rule's name),
checked by the firmware host tests, m80-proto's `validate_path` tests and the emulator test of the real firmware
(`docs/protocol/chan-2-files.md` "Paths").
