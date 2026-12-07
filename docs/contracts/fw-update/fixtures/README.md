Example payloads and case tables for the `fw-update` contract (`../README.md`, `../ipc.md`) as JSON; every lane's tests
load these files, relative to the repo root. Every file is written by `gen_fixtures.py` (the reference model of the
rules: change the script, never a file by hand), checked with

    .venv/bin/python docs/contracts/fw-update/fixtures/gen_fixtures.py --check

which fails on a stale, missing or unexpected file. `tools/test-all.sh` runs no contract's generator; run it yourself
after a change. A lane that finds the model and the prose disagree stops and reports (contract rule 2). No wire
frames: this contract adds no device message.

Conventions:
* Times (`*_ms`, `t_ms`) are wall-clock Unix ms around `T0` = 1794736800000 (2026-11-15 10:00 UTC); compare them
  loosely (order, not values). Paths are the macOS ones of a user `me` with the app in `/Applications`; a test
  substitutes its own temporary paths.
* **Two worlds.** The IPC files use realistic images (m80fw 0.2.0 / 0.3.0 / 0.4.0, ≈1.1 MB; their `sha256` values stand
  for the real files and are not hashes of anything here). `image_cases.json` uses synthetic images of a few hundred
  bytes, base64-encoded, with their real hashes and manifests. Nothing ties the two but the rules.
* The keyboard is `a1b2c3d4e5f6` (its console's USB serial `A1:B2:C3:D4:E5:F6`), another one `0a1b2c3d4e5f`. Builds:
  0.1.0 `0f1e2d3c4b5a6978-hw`, 0.2.0 `e82efec393f8f089-hw`, 0.3.0 `1a2b3c4d5e6f7a8b-hw`, 0.4.0 `5d6e7f8091a2b3c4-hw`, a
  stray build of 0.3.0 `9f8e7d6c5b4a3928-hw`.
* A `Reason`'s `detail` is informative (the log, "Copy details") and ASCII; tests compare `kind`, `text` and `next`.
* Every `text`, `next`, problem title and detail and `-32010` message is the final wording (the design's, 2026-11-15:
  no contractions, ’ U+2019 for apostrophes, “ ” around a button's name; `../README.md` "The design's answers
  (2026-11-15)"). Compare them as UTF-8 strings.

## Rules (case tables)

| file | what |
|---|---|
| `constants.json` | offsets, sizes, VID:PIDs, the product string, the protocol major, `flash_mode_from`, the test build's marker, `-32010`, `hold_s` maximum, every timeout of README "Timeouts" in ms, the stages, the cancellable stages, the journal stages, the files on disk (`store`) |
| `reason_kinds.json` | `errors`: each `-32010` `data.kind` and its `message`; `kinds`: every `Reason.kind` with `where` (`start`, `result`, `retry`), `outcome`, `code`, `written`, the `text` and `next` templates (`{name}` placeholders) and the placeholder names; `outcomes`: outcome → code → written |
| `image_cases.json` | I1–I8 (README "Image acceptance rules"): `cases` of `{"name", "what", "image_b64" \| "recipe", "manifest" \| "manifest_text", "expected": {"refusals": [kind], "manifest_fields"?, "accepted"?, "details"}}`; a `recipe` is `{"zeros": n}` (a file of n zero bytes, write it to a temporary file) or `{"missing": true}` (a path that does not exist); `manifest_text` is the manifest file's raw text when it is not JSON. The file name is `m80fw.bin` (the manifest `m80fw.bin.json`) |
| `offer_cases.json` | `FwStatus.offer` from the bundled image and the keyboard |
| `check_cases.json` | `fw.check` (README "The keyboard" K1–K4, I9, I11, "The route"): `input` = `source`, `image` (null, or `{version, build, rev_min, rev_max, refusals}` with the image's own I1–I8 refusals), `link` (null or `{fw, fw_ver, build, device_id}`), `ports` (the USB enumeration: `path`, `vid`, `pid`, `serial`, `product`), `records` (`{device_id: {fw_ver, build, revision}}`), `recovery` (the device of a pending recovery or null); `expected` = `verdict`, `route`, `refusals` (kinds, in order), `notes`, `keyboard` (the `Keyboard` object or null) |
| `start_cases.json` | `fw.start`: `params`, `env` (`unavailable`, `busy`, `locked`), `check` (an input as in `check_cases.json`), `confirm_matches.sha256` (whether `confirm.sha256` equals the image's); `expected` = `{"error": {"code", "message"?, "data"}}` or `{"job": {"route", "dry_run"}}` |
| `device_cases.json` | the checks after sync (README K5–K13, I9, I10): the chip's facts, the console's serial, the boot region (vendor or not), the partition table (`"vendor"` = `vendor_partition_table`, or a list), the installed app (`m80fw`, `stock`, `garbage`, `other_project`), the source, the image's range and size; `expected` = `refusals` (in order), `opened` (the port), `read_flash`, `previous_read`, `may_write`, `after` (`not opened`, `hard reset`, `write`) |
| `cancel_cases.json` | `fw.cancel` per stage and `waiting_for`: the error, or the result with `hard_reset`, `hold_released` and what the keyboard does after |
| `startup_cases.json` | what the service does at start with each journal (`journal` names a `journal_*.json`, or `journal_text` is a broken file): the result shown, `recovery`, the problems set, the journal after, and `then` steps at the next link |
| `problem_cases.json` | the `register` call, a full `Problem` example per id (as `status.problems` carries it), the three `fw.unconfirmed` detail templates, and the set / clear events |

## Files on disk (`../ipc.md` §4)

| file | what |
|---|---|
| `manifest_030.json` | the bundled 0.3.0's manifest, as `preflight.sh --manifest` writes it (`../ipc.md` §4's example) |
| `manifest_previous_020.json` | the manifest the service makes for the previous image it read back (`made_by` `"m80d: read back from the keyboard"`) |
| `keyboard_record.json` | `fw/keyboards/<device_id>.json` after the update of `fw_notification_sequence_command_update.json` (its `boot_region_sha256` stands for FU-P2's constant) |
| `journal_preparing.json` … `journal_written.json` | the journal of job 7 (route `command`; `journal_catch.json` route `catch`) at each journal stage, no result |
| `journal_updated.json`, `journal_write_interrupted.json`, `journal_unconfirmed.json`, `journal_rehearsed.json` | with a result: resolved, an unresolved interrupted write, an unresolved `stopped` result (a `recovery` source writes its target again), a rehearsal |

## Service IPC (`../ipc.md` §1)

A method file is `{"params": object | null, "result": object}`; an error file is `{"method", "params", "error":
{"code", "message", "data"}}`.

| file | what |
|---|---|
| `ipc_fw_status_idle_*.json` | no job: `update`, `up_to_date`, `same_version`, `older`, no bundled image, no keyboard, safe mode (not linked, the console on the bus, recorded) |
| `ipc_fw_status_<stage>.json` | `preparing`, `entering`, `catch_unplug`, `catch_plug_in`, `catch_retry_never_appeared`, `catch_retry_sync_failed`, `catch_retry_still_plugged`, `connecting`, `checking`, `writing`, `verifying`, `restarting`, `restarting_replug`, `confirming` |
| `ipc_fw_status_<outcome>_*.json` | `updated`, `rehearsed`, `refused_device_mac`, `refused_boot_region`, `not_flashed_cancelled`, `not_flashed_cancelled_in_flash_mode`, `not_flashed_port_busy`, `not_flashed_timed_out`, `write_interrupted_verify_failed`, `stopped_not_started`, `stopped_other_build`, `stopped_unconfirmed`, `stopped_unconfirmed_no_previous`, and `recovery_at_start` (the service restarted over a `writing` journal) |
| `ipc_fw_subscribe.json` | `subscribe {"topics": ["fw"]}` and the first notification |
| `ipc_fw_check_*.json` | `fw.check` results: `update_command`, `update_catch`, `update_console`, `same_version_file`, `older_file`, `older_previous`, `reinstall_recovery_console`, `refused_same_build`, `refused_bundled_older`, `refused_stock`, `refused_manifest_missing`, `refused_two_consoles`, `refused_unknown_keyboard`, `reinstall_safe_mode_same_build` (safe mode, the keyboard's recorded build is the bundled one: verdict `reinstall`, I11 amended 2026-11-15) (each is a case of `check_cases.json` with the full objects) |
| `ipc_fw_start.json`, `_rehearsal`, `_recovery`, `_previous` | `fw.start` |
| `ipc_fw_cancel.json`, `ipc_fw_retry.json`, `ipc_fw_dismiss.json` | the three job methods |
| `ipc_fw_error_*.json` | `busy`, `locked`, `unavailable`, `refused_same_build`, `refused_confirm_mismatch`, `refused_older`, `refused_image` (three refusals), `not_cancellable`, `bad_state`, `no_job`, `invalid_params` (`-32602`) |

## The job's notifications (`../README.md` "The job"; topic `fw`)

`fw_notification_sequence_<name>.json`: `{"what", "calls": [{"t_ms", "method", "params", "result" | "result_file"}],
"notifications": [{"t_ms", "cause", "progress_only", "params": FwStatus, "problems"?}]}`. `cause` says what produced
the notification (for people); `problems` is the `fw.*` problems set after it, where it changes. A test drives the
service through the same steps (fakes for the ports and the chip, m80-sim for the keyboard) and compares the
notifications whose `progress_only` is false exactly (times loosely); the service may send more progress
notifications than shown (at most one per 100 ms), with `progress.done` never going back within a stage.

| file | what |
|---|---|
| `fw_notification_sequence_command_update.json` | m80fw 0.2.0 linked, the bundled 0.3.0 by command, updated and confirmed, then dismissed |
| `fw_notification_sequence_catch_lost_race.json` | m80fw 0.1.0 linked: the catch, lost once, `fw.retry`, caught, updated |
| `fw_notification_sequence_write_interrupted.json` | the cable pulled while writing (`fw.recovery`), the console back on the bus, the recovery (job 8, route `console`) writes it again |

## App commands (`../ipc.md` §3)

An app-command file is `{"args": object | null, "result": object}` or `{"command", "args", "error": UiError}`.

| file | what |
|---|---|
| `app_fw_status.json`, `app_fw_check.json`, `app_fw_start.json`, `app_fw_cancel.json`, `app_fw_retry.json`, `app_fw_dismiss.json` | each `fw_*` command |
| `app_fw_error_service_down.json`, `app_fw_error_refused.json` | the built `UiError` kinds `service_down` and `rpc` (carrying `-32010`) |
| `app_fw_rpc_forbidden.json` | the generic `rpc` command refusing `fw.start` (`internal`) |
| `app_fw_event.json` | an `m80:fw` event |
| `app_fw_lifecycle_actions.json` | lifecycle's actions with and without a running job (Restart and Stop withheld) |
