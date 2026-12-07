# IPC: `activity.*`

Part of the m80d IPC API; framing, conventions and error codes: [`../IPC.md`](../IPC.md). Types:
`m80_ipc::api::activity` (`host/crates/m80-ipc/src/api/activity.rs`); served by
`host/crates/m80d/src/features/activity/`. Contract: `docs/contracts/gaps1/README.md` "Row 4" (examples:
`docs/contracts/gaps1/fixtures/ipc_activity_*.json`, every kind in `activity_kinds.json`).

One bounded history of things that happened, recorded by the service's features (the keyboard connecting, a
profile sync, a setting changed on the keyboard, a problem set or cleared, a Quick Action run, …). Nothing here
changes anything, and no method clears the history.

| method | params | result |
|---|---|---|
| `activity.recent` | `{"limit"?: uint, "kinds"?: [text]}` | `{"entries": [Entry]}`, newest first |

Notification topic **`activity`** (via `subscribe`): the notification method is also `activity`, its params one
`Entry`, sent when an entry has been added (in memory, before it reaches the disk), in `id` order. **Nothing is sent
on subscribe**: a client reads `activity.recent` first and merges notifications by `id`.

## `activity.recent`

* `limit`: 1–200, default 50. `kinds`: only entries of these kinds (an unknown kind, or an empty list, matches
  nothing). `null` for either is the same as leaving it out; other params are ignored.
* Errors: `-32602` with `data.key` `limit` (not an integer from 1 to 200) or `kinds` (not an array of text);
  `-32602` without `data` when the params are not an object.
* Works with and without a device.

```json
--> {"jsonrpc": "2.0", "id": 1, "method": "activity.recent", "params": {"limit": 2, "kinds": ["link"]}}
<-- {"jsonrpc": "2.0", "id": 1, "result": {"entries": [
      {"id": 60, "t_ms": 1794529000000, "kind": "link", "title": "Keyboard disconnected",
       "detail": "link lost: no frame for 15 s", "data": {"event": "unlinked", "generation": 1}},
      {"id": 53, "t_ms": 1794528614600, "kind": "link", "title": "Keyboard connected",
       "detail": "USB · m80fw 0.1.0",
       "data": {"event": "linked", "generation": 1, "device_id": "a1b2c3d4e5f6", "fw": "m80fw", "fw_ver": "0.1.0"}}]}}
```

## `Entry`

`{"id": uint, "t_ms": uint, "kind": text, "title": text, "detail": text, "data": object | null}`

| field | meaning |
|---|---|
| `id` | strictly increasing, kept across service restarts (with the file; it starts again at 1 if the file is lost) |
| `t_ms` | when it was recorded: the service's wall clock, Unix ms |
| `kind` | one of the kinds below (an open set: show an unknown kind by its `title` and `detail`) |
| `title`, `detail` | English text for people, one line each: `title` 1–64 bytes, `detail` 0–128 bytes (longer text is cut at a character boundary) |
| `data` | the kind's facts as a JSON object (at most 1024 bytes serialised; anything else is stored as null), for clients that word entries themselves |

## Kinds

| kind | recorded when | `title` | `detail` | `data` |
|---|---|---|---|---|
| `link` | a device session starts | `Keyboard connected` | `USB · <fw> <fw_ver>` (`USB` for the `auto` and `serial://` endpoints, else the endpoint) | `{"event": "linked", "generation", "device_id", "fw", "fw_ver"}` |
| `link` | the session ends | `Keyboard disconnected` | the link's last error, else empty | `{"event": "unlinked", "generation"}` |
| `profile_sync` | a sync's COMMIT succeeded | `Profile synced to the keyboard` | the section names uploaded, sorted, joined with `, ` (`name` when only the name changed; empty when sections were only removed) | `{"rev": hex, "sections": [text]}` (the uploaded sections) |
| `profile_sync` | the profile's sync error becomes set: once per error until the next success | `Profile sync failed` | the error's message | `{"code": text}` (`profile.get` `error.code`) |
| `keyboard_setting` | a setting changed on the keyboard was answered: applied, refused, or with no owner (not `busy` or `bad_payload`) | `Theme picked on the keyboard`, `Brightness set on the keyboard`, `Keep awake set on the keyboard` / `Sleep now on the keyboard` / `Keep awake turned off on the keyboard`, else `<key> changed on the keyboard` | applied: the value in words (`paper`, `55%`, `for 1 h`; empty for Sleep now and Keep awake off); refused: `Refused: <reason>`; no owner: `Not applied` | the report ([`settings_device.md`](settings_device.md) `Report`) without `t_ms`: `{"key", "value", "outcome", "reason"}` |
| `transfer` | a queued file transfer ends `done` or `failed` | see [`files.md`](files.md) | | `{"xfer_id", "dir", "remote", "bytes", "state", "error_code"?}` |
| `display` | the screen woke (to `on` from `off` or `ambient`) or the screen protector took over | `Screen woke` / `Screen protector took over` | the `why` value | `{"state", "from", "why"}` |
| `problem` | an `error` or `warning` problem was set (at most once per id per 10 minutes) or cleared ([`service.md`](service.md)) | the problem's title | its detail; `Resolved` when it cleared | `{"event": "set" \| "cleared", "id", "severity", "feature"}` |
| `deck_run` | a Quick Action run ended | the button's label | `ok`, `failed` or `refused` | `{"button", "ms"}` |

The `transfer`, `display` and `deck_run` kinds belong to the files, power and deck features; a service whose feature
does not record its kind yet simply has no such entries. Dim and other display transitions are not recorded.

**Never recorded**: file contents, text typed or sent as keystrokes, clipboard contents, plugin data, credentials,
media titles, artists or artwork, a Quick Action's parameters or output. File names, theme ids, computer names,
setting values and device facts may appear.

## Bounds and storage

At most **200 entries** (the oldest go first) and none older than **30 days** (dropped at start and every hour), in
memory and on disk alike. The history is kept in `<data dir>/activity.json` (`m80_ipc::paths::data_dir()`, e.g.
`~/Library/Application Support/dev.m80.m80d/activity.json` on macOS):

```json
{"v": 1, "next_id": 61, "entries": [Entry, …oldest first]}
```

It is replaced atomically (a temporary file in the same directory, renamed into place) at most once every 2 s while
entries are added, after the hourly bound dropped something, and at shutdown; with the bounds above it stays under
300 KiB. A missing, unreadable or malformed file means an empty history (logged once); it is replaced at the next
write.

`m80ctl activity [--limit N] [--kind KIND]...` prints `activity.recent` (`--json` for the raw result).
