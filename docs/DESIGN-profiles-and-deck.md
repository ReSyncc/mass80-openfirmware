# Planned: multi-computer profiles and the Deck screen

Status: designed, not implemented. Both are additive to protocol v1 (new optional HELLO key, new channel),
so nothing in the current firmware/service work has to change.

The contracts refine this design and win where they differ (`docs/contracts/profiles/`, `docs/contracts/deck/`).
Notably: the device activates the HELLO'd computer's cached profile at every handshake and the service compares
revisions afterwards with STATE, so HELLO `profile_rev` is not used; the sync ends with COMMIT (there is no
`profile.APPLY`); plugins are installed once on the keyboard and turned on and set up per computer; scope belongs
to each feature's own method. Deck: there is no LAYOUT_SET; the layout is the profile section `deck` with its icons
as section assets, and channel 5 carries state, presses, the page and acknowledgements (`docs/contracts/deck/`).

## 1. Multi-computer profiles (KVM switching)

**Goal:** when the keyboard moves between computers (typically losing power), the screen comes back in the
context of whichever computer it is now attached to.

* Each `m80d` install has a stable random **`host_id`** (16 bytes, generated on first run, stored in its
  config) and a user-editable display name. `control.HELLO` gains optional `"host_id": bytes(16)` and
  `"profile_rev": bytes(8)` (hash of that computer's device-facing configuration).
* **The computer is the source of truth.** Everything host-specific (Deck layout, enabled plugins and their
  settings, wallpaper/theme choice if the user makes it per-computer) is configured in that computer's UI
  and stored by that computer's service.
* The device keeps a **per-host cache** on the SD card: `/hosts/<host_id>/profile.cbor` + assets. On HELLO:
  1. device looks up `host_id`; if the cached `profile_rev` matches, it switches to that profile immediately;
  2. otherwise it replies `"profile_rev"` = what it has (or none) and the host pushes the difference
     (files channel for assets, then a `profile.APPLY`).
  Result: after a KVM switch the right context appears as soon as the handshake completes, without
  re-transferring anything unless the configuration changed while the keyboard was away.
* Before any host has said HELLO (or with no service running) the device shows a **neutral profile**: home
  screen, clock from the RTC if valid, no host-dependent screens. Optionally it shows the last-used profile
  greyed out; a setting decides.
* Device-wide settings (brightness, global theme) default to **global**; each can be flipped to per-computer.
* Unknown `host_id` → a new profile is created from defaults; the UI on that computer can import a profile
  exported from another computer.

Tests: simulator and emulator scenarios that alternate two `host_id`s across simulated power cycles and
assert the right profile is active, that a matching `profile_rev` causes zero file transfer, and that a
changed one transfers only what changed.

## 2. Deck screen (Stream Deck-style buttons)

**Goal:** one of the swipeable screens is a grid of user-configured buttons with icons that trigger actions
on the connected computer; the layout follows the active computer profile.

* **The device never knows what a button does.** It renders buttons and reports presses; the action
  (run a script, launch an app, send a hotkey, open a URL, call a plugin) is defined and executed only on
  the computer, from that user's own configuration. A compromised or buggy device can at worst press
  buttons the user already configured — it cannot make a computer run arbitrary commands.
* New channel **5 "deck"**:

  | method | dir | payload |
  |---|---|---|
  | LAYOUT_SET | host→dev REQ | `{"rev", "pages": [{"id", "name", "cols", "rows", "buttons": [{"id", "x", "y", "w"?, "h"?, "label"?, "icon"?: sha256, "bg"?, "fg"?, "kind": "push"\|"toggle"\|"folder", "target"?: page id}]}]}` |
  | STATE_SET | host→dev EVT | `{"button", "on"?: bool, "label"?, "icon"?, "badge"?, "progress"?}` — live updates (toggle state, a plugin changing its title) |
  | INPUT | dev→host EVT | `{"page", "button", "ev": "down"\|"up"\|"long"\|"cancel", "t_ms"}` |
  | PAGE | both EVT | `{"page"}` — current page changed (folder navigation, or host-driven) |

* **Icons** are content-addressed: the host converts whatever the user picked (PNG/SVG/library icon) to the
  device's native image format at the button's pixel size and uploads it once to `/cache/icons/<sha256>` via
  the files channel; layouts refer to hashes. Shared across profiles, garbage-collected when unreferenced.
* **Default icon library** ships with the desktop app (an open-licensed set; licence to be chosen and
  recorded), searchable in the UI; users can add their own images.
* **Actions (host side)** are a small built-in set — run command/script, open app/file/URL, keystroke/hotkey,
  media keys, text snippet, switch Deck page, multi-action — plus **plugin-provided actions**: a plugin's
  computer half registers action types and can drive button state through STATE_SET. Scripts run with the
  user's own privileges, only from that user's configuration, with a visible log in the UI.
* Feedback: pressed/long-press animation is local to the device (instant); an optional `"ack"` from the host
  flashes success/failure.
* Grid default 4x4 on the 480x480 panel (≈104 px buttons), configurable per page; folders give depth.

Tests: layout round-trip and rendering goldens in the emulator; touch → INPUT events (down/up/long/cancel on
drag-off); host-side action dispatch against the simulator with a fake executor; profile switch swaps the
Deck layout; icon cache hit/miss/GC.
