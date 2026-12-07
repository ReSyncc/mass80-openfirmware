# Channel 5 "deck" (device ↔ service)

Part of the Deck contract (`README.md`). Framing and shared rules: `docs/protocol/README.md`. Moves to
`docs/protocol/chan-5-deck.md` at integration. HELLO capability: **`"deck"`**. Golden frames: `fixtures/vectors.py` →
`fixtures/vectors.json`; example payloads `fixtures/*.json` (`fixtures/README.md`).

The layout is **not** sent on this channel: it reaches the keyboard only as the profile section `deck.cbor`
(README "The layout's path to the keyboard"). Channel 5 carries what changes while the layout stays: live button
state, presses, the page shown and acknowledgements. The device never receives what a button does.

| method | name | dir | kind | payload |
|---|---|---|---|---|
| 1 | — | — | — | **retired** (was LAYOUT_SET in the wave-2 draft); never used again. A host REQ of method 1 is answered ERR 1 `"unknown method"` |
| 2 | STATE_SET | host→dev | EVT | `{"button": text, "on"?: bool \| null, "label"?: text \| null, "icon"?: bytes(32) \| null, "hue"?: uint \| null, "badge"?: text \| null, "progress"?: uint \| null}` |
| 3 | INPUT | dev→host | EVT | `{"page": text, "button": text, "ev": "down" \| "up" \| "long" \| "cancel", "t_ms": uint, "press": uint}` |
| 4 | PAGE | both | EVT | `{"page": text}` |
| 5 | ACK | host→dev | EVT | `{"button": text, "press": uint, "ok": bool, "reason"?: text, "running"?: bool}` |

Every message is an EVT: nothing on this channel is answered, retried or deduplicated. A device REQ does not exist;
a host REQ of any method gets ERR 1 `"unknown method"`. Unknown map keys are ignored.

## Methods

**STATE_SET** — a button's live state, set by the service (README "Toggles and live state"). For each key: present
with a value = set that property; present with `null` = back to the layout's value (`on`: off; `badge`, `progress`:
none); absent = unchanged. Keys:

| key | type | device draws |
|---|---|---|
| `on` | bool | toggle tiles only: the on or off look (`design/components/keyboard/tile.md`); ignored for push and folder tiles |
| `label` | text, ≤ 48 bytes | replaces the label (also in toasts); a longer text is cut to 48 bytes at a character boundary |
| `icon` | bytes(32) | replaces the icon with the file `/cache/icons/<hh>/<hex>` (README "Icons"); if that file is missing or invalid, the layout's icon stays |
| `hue` | uint 0–8 | replaces the hue (above 8 is drawn as 0); a theme change recolours it as usual |
| `badge` | text, ≤ 8 bytes | the badge (`design/components/keyboard/badge.md`): its first 3 characters; `""` hides it like `null` |
| `progress` | uint 0–100 | push tiles only: the progress bar, `round(progress / 100 × (g + 16))` px filled; above 100 is drawn as 100 |

A STATE_SET for a button id that the active layout does not have is ignored. Every profile activation clears every
live value (the tiles show the layout as it is); the service sends them again after the activation's ACTIVE (README
"Toggles and live state").

**INPUT** — a touch on a push or toggle tile. `page`: the id of the page shown; `button`: the tile's id; `t_ms`:
device uptime in ms when it happened; `press`: the press id, counted from 1 at boot, +1 for every press, the same in
every event of one press. One press is `down`, then optionally `long` (held 500 ms inside the tile), then exactly one
of `up` (released inside the tile) or `cancel` (left the tile, or the pager started to scroll, before release). Folder
and Back tiles send no INPUT, nor do tiles drawn Unavailable (no computer attached). The **run event** of a press is
its `long`, or its `up` when it had no `long`; the service runs the button's action once, at the run event
(README "Running a press").

**PAGE** — the Deck's current page. Device → host: sent whenever the page shown changes (a folder opened, Back, a
host PAGE applied, an activation that changed it) and once after every activation with a layout (the page then
shown). Host → device: open page `page` (README "Pages and folders": the first page closes every folder; any other
page opens as a folder page over the current one). A host PAGE naming a page the active layout lacks, or the page
already shown, changes nothing. A host PAGE never switches the pager to the Deck and never wakes the display.

**ACK** — the outcome of one press's run, for its tile's flash and toast (README "Feedback on the keyboard").
`press` names the press (from its INPUT). `ok` false: the run failed or was refused; `reason` (optional, 1–48 bytes
of UTF-8, set only with `ok` false) says why, for the toast "<Label> failed: <reason>". `running` true (only with
`ok` true): the run has not ended after 2 s; the final ACK of the same press follows when it ends. Every run event
the service acts on gets exactly one ACK without `running`, preceded by at most one with it (a run event it ignores,
README "Running a press", gets none). The device ignores an ACK whose press it is not
waiting for, `reason` when `ok` is true, and uses at most the first 48 bytes of a longer `reason` (cut back to a
character boundary). *Amended on 2026-11-15 (design hand-off):* the service sends the keyboard's short form of the
failure (README "The keyboard's reasons": `program error`, `not tested here`, …), not the log's `detail`; the payload
is unchanged.

## Limits and rules

* Ids (`page`, `button`): 1–32 bytes matching `[A-Za-z0-9_-]+` (README "Profile section `deck.cbor`"). A message with
  an id outside the rule, an `ev` outside the four values or a missing required key is dropped.
* The service sends STATE_SET, PAGE and ACK only to a device that advertises both `"deck"` and `"profile"`, and only
  after this session's ACTIVE (channel 7) named this computer's `host_id`. The device sends INPUT and PAGE only while a
  session is live and a layout is active.
* Timing (README "Running a press"): `long` 500 ms after `down`; ACK `running` 2 s after the run event; the device
  gives up waiting 5 s after the run event without any ACK of that press ("<Label> failed: no reply").
* `press` is a uint; it restarts at 1 when the device restarts. The service never relies on it beyond matching the
  ACK to its INPUT.

## Errors

| method | ERR | msg | when |
|---|---|---|---|
| any (a host REQ) | 1 | `"unknown method"` | channel 5 has no requests; method 1 (retired LAYOUT_SET) included (`deck_layout_set_retired_err`) |

EVTs that break the rules above are dropped silently on both sides (protocol rule: no reply to an EVT).
