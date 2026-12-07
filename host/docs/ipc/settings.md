# IPC: `settings.get` / `settings.set`

Part of the m80d IPC API; framing, conventions and error codes: [`../IPC.md`](../IPC.md). Types: `m80_ipc::api::settings` (`host/crates/m80-ipc/src/api/settings.rs`); served by `host/crates/m80d/src/features/settings/`.

| method | params | result |
|---|---|---|
| `settings.get` | `{key}` | `{key, value}` |
| `settings.set` | `{key, value}` | `{}` |

## `settings.get`

Params `{"key": string}`. Result `{"key": string, "value": any}`. Device settings known so far
(firmware-defined; the simulator implements these): `brightness` (int 0–100), `sleep_timeout_s`
(int), `theme` (string), `wallpaper` (string, device path).

Errors: `-32602` (missing key), `-32000`, `-32001` (`device_code` 4 = unknown setting), `-32002`.

## `settings.set`

Params `{"key": string, "value": any}`. Result `{}`.

Errors: as `settings.get`; invalid values give `-32001` with `device_code` 2.

**JSON ⇄ CBOR mapping** (values travel to the device as CBOR):

| JSON → device | device → JSON |
|---|---|
| `null`, booleans, strings, arrays, objects map 1:1 (object keys become text keys) | same |
| integral numbers → CBOR integers; other numbers → floats | integers → numbers (exact up to 2^53 in JavaScript); floats → numbers (NaN/±∞ → `null`) |
| `{"$bytes": "<hex>"}` (an object with exactly this key) → byte string | byte strings → `{"$bytes": "<hex>"}` |
| | tags → their content; `undefined` → `null`; other simple values → `{"$simple": n}`; non-text map keys → their JSON text |
