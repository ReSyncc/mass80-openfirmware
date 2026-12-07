# Transfer row

## Purpose

One upload to or download from the keyboard's SD card, with its progress and a Cancel control. Rows stack in the
Transfers panel on Files, in `xfer_id` order (the order they were submitted).

## Anatomy

Grid of three columns, 32, 1fr and 180, gap 12 (`space.3`); min height 60; 1 px top hairline in `color.line` except on
the first row. Positions relative to the row.

| Part | Position and size (px) | Colour | Type |
|---|---|---|---|
| Direction tile | 0, 14, 32, 32 ([Icon tile](icon-tile.md)); `upload` or `download` glyph 16 | queued and running: `color.hue-teal` hue; finished: neutral hue | |
| File name | 44, 4, fills, 20; ellipsis | `color.text` | `type.desktop-body`, `weight.medium` |
| Progress bar | 44, 32, fills, 4: the thin bar ([Storage bar](storage-bar.md)), 24 segments | lit `color.accent`, track `color.track`; idle form lit `color.muted` | |
| Meta line | 44, 40, fills, 16 (finished rows: name at 10, meta at 34, no bar) | `color.muted` | Geist Mono `type.desktop-caption`, `weight.regular` |
| End slot | right column, right-aligned, centred, gap 12 | | |
| Percent | in the end slot, "62%" | `color.text` | Geist Mono `type.desktop-body`, `weight.medium` |
| Queued pill | in the end slot, "Queued" ([Status pill](status-pill.md)) | | |
| Cancel | small secondary button, 28 high ([Button](button.md)) | | |
| Result | 14 px glyph, gap 8, word: "Done", "Failed", "Cancelled" | word `color.text-2`; glyph `color.ok` (check), `color.error` (x), `color.off` (dash) | `type.desktop-body` |

Meta line copy (the middle dot is U+00B7 with a space each side):

| Transfer state | Meta line | End slot |
|---|---|---|
| `queued` | "Upload to /pictures · starts after studio-desk.jpg" | "Queued" pill, Cancel |
| `running` | "Upload to /pictures · 1.5 of 2.4 MB · 1.1 MB/s"; pull: "Download to ~/Downloads · ..." | percent, Cancel |
| `running`, link down | "Waiting for the keyboard to come back"; bar in the idle form | percent, Cancel |
| `running`, all bytes sent | "Checking the file on the keyboard" | percent "100%", Cancel disabled |
| `done` | "Uploaded to /pictures · 2.4 MB · 10:40"; pull: "Downloaded to ~/Downloads · 2 KB · 10:38" | "Done" |
| `failed` | "Upload to /pictures failed: <reason>" | "Failed" |
| `cancelled` | "Upload to /pictures · cancelled at 10:41" | "Cancelled" |

Reasons from `error.code`: 6 "the SD card is full", 4 "no SD card" (or "not found" for a pull), 7 "the file arrived
damaged; try again", 3 "the keyboard was busy", -32006 "the keyboard was unplugged", -32000 "no keyboard connected",
-32004 "could not read the file on this computer", anything else `error.message`.

## Tokens used

`color.line`, `color.text`, `color.text-2`, `color.muted`, `color.off`, `color.track`, `color.accent`, `color.ok`,
`color.error`, `color.hue-teal`, `color.hue-neutral`, `color.hue-neutral-fill`, `color.hue-neutral-edge`,
`type.desktop-body`, `type.desktop-caption`, `weight.regular`, `weight.medium`, `size.desktop-segment-gap`,
`size.desktop-control-s`, `space.1`, `space.2`, `space.3`.

## States

| State | What changes | Tokens |
|---|---|---|
| Queued | bar all track (idle form), pill, Cancel | `color.track` |
| Running | lit segments = round(bytes / total x 24); percent = floor(bytes / total x 100); no percent while `total` is 0 | `color.accent` |
| Restarted (bytes back to 0) | bar and percent drop to the new value; meta unchanged | |
| Done, failed, cancelled | tile turns neutral, bar removed, result in the end slot | per result |
| Hover, focus-visible, pressed | the row itself is not interactive; only Cancel is (its own states) | |
| Disabled Cancel | while committing (a cancel has no effect then) | `color.off` |

## Behaviour

* **Keyboard.** Tab reaches each Cancel in row order. Cancel calls `files.cancel` with the row's `xfer_id`; the row
  shows "Cancelled" only when the `cancelled` notification arrives, not on the click.
* **Updates.** Rows follow the `transfers` notifications; `files.transfers` is read on page open and after a
  reconnect because notifications can be lost. The speed is worked out by the app over the last 2 s and omitted until
  two samples exist.
* **Clear finished** (quiet small button in the panel head) calls `files.clear_finished`; no confirmation.
* **Empty panel**: one 40 px line, "No transfers since the service started.", `color.muted`, `type.desktop-body`.
* **Timing.** Progress repaints at most every 100 ms (the notification rate). The bar never animates between values.
  `prefers-reduced-motion: reduce` changes nothing here.

## Accessibility

* The panel is `role="list"`; each row a `listitem` named "Upload of studio-desk.jpg".
* The bar is `role="progressbar"` with `aria-valuemin` 0, `aria-valuemax` 100, `aria-valuenow` the percent; it is not
  announced on every change. A polite live region announces state changes: "studio-desk.jpg uploaded", "Upload of
  aurora.png failed: the SD card is full".
* Cancel is named "Cancel upload of studio-desk.jpg".
* Status is never colour alone: the result has a word, the queued state a pill.

## Variants by theme switch

| Switch | Effect |
|---|---|
| `bar-style` | segmented (24 segments, gap `size.desktop-segment-gap`) or one solid bar of the exact fraction |
| `tile-style` | the direction tile ([Icon tile](icon-tile.md)) |
| `radius` | tile and button corners; solid bar ends capped at 2 (half the height) |
| `typeface` | file name only; the meta line and percent are mono |

## Do / Don't

* Do keep finished rows until the user clears them, so a failure stays visible.
* Do show the reason for a failure in words.
* Don't remove a row on Cancel before the service confirms it.
* Don't show a percent before the total size is known.

## Reference

`files`, `files-delete` (under the scrim).
