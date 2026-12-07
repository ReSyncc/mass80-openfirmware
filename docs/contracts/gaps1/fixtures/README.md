Example payloads for the `gaps1` contract (`../README.md`) as JSON; every lane's tests load these files, relative
to the repo root. Byte strings are lowercase hex text. Times are wall-clock Unix ms and are compared loosely.

## Wire

`{"chan", "kind", "method", "payload"}` (kind 0 REQ, 1 RSP, 2 EVT, 3 ERR). The byte-exact frames are in
`vectors.json`, generated from `vectors.py` by `python tools/m80link.py` (names `gaps1_*`, append only; the C, Rust
and Python conformance suites pick the file up by themselves).

| file | message |
|---|---|
| `control_get_ui_page_req.json`, `control_get_ui_page_rsp.json` | GET `ui.page` and its answer (row 3) |
| `control_get_ui_page_old_err.json` | a firmware without the key: ERR 4 `unknown key` |
| `control_page_shown_evt.json` | PAGE_SHOWN: the keyboard now shows Stats |
| `control_changed_brightness_refused_rsp.json` | the power feature refuses a keyboard brightness report (row 6) |
| `system_subscribe_req.json` | SUBSCRIBE as the device sends it for a stats section with `interval_ms` 2000 (rows 10, 11) |
| `files_rename_req.json`, `files_rename_rsp.json` | RENAME (row 24) |
| `files_rename_cases.json` | the RENAME case table (below) |
| `power_refresh_req.json`, `power_refresh_rsp.json` | REFRESH (row 9) |
| `power_refresh_not_on_err.json`, `power_refresh_busy_err.json` | REFRESH refused: the display is not on; a pass runs |
| `power_policy_set_brightness_req.json` | POLICY_SET with `brightness` 55 (row 6) |
| `power_policy_set_brightness_err.json` | POLICY_SET with a bad `brightness` |
| `power_policy_get_brightness_rsp.json` | POLICY_GET of a firmware that knows `brightness` |

`files_rename_cases.json` is `{"before": [path], "cases": [{"name", "from", "to", "result", "after": [path]}]}`:
the card holds `before` (a path ending in `/` is a directory, everything else an empty file) before each case;
`result` is `"ok"` or the ERR payload `{"code", "msg"}` (or `{"code", "msg_prefix"}` where the rest of the message
is the path rule's text); `after` is what the card holds afterwards. The firmware host tests, the emulator,
m80-sim and m80d (for the cases it refuses itself) run every case.

## Profile section `stats.cbor`

| file | content |
|---|---|
| `stats_section_default.json` | `{"decoded", "cbor_hex"}`: the neutral layout, canonical CBOR (what the device assumes without a file; the service builds no file for it) |
| `stats_section_example.json` | the same for `["mem", "cpu", "net", "gpu_temp"]` at 2000 ms |
| `stats_section_cases.json` | `[{"name", "cbor_hex" (null: the profile has no `stats.cbor`), "decoded", "layout": {"shown", "interval_ms"}, "source": "section" \| "default"}]`: what the device makes of each file (README "Device: reading the section") |
| `archive_part_stats.json` | the stats provider's part of a profile export |

## IPC

A method file is `{"params": object | null, "result": object}`, or `{"params", "error": {"code", "message",
"data"?}}`; a notification file is the `params` of one notification. `message` texts are examples, not contract.

| file | method |
|---|---|
| `ipc_service_login_item_get.json`, `ipc_service_login_item_set.json` | **superseded** (`docs/contracts/lifecycle/`: the methods are dropped; no lane loads these) |
| `ipc_service_login_item_unsupported.json`, `ipc_service_login_item_set_unsupported_error.json` | **superseded**, as above |
| `ipc_status.json` | `status` with `service.log_path`, `service.last_time_sync_ms`, `link.device.page` |
| `ipc_status_not_linked.json` | `status` before any device and from a terminal: both new `service` fields null |
| `ipc_link_state_page.json` | a `link.state` notification after the keyboard moved to Settings |
| `ipc_devices_list.json` | `devices.list`: two keyboards, the chip's port, another port; `role`, `selected` |
| `ipc_devices_select.json`, `ipc_devices_select_any.json` | `devices.select` a keyboard, and back to any keyboard |
| `ipc_devices_select_endpoint_error.json`, `ipc_devices_select_bad_id_error.json` | its errors |
| `ipc_activity_recent.json`, `ipc_activity_recent_kinds.json` | `activity.recent`, all kinds and filtered |
| `ipc_activity_notification.json` | one `activity` notification |
| `activity_kinds.json` | `{kind: [Entry]}`: example entries of every kind built in this pass |
| `ipc_power_get.json` | `power.get` in the this-computer scope, no brightness set there |
| `ipc_power_get_slot.json` | `power.get {"slot": "global"}` from the same state |
| `ipc_power_set_policy_brightness.json`, `ipc_power_set_policy_brightness_clear.json` | brightness set, and cleared, in the active slot |
| `ipc_power_set_policy_slot.json` | the global slot written while this computer's is active |
| `ipc_power_set_policy_slot_scope_error.json`, `ipc_power_set_policy_brightness_error.json` | errors |
| `ipc_power_notification_policy.json` | the new `power` notification part |
| `ipc_power_refresh.json`, `ipc_power_refresh_not_on_error.json`, `ipc_power_refresh_old_firmware_error.json` | `power.refresh` |
| `ipc_theme_get_slot.json` | `theme.get {"slot": "global"}` (the theme fixtures' state: `dusk` active in this computer's slot) |
| `ipc_theme_set_slot.json`, `ipc_theme_set_slot_error.json` | `theme.set {"id", "slot"}` and the scope-and-slot error |
| `ipc_theme_save.json`, `ipc_theme_save_replace.json` | `theme.save` of a new theme (`tide`, Slate renamed) and over `dusk` |
| `ipc_theme_save_invalid_error.json`, `ipc_theme_save_exists_error.json` | its errors |
| `ipc_files_rename.json`, `ipc_files_rename_exists_error.json`, `ipc_files_rename_params_error.json` | `files.rename` |
| `ipc_stats_layout_get.json`, `ipc_stats_layout_set.json` | `stats.layout.get` / `.set` |
| `ipc_stats_layout_set_error.json`, `ipc_stats_layout_set_interval_error.json` | its errors |
| `ipc_plugins_list.json` | `plugins.list` with `description` |

## App commands (Tauri bridge, not service IPC)

`{"args": object | null, "result": object}` or `{"args", "error": UiError}` (`UiError` as the bridge serialises it:
`{"kind", "message"}`).

| file | command |
|---|---|
| `app_start_service.json`, `app_start_service_running.json`, `app_start_service_error.json` | **superseded** by `docs/contracts/lifecycle/fixtures/app_*.json` (no lane loads these) |
| `app_reveal_log_error.json` | **superseded**, as above |
