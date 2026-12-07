# Computers

## Purpose

Manages this computer's profile on the keyboard: its name, whether it is in sync, export and import, the profiles of
other computers the keyboard keeps, and, per setting, whether this computer uses the shared value or its own.

## Layout

Reference window 1200 x 760; window coordinates.

| Region | x | y | w | h | When the window is resized |
|---|---|---|---|---|---|
| Page header | 268 | 24 | 900 | 56 | full content width; no right-hand controls |
| Left column | 268 | 104 | 442 | 632 | half the width |
| This computer panel | 268 | 104 | 442 | 347 | height from content |
| On the keyboard panel | 268 | 467 | 442 | 242 | height from content; one 56 px list row per profile |
| Right column | 726 | 104 | 442 | 632 | half the width |
| What is shared panel | 726 | 104 | 442 | 474 | height from content; the table spans the panel edge to edge (five rows of 52) |
| Toast (example) | 483 | 692 | 470 | 44 | centred on the content area, 24 above the bottom |

* Grid: two equal columns, gap 16, top-aligned. Below a 1040 px window: one column, This computer, On the keyboard,
  What is shared.
* From 1040 to 1199 the shared table puts each scope control under its setting name when both do not fit.

## Components used

[Page header](../../components/desktop/page-header.md), [Panel](../../components/desktop/panel.md),
[Field](../../components/desktop/field.md) (inline edit), [List and table](../../components/desktop/list-and-table.md)
(compact setting rows, list rows, the Computers table), [Status pill](../../components/desktop/status-pill.md),
[Button](../../components/desktop/button.md), [Segmented control](../../components/desktop/segmented-control.md),
[Icon tile](../../components/desktop/icon-tile.md), [Banner](../../components/desktop/banner.md) (inline note),
[Dialog](../../components/desktop/dialog.md), [Toast](../../components/desktop/toast.md).

## Data and actions

| Shown or done | Service method or notification | Notes |
|---|---|---|
| "Connected now" pill | `status` `link.state`; topic `link` | "Connected now" (ok dot) while linked; "Not connected" (off dot) otherwise |
| Name (inline edit) | `profile.get` `name`; `profile.rename` `{"name"}` | saved on Enter or when the field loses focus; Escape restores |
| Sync | `profile.get` `synced`, `syncing`; topic `profile` | pill per "Sync states" below |
| Last synced | `profile.get` `last_sync_ms` | local time: "Today, 10:12", "Yesterday, 18:40", else "12 Nov, 18:40"; null (never confirmed): "Never" |
| Profile ID | `profile.get` `host_id` | first 12 hex digits in groups of 4 ("3c9a 51f0 7b2e"); the full id is the tooltip; Geist Mono |
| Export profile | native save dialog (default name "<Computer name>.m80profile"), then `profile.export` `{"path"}` | toast "Exported the <name> profile to <folder>" with "Show in Finder" |
| Import profile | native file chooser, then the confirmation "Replace the <name> profile?", then `profile.import` `{"path", "replace": true}` | replacing deletes the current Quick Actions and settings, so it is confirmed (danger "Replace") |
| On the keyboard: rows | `profile.get` `device_profiles` (`host_id`, `name`, `last_used`, `bytes`) | this computer first with "In use" when it is the active profile; then by `last_used`, newest first |
| Forget | `profile.forget_on_device` `{"host_id"}` after the confirmation "Forget “<computer>”?" | confirm "Forget" (danger); not offered on this computer's own row |
| Theme: All computers / This computer | `theme.get` `active.scope`; `theme.set` `{"scope"}` | switches which slot is in effect at once, for the theme and the wallpapers together; the "this computer" slot starts as a copy of the shared one |
| Wallpaper: "Same as the theme" | none (the imaging contract: wallpapers follow the theme's scope) | plain text in `color.muted`, not a control |
| Display & Sleep: All computers / This computer | `power.get` `scope`; `power.set_policy` `{"policy": {}, "scope"}` | same; covers brightness, the sleep settings and screen protection (one power policy); the setting name's tooltip: "Brightness, sleep and screen protection" |
| Quick Actions | none | "Always per computer" with a 14 px lock glyph |
| Plugins | none | "Turned on per computer" with a 14 px lock glyph (the package is installed on the keyboard for every computer) |

Sync states (status pill in the Sync row):

| Condition | Pill |
|---|---|
| `synced` true and the keyboard shows this profile (`active_on_device.host_id` is ours) | "In sync", `color.ok` dot |
| a sync is running (`syncing` true) | "Syncing…", no dot |
| `synced` false and linked | "Not in sync", `color.warn` dot, with the tooltip "The keyboard has an older copy. It updates by itself." |
| not linked | "Updates when connected", `color.off` dot |

## States

| State | What shows |
|---|---|
| Loading | panels drawn with labels; "Loading…" after 300 ms in each panel |
| Renaming | field hint "Saving…"; then the hint returns to "The keyboard shows this name in its header." |
| Rename failed | field rim `color.error`, message under it "Could not rename: <reason>"; the old name stays on the keyboard |
| Name validation | empty: "Give this computer a name."; too long: "Use a shorter name." |
| Switching a scope | the row's segmented control is disabled until the call returns; failure: toast "Could not change <setting>: <reason>" and the control returns |
| Exported, imported | toasts "Exported the <name> profile to <folder>", "Imported the profile from “<file>”" |
| Forgotten | toast "Forgot <computer>"; the row leaves |
| Only this computer on the keyboard | the list has one row; the description stays |
| No keyboard | name, export, import and the scope table work; On the keyboard shows the last list with the caption "As the keyboard reported it last." and Forget disabled (tooltip "Connect the keyboard to forget a profile.") |
| Service not running | the body is the service body of its state ([App states](states.md)) |
| Safe mode | as no keyboard |

## Further states not rendered in the reference

* **Name with characters the keyboard cannot draw.** The keyboard's header label covers ASCII only; until a decision
  exists ([Type](../../foundations/type.md), open points) the hint adds "The keyboard shows it as “BERENICE'S MAC”."
  when the name holds other characters.
* **Import of a file that is not a profile.** Toast (error) "“<file>” is not a MASS80 profile."
* **A computer that comes back** after Forget: its row returns when it connects again (the description says so).

## Copy

"Computers"; "Each computer keeps its own Quick Actions and plugins. Choose what else they share."; "This computer";
"Connected now"; "Name"; "The keyboard shows this name in its header."; "Sync"; "In sync"; "Syncing…"; "Not in
sync"; "Updates when connected"; "Last synced"; "Today, 10:12"; "Profile ID"; "Export profile"; "Import profile";
"On the keyboard"; "The keyboard keeps one profile per computer. A forgotten one comes back when that computer
connects."; "This computer · used now · 1.4 MB"; "Last used yesterday, 18:40 · 2.1 MB"; "In use"; "Forget"; "What
is shared"; "A shared setting has one value on every computer. Choose This computer to give Studio Mac its own.";
"SETTING", "APPLIES TO"; "Theme", "Wallpaper", "Display & Sleep", "Quick Actions", "Plugins"; "All computers",
"This computer"; "Same as the theme"; "Brightness, sleep and screen protection"; "Never"; "Always per computer"; "Turned on per computer"; "Each computer makes these choices for itself. Choosing This computer starts
from the shared value."; "Exported the Studio Mac profile to Downloads"; "Show in Finder"; "Forget “Work Laptop”?";
"Replace the Studio Mac profile?"; "Replace".

## Open points

* `profile.import` has `replace: bool`, but the contract does not say what `false` does; the spec always replaces,
  with a confirmation.
* The table switches scope with each feature's own method (`theme.set`, `power.set_policy`); wallpapers follow the
  theme's scope and brightness is a key of the power policy, so two scope controls cover every shared setting.
* The reference draws Forget as a secondary button; it stays secondary (the confirm in the dialog is the danger one).
