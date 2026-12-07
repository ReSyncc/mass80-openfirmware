Example payloads and case tables for the `lifecycle` contract (`../README.md`, `../ipc.md`) as JSON; every lane's tests
load these files, relative to the repo root. Every file is written by `gen_fixtures.py` (the reference model of the
rules: change the script, never a file by hand), checked with

    .venv/bin/python docs/contracts/lifecycle/fixtures/gen_fixtures.py --check

which fails on a stale, missing or unexpected file. Times are wall-clock Unix ms and are compared loosely. Paths are
the macOS ones of a user `me` with the app in `/Applications` unless a file says otherwise; a test substitutes its own
temporary paths for them (the shapes and the rules are what the fixtures fix, not the paths). No wire frames: this
contract adds no device message.

**Wording (2026-11-15).** The design's strings (`../README.md` "Reason kinds", "Problem wording", "Problems and
activity") are in every fixture: the examples of the problems whose reporters were not built yet (`devices.*`,
`time.*`, `files.*`, `profile.*`, `stats.*`) from the design carry, and the reason texts (`reason_cases.json` `texts`,
with the key `wrong_api_older`, and every `reason.text` in `app_*.json` and `event_m80_service.json`), the
`service.log_file` and `link.*` examples and the cleared `problem` activity entry (its own title, the detail
`Resolved`) since wording-host changed the code tested against them (`../README.md`, the amendment of 2026-11-15). The
`fw.*` examples are the fw-update contract's (`../../fw-update/fixtures/problem_cases.json`).

## Service IPC (`../ipc.md` "Service IPC")

A method file is `{"params": object | null, "result": object}`; a notification file is the `params` of one notification.

| file | what |
|---|---|
| `ipc_status.json` | `status` with the new `service` members (`api_major`, `exe`, `started_by`, `log_path`; gaps1's `last_time_sync_ms` beside them) and two `problems` |
| `ipc_status_no_problems.json` | the same with `problems: []` |
| `ipc_status_old_service.json` | `status` of a service built before this contract (no new members); `decoded_defaults` is what a client must assume for each |
| `ipc_problems_notification.json`, `ipc_problems_notification_empty.json` | the `problems` notification: the whole list, sorted |
| `ipc_subscribe_problems.json` | `subscribe {"topics": ["problems"]}` |
| `ipc_service_stop.json` | `service.stop` |

## Problems (`../README.md` "Problems")

| file | what |
|---|---|
| `problems_allocation.json` | `[{"id", "severity", "feature", "lane"}]`: the allocation record of "Problem ids" (who reports what) |
| `problems_examples.json` | `{id: Problem}`: one full example per allocated id, as `status.problems` carries it |
| `problems_order.json` | `{"input": [Problem], "sorted_ids": [id]}`: the order of the list (severity, newest first, id) |
| `problems_bounds.json` | the byte limits and `{"name", "title_in", "detail_in", "title_out", "detail_out"}` cut cases (UTF-8, at a character boundary) |
| `activity_problem_entries.json` | the `problem` activity entries a set and a clear of `link.port_busy` record (gaps1 "Row 4" `Entry` shape) |

## How m80d ends (`../README.md` "How m80d ends")

| file | what |
|---|---|
| `exit_codes.json` | `[{"code", "reason", "when"}]`: `m80d run`'s exit codes |
| `exit_record_config_invalid.json`, `_already_running`, `_socket`, `_panic`, `_stopped` | the exit record `<data dir>/m80d.exit.json` for each reason (`config_invalid` with `file` and `line`) |

## Reading launchd, the login item and the log (`../README.md` "Start at login", "Reading launchd", "The log")

| file | what |
|---|---|
| `launchctl_cases.json` | `list`: `{"name", "stdout", "parsed": {"label", "loaded", "pid", "last_exit"}}` for `launchctl list`; `print_disabled`: `{"name", "stdout", "disabled"}` for `launchctl print-disabled gui/<uid>` (both value forms) |
| `login_item_files.json` | byte-exact plist text for the login item, the session job and `m80d install -- --endpoint …`; the Windows Run value's command line |
| `login_item_health.json` | `{"name", "input", "health", "login_item"}`: the health rule's cases (macOS, Windows, Linux) and the `LoginItem` object reported |
| `launchd_commands.json` | `{name: {"given", "writes"?, "argv": [[…]], "ignore_errors": [bool], "spawn"?, "ipc"?, "result"}}`: the exact `launchctl` / `reg` argument lists `m80d start`, `stop` and `login-item status` run, in order, for a recording runner |
| `log_tail_cases.json` | log tail cases: the file is built from `spec` (`line` is a Python format string with `i` = 0, 1, …, `count` lines, optional `pad_to` with `.`, `newline`, `final_newline`); `expected` gives `count`, `first`, `last`, `truncated` (and `lines` when there are at most five) |

## Why it is not running, states, actions (`../README.md` "Service states", "Why it is not running")

| file | what |
|---|---|
| `reason_cases.json` | the signal tables, the crash signals, the Windows crash codes, the `texts` (every `Reason.text` template), and `{"name", "input", "reason"}` cases of the classification rule |
| `actions.json` | `{"order", "rows": [{"state", "managed", "reason"?, "log", "stopping"?, "actions"}]}`: what the app offers in each state |
| `transitions.json` | the states, the allowed `{"from", "event", "to"}` transitions, the counted and resetting events, the crash-loop window and limit |
| `scenarios.json` | `{name: [{"t_s", "event", "state", "recent", "gave_up"}]}`: event sequences and the state and crash count after each step; every step is a row of `transitions.json` |
| `first_run_cases.json` | `{"name", "input", "commands", "file_after", "writes_file", "notice"}`: the first-run step and the repair at later starts (the `m80d` subcommands run, in order) |

## m80d's control subcommands (`../ipc.md` "m80d's control subcommands")

`{"argv", "exit_code", "stdout_json"}` (argv without the program); `cli_version.json` has `stdout` text instead.

| file | command |
|---|---|
| `cli_version.json` | `m80d --version` |
| `cli_login_item_status_{off,ok,other_program,missing_program,blocked,unsupported,windows}.json` | `m80d login-item status --json` |
| `cli_login_item_{on,off,repair,error}.json` | `m80d login-item on`, `off`, `repair` and a failure |
| `cli_start_{login_item,repaired,session,spawned,already_running,not_answering_error}.json` | `m80d start --json` |
| `cli_stop_{ipc,launchd,signal,not_running}.json` | `m80d stop --json` |
| `cli_diagnose_{running,config_invalid,crashed,already_running}.json` | `m80d diagnose --json --log-lines N` |

## App commands and the event (`../ipc.md` "App commands")

`{"args": object | null, "result": object}` or `{"args", "error": UiError}` (`{"kind", "message"}` as the bridge
serialises it); `event_m80_service.json` is the payload of one `m80:service` event; `app_state_file_*.json` are the
app's own `lifecycle.json`.

| file | command |
|---|---|
| `app_service_state_{checking,starting,running,running_first_run,running_update,running_elsewhere,running_after_crash,not_responding,stopped_by_user,failed_to_start_config,failed_to_start_not_found,crashed_gave_up,restarting,wrong_version_own,wrong_version_elsewhere}.json` | `service_state`: one `ServiceLifecycle` per state and variant |
| `event_m80_service.json` | an `m80:service` event (restarting after a crash) |
| `app_start_service.json`, `app_start_service_failed.json`, `app_stop_service.json`, `app_restart_service.json` | `start_service`, `stop_service`, `restart_service` |
| `app_login_item.json`, `app_set_login_item_{on,off,error}.json`, `app_use_this_copy.json` | `login_item`, `set_login_item`, `use_this_copy` |
| `app_service_log.json` | `service_log {"lines": 20}` |
| `app_reveal_log.json`, `app_reveal_config.json`, `app_reveal_error.json` | `reveal {"what"}` |
| `app_ack_notice.json`, `app_dismiss_incident.json` | `ack_notice`, `dismiss_incident` |
| `app_service_details.json` | `service_details`: the "Copy details" text for the crashed state |
| `app_state_file_first_run.json`, `app_state_file_acknowledged.json` | the app's state file after the first run, and after the notice and an incident were acknowledged |
