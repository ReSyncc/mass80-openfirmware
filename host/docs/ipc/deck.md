# IPC: `deck.*`

Part of the m80d IPC API; framing, conventions and error codes: [`../IPC.md`](../IPC.md). Types:
`m80_ipc::api::deck` (`host/crates/m80-ipc/src/api/deck.rs`); served by
`host/crates/m80d/src/features/deck/`. Contract: `docs/contracts/deck/ipc.md` (normative), behaviour
`docs/contracts/deck/README.md`, device channel `docs/contracts/deck/channel.md`, examples
`docs/contracts/deck/fixtures/ipc_deck_*.json`.

Quick Actions: buttons on the keyboard's screen that run actions configured on this computer. The
configuration lives in the service (`<config dir>/deck/`); the keyboard gets only what it draws, as
this computer's profile section `deck.cbor` with its icons, through the profile sync. No method waits
for the keyboard. Byte strings are lowercase hex (`sha256` 64 digits); times are the service's wall
clock, Unix ms.

| method | params | result |
|---|---|---|
| `deck.get` | — | `{"pages": [PageCfg], "rev": uint, "delivery": Delivery}` |
| `deck.set` | `{"pages": [PageCfg]}` | `{"rev": uint, "pages": [PageCfg]}` |
| `deck.actions` | — | `{"types": [ActionType]}` (built-ins, then plugin types by id) |
| `deck.icons.search` | `{"q": text, "limit"?: 1–200 (48)}` | `{"icons": [IconInfo], "total": uint, "matches": uint}` |
| `deck.icons.preview` | `{"src": IconSrc, "size": 8–152}` | `{"png_base64": text, "tint": bool}` |
| `deck.test` | `{"action": Action, "button"?: text}` | `{"ok", "result", "detail", "ms", "log"}` |
| `deck.log` | `{"limit"?: 1–500 (200)}` | `{"entries": [LogEntry]}` (newest first) |
| `deck.log_clear` | — | `{}` |

| topic | notification method | params (exactly one member) |
|---|---|---|
| `deck` | `deck` | `{"rev"}` (configuration changed), `{"delivery"}`, `{"result": LogEntry}` (a run ended or was refused), `{"state": {"button", "state"}}`, `{"input": {"page", "button", "ev", "press"}}`, `{"log_cleared": true}`; on subscribe `{"rev"}` then `{"delivery"}` |

## Types

As `docs/contracts/deck/ipc.md` "Types": `PageCfg {id, name, cols, rows, buttons}`, `ButtonCfg {id, x,
y, w, h, label, hue, bg, fg, kind, target, action, icon_src, icon_fill, icon, imported, state}` (`icon`,
`imported`, `state` read-only; `"imported": false` in `deck.set` confirms an imported button), `Action
{type, params}`, `IconSrc` (`lib:<id>`, `img:<sha256>`, or in `deck.set` / `deck.icons.preview` an
absolute path of a PNG, JPEG or SVG), `ButtonState {on?, label?, hue?, badge?, progress?}`, `Delivery
{state: delivered | sending | waiting | unsupported | failed, message}`, `LogEntry {t_ms, button,
label, page, action, source: press | long | test, ok, result: ok | failed | refused, detail, ms}`.

**Delivery** is computed from the profile feature (`profile.get`) and the link, in this order:
`unsupported` while the linked keyboard lacks `deck` or `profile`; `delivered` when the profile is
synced and its `deck` section's hash equals this configuration's section (both absent counts as
equal); `failed` with the profile's sync error message; `sending` while linked; `waiting` otherwise.

## Methods

**`deck.get`** never fails; before the first `deck.set` one empty 4 × 4 page `main`, rev 0.

**`deck.set`** checks every rule of the contract's table first and reports the first problem
(`-32602`, `data.key` such as `pages[0].buttons[2].hue`, `data.reason` where listed: `overlap`,
`back`, `empty`, `folder`, `unknown_icon`, `missing`, `absolute`, `unreadable`, `not_image`,
`image_only`, `keys`); nothing changes then. Built-in actions' params take only their schema's members.
An action that is new or differs from the stored action of the same button id must also name an
existing `program`, `cwd` or `open` path here (`missing`); an unchanged one is not checked again.
Then images given by path are imported (stored as PNG under their SHA-256, `img:<sha>`), icons are
rendered (cached by source, size and format), the configuration is written, `rev` + 1 if anything
changed, live state of buttons that are gone or no longer toggles is dropped, and the profile sync is
told when the section's bytes changed. `-32004` when a file cannot be written.

**`deck.test`** runs the action once as a press would, never refused because the computer is
locked, no ACK; answers when the run ends, at most after 10 s (then `ok`, `detail` `"still running"`,
`ms` null; logged when it ends). With `button` (a stored button whose `action` equals `action`) its
`imported` mark is cleared, whatever the outcome. Refused (`result` `refused`) when the type is not
available, and — this implementation — when a run of that `button` has not ended (`still running`), so
a plugin type is never run twice at once for one button. `log`: the last 4096 bytes of a command's
output.

**`deck.icons.search`** / **`deck.icons.preview`**: the embedded Lucide library
(`host/assets/icons/library.json`). Errors: `limit` / `size` out of range (`data.key`); `src` as
`icon_src` in `deck.set` (`"src"`, same reasons). A preview needs `m80-image`'s rasteriser and PNG
encoder: while that crate is a stub the service answers `-32603`.

**`deck.log`** keeps the last 500 runs and refusals across restarts (`log.jsonl`); **`deck.log_clear`**
removes them (memory and disk) and notifies `{"log_cleared": true}` (`-32004` when the file cannot be
removed; the in-memory log is cleared anyway).

## Presses (channel 5)

The keyboard sends only a page and a button id. A press acts only after the session's ACTIVE named
this computer; the button is looked up in the stored configuration. Refusals, in order: `not
configured`, a folder (ignored), `no action`, `not tested on this computer` (imported), `computer
locked`, `still running`, `action not available`; the ACK carries the keyboard's short reason (`not
tested here`, `not available`, `program error` for `exit code <n>`, ...), the log the full detail.
A run still going after 2 s is acknowledged `running`; at its end the STATE_SET it caused (a toggle
flip), then the final ACK, then the log entry and the `result` notification. Each run that ends or is
refused is also an activity entry of kind `deck_run` (`title` the label, `detail` the result, `data`
`{"button", "ms"}`). Commands run as a program with an argument vector, never through a shell. A
plugin type's `on_input` gets every INPUT of its buttons except those of an imported button and those
while the computer is locked (so a type acting on `down` cannot get around those refusals).

## Configuration

```toml
[deck]
executor = "system"     # or "record": run nothing, append one JSON line per call to record_file
record_file = "/abs/path/record.jsonl"   # required with "record"; "<record_file>.locked" = locked
```

## CLI

`m80ctl deck get | set FILE.json | actions | icons Q [--limit N] | preview SRC SIZE OUT.png |
test ACTION.json [--button ID] | log [--limit N] | log-clear` (`--json` prints the results as they
are).
