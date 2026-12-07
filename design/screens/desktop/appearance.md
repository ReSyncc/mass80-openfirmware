# Appearance

## Purpose

Picks the keyboard's theme and wallpaper, and sets up this computer's Home screen: the stats strips, the media widget
and the sound controls, with a live preview of the keyboard screen. The clock's 12 or 24 hour choice sits with them
but is the keyboard's own, the same with every computer. The desktop app wears the same theme, so applying one
re-colours this window too. User themes open the [theme editor](theme-editor.md).

## Layout

Reference window 1200 x 760; window coordinates with the body scrolled to the top (`appearance`). The page is taller
than the body: the body scrolls under the page header ([App shell](../../components/desktop/app-shell.md)), and the
Preview panel stays where it is.

| Region | x | y | w | h | When the window is resized |
|---|---|---|---|---|---|
| Page header | 268 | 24 | 900 | 56 | full content width; stays in place while the body scrolls |
| Scope pill | 1009 | 24 | 159 | 32 | right edge of the header; width follows the label ("Studio Mac only" 173) |
| Body (scroll container) | 268 | 104 | 900 | 632 | content clipped at the body's edges; content height 1568 in Graphite, so it scrolls by up to 936 |
| Left column | 268 | 104 | 572 | 1544 | `1fr`; panels 16 apart, then 24 under the last panel |
| Theme panel | 268 | 104 | 572 | 402 | height from content |
| Theme cards | 290, 425, 561, 697 | 170, 334 | 123.5 | 152 | four columns while the panel's inner width is 530 or more, three from 394, two below; gap 12 |
| Wallpaper panel | 268 | 522 | 572 | 178 | height from content; thumbnails 64 wrap into rows when the inner width is under 520; the caption wraps to two lines in Alexandria (194) |
| Wallpaper thumbnails, Add image tile | 289 to 745, every 76 | 591 | 64 | 64 | seven columns at the reference width |
| Add image menu (`appearance-add`) | 529 | 200 | 280 | 387 | right edge on the Add image tile's right edge (809); opens above the tile, 4 above it, when there is no room below |
| Home screen panel | 268 | 716 | 572 | 368 | height from content (384 in Alexandria, where the Media on Home caption wraps) |
| Media panel | 268 | 1100 | 572 | 245 | height from content |
| Sound panel | 268 | 1361 | 572 | 287 | height from content (303 in Alexandria) |
| Preview panel | 856 | 104 | 312 | 632 | right column, fixed 312; sticky at the body's top edge, as tall as the visible body (window height - 128), so it never moves while the left column scrolls |
| Preview tabs | 877 | 165 | 270 | 32 | panel width; tabs use 12 px side padding (not 16) so all three fit in the 270 column, Alexandria included |
| Device preview | 877 | 213 | 270 | 270 | fixed 270 |

Inside the Home screen panel (inner width 530, from x 289):

| Part | x | y | w | h | Notes |
|---|---|---|---|---|---|
| Head: title, fixed pill "Studio Mac only" | 289; pill 668 | 737 | 530; pill 151 | 32 | the pill is the [scope control](../../components/desktop/scope-control.md)'s fixed pill, in the panel head |
| Clock row | 289 | 785 | 530 | 68 | setting row with a caption, "Kept on the keyboard, the same with every computer." (two lines, 254 wide); at the right the plain [status pill](../../components/desktop/status-pill.md) "This keyboard" (96 x 24 at 559), 8, then the segmented control 156 x 32 at 663 ("24-hour", "12-hour", sized by the labels) |
| Media on Home row | 289 | 853 | 530 | 53 | setting row with a caption; switch 36 x 20 at the right |
| Stats strips section | 289 | 906 | 530 | 157 | 1 px top hairline, 12 padding; label "Stats strips" (`type.desktop-body`, `weight.medium`, `color.text`) |
| Strip rows | 289 | 951, 991 | 530 | 32 | 8 apart; three selects, then Move up, Move down, Remove at the right edge (727, 92 x 28) |
| Strip selects | 289, 413, 519 (in the reference) | per row | as wide as the widest value in that column (116, 98.5, 155) | 32 | columns line up across rows; 8 apart |
| Add strip row | 289 | 1035 | 530 | 28 | small secondary "Add strip" (`plus` glyph, 107 wide), then 12 px, the note in `type.desktop-caption`, `color.muted` |

The Clock row is the one row of the panel that is not this computer's: 12 or 24 hour time is kept on the keyboard,
the same with every computer ([Scope](../../patterns/scope.md)). Its own pill, in the row's end slot before the
control, says so beside the head's "Studio Mac only"; a status pill (24 high, filled) rather than a second fixed scope
pill, so it reads as a label next to the control and not as a second control.

Inside the Media panel: head at y 1121 (fixed pill at 668); capability line at 1169 (status pill, 12 px, the sentence in
`color.text-2`, its 20 px line 2 px below the pill top); a 1 px hairline at 1209 with 16 above and below; now-playing
row 1226 to 1268: 42 px cover at 289, title and artist at 343 (title `type.desktop-body` `weight.medium`
`color.text`, artist `type.desktop-caption` `color.muted`), three 32 px secondary icon buttons at 707, 747, 787;
caption at 1276 (8 below the row); the privacy note at 1308 (16 below the caption; 16 px `shield` glyph,
`type.desktop-caption`, `color.text-2`).

Inside the Sound panel: head at y 1382; description at 1422 ([Panel](../../components/desktop/panel.md) description,
`type.desktop-body`, `color.muted`); setting rows at 1458 (52), 1510 (69: the caption wraps to two lines) and 1579
(48); the capability value at the right of the last row: 16 px glyphs 8 apart, then the words, all `color.text-2`.

Scrolled references:

| Page | Body scrolled by | What shows |
|---|---|---|
| `appearance` | 0 | Theme and Wallpaper; the Home screen panel's top edge (border and padding, no text) at the bottom |
| `appearance-home` | 612 | Home screen (from y 104) and Media whole (Media ends at 733); Sound starts under the body's bottom edge |
| `appearance-sound` | 931 | the last row of Home screen (Add strip and the note, at y 104), then Media and Sound whole (Sound ends at 717) |
| `appearance-add` | 0 | as `appearance`, with the Add image menu open |

* Home screen, Media and Sound together (368 + 245 + 287 + 32 = 932) are taller than the 632 px body, so no single
  scroll position shows all three; `appearance-home` and `appearance-sound` together show every row.
* Grid: `1fr` and 312, gap 16, top-aligned. Below a 1040 px window: one column, Theme, Wallpaper, Home screen, Media,
  Sound, then Preview at full width with the 270 preview left-aligned (not sticky).
* The Preview panel's note (`about` glyph) sits at the panel bottom (it is pushed down when the panel is taller than
  its content).
* The Home tab follows the keyboard's own layout rules: media playing with Media on Home: the artwork, the media
  widget and the first strip; Media on Home off or nothing playing: the wallpaper, the compact clock and up to three
  strips; no strips and no media: the large clock over the wallpaper; with Show sound controls on Home, the speaker at
  the top right in every case.
* Strip rows: when a row's three values do not fit beside the buttons (long names in Alexandria, or narrower windows),
  the columns share the width equally and a name is cut with an ellipsis; its full name is the select's tooltip.

## Components used

[Page header](../../components/desktop/page-header.md), [Scope control](../../components/desktop/scope-control.md) (and
its fixed pill in the Home screen, Media and Sound panel heads), [Panel](../../components/desktop/panel.md),
[Theme card](../../components/desktop/theme-card.md) (with wallpaper thumbnails), [Menu](../../components/desktop/menu.md)
(Add image), [Field](../../components/desktop/field.md) (select), [Segmented control](../../components/desktop/segmented-control.md),
[Switch](../../components/desktop/switch.md), [Tabs](../../components/desktop/tabs.md),
[Device preview](../../components/desktop/device-preview.md),
[List and table](../../components/desktop/list-and-table.md) (setting rows, compact setting rows),
[Status pill](../../components/desktop/status-pill.md) (save pill, media capability, "This keyboard"),
[Button](../../components/desktop/button.md) (quiet small, small secondary, secondary and quiet icon-only),
[Icon tile](../../components/desktop/icon-tile.md) (cover placeholder), [Banner](../../components/desktop/banner.md)
(inline note), [Tooltip](../../components/desktop/tooltip.md), [Dialog](../../components/desktop/dialog.md),
[Toast](../../components/desktop/toast.md).

## Data and actions

| Shown or done | Service method or notification | Notes |
|---|---|---|
| Theme cards (name, scheme, own colours) | `theme.list`; topic `theme` `{"themes"}` | each card is drawn from its `ThemeInfo.theme`; `theme` null: "Needs fixing" |
| Theme in effect (ring and check) | `theme.get` `active`; topic `theme` `{"active"}` | the app applies `active.theme` as CSS variables at the same moment |
| Apply a theme | `theme.set` `{"id"}`, plus `"scope": "this_computer"` in the "<Computer> only" view for the first edit; `{"id", "slot": "global"}` in the "All computers" view while this computer uses its own theme | `slot` only when `theme.get` reported `slots`; see [Scope](../../patterns/scope.md) |
| Edit (user theme) | none | opens the theme editor on that theme |
| New theme | none | opens the theme editor on a copy of the theme in effect, named "New theme" |
| Import theme (quiet small, `download` glyph) | native file chooser (JSON), then `theme.import` `{"path"}` | outcomes below |
| Replace on import | `theme.import` `{"path", "replace": true}` | only after the confirmation "Replace “<theme>”?" |
| Wallpaper thumbnails, current | `imaging.get` (`Wallpapers`: `wallpapers` in rotation order, `rotate_s`, `default`, `scope`, `slot`); topic `imaging` | each thumbnail is `imaging.image {"id", "size": 128}` (64 px at 2x); the first is current while rotation is off; `missing` true: the thumbnail shows the Processing fill with "Missing" as its tooltip |
| Wallpaper in the "All computers" view while this computer uses its own | `imaging.get {"slot": "global"}`; edits with `"slot": "global"` | `slot` only when the service reported `slot`; wallpapers follow the theme's scope (imaging contract I4) |
| Use as wallpaper, Move left, Move right | `imaging.set {"wallpapers"}` (the reordered list) | thumbnail menu |
| Remove | `imaging.remove {"id"}` | a picture no slot lists any more is deleted by the service |
| Rotate select | `imaging.set {"rotate_s"}`: 0, 600, 3600, 86400 | |
| Add image | opens the Add image menu | the menu lists `Wallpapers.starters` |
| Choose a picture… | native file chooser (PNG and JPEG), then `imaging.inspect {"path"}` for the crop dialog, then `imaging.add {"path", "crop"}` | the dialog's preview is `imaging.inspect` `preview` |
| A starter (Contour, Phase, Orbit, Tide, Fold, Lanes) | `imaging.add {"starter": <id>}` | appended to the list; a starter already listed is disabled with "Added" |
| First edit in the "<Computer> only" view while this computer uses the shared wallpapers | `imaging.add`, `remove` or `set` with `"scope": "this_computer"` | switches theme and wallpaper together, as the theme's first edit does |
| Home screen: Media on Home, strips | `home.get` (`Home`: `media`, `widgets`, `stat_keys`); topic `home` | per computer, no scope; the panel updates on `home` notifications without a reload |
| Clock segmented control | `settings.get {"key": "clock.h12"}`; `settings.set {"key": "clock.h12", "value"}`; a change made on the keyboard arrives as the `settings_device` notification (`key` `clock.h12`, `value`) | the keyboard's own setting (clock contract K2 and N1), the same with every computer: no scope and not part of `home.get`. "24-hour" false, "12-hour" true; saves at once; the notification moves the selection in place, without a reload |
| Pill "This keyboard" (Clock row) | none | a plain [status pill](../../components/desktop/status-pill.md) before the segmented control; tooltip "Kept on the keyboard, the same with every computer." |
| Media on Home switch | `home.set {"media"}` | off also stops media being read at all (`media.get` `enabled` false) |
| Strip selects (three per strip) | `home.set {"widgets": [<every strip>]}` | options: `Home.stat_keys` in their order, named as on the Stats page (below); each change sends the whole list |
| Move up, Move down, Remove (per strip) | `home.set {"widgets"}` | Move up disabled on the first strip, Move down on the last |
| Add strip | `home.set {"widgets"}` with a new last strip `["cpu", "mem", "cpu_temp"]` | disabled at three strips, tooltip "Home has room for three strips." |
| Fixed pill "Studio Mac only" (Home screen, Media, Sound) | `profile.get` `name` | "This computer only" when the name is unknown; tooltip "Home screen settings are per computer, except 12 or 24 hour time." |
| Media capability line | `media.get` (`enabled`, `capability.level`, `capability.message`); topic `media` | wording below |
| Now-playing row | `media.get` `now` (`title`, `artist`, `app`, `playing`, `artwork`), `form` | shown while `now` is not null |
| Cover | `media.artwork {"kind": "cover", "size": 84}`, shown at 42 | while `now.artwork` is not null; otherwise the placeholder tile with the `note` glyph |
| Previous, Play or Pause, Next | `media.command {"cmd": "previous" \| "play_pause" \| "next"}` | disabled while `form` is `absent` or nothing plays; Play or Pause shows `pause` while `now.playing` is true, else `play` |
| Sound: Show sound controls on Home, Show the level when volume changes, This computer | `home.get` / `home.set` `[home] sound` and `[home] sound_level`; `sound.get` `capability` (`volume`, `mute`, `microphone`) and the `sound` topic | the switches are Home settings that reach the keyboard over the sound channel; the capability row is read also while the first switch is off |
| Preview: Home | drawn by the app from `imaging.image` (the current wallpaper, `size` 480), `home.get` (media on, strips), `settings.get` `clock.h12` (12 or 24 hour), `media.get` and `media.artwork {"kind": "background", "size": 480}`, and the Sound switch (`home.get` `[home] sound`) | Home as these settings make it now, in the current theme and time: in the reference, media on and playing (the artwork behind), the first of the two strips (CPU, MEM, TEMP: the only one that fits under media) and the speaker at the top right (`desktop-home-appearance`, composed from the keyboard reference's `home-two` and its sound entry point); it follows every change on the page at once |
| Preview: Stats | `stats` topic while linked | sample values when not linked; the caption then reads "Sample values" |
| Preview: Quick Actions | `deck.get` | the first page of this computer's buttons, static |
| Summary rows | as above | Theme name, wallpaper name, rotation, and "Applies to" = the page view |

Stat names in the strip selects (the Stats page's names; the keyboard shows the short label from `stat_keys`):
`cpu` "CPU", `gpu` "GPU active", `mem` "Memory", `gpu_mem` "GPU memory", `cpu_temp` "CPU temperature", `gpu_temp`
"GPU temperature"; a key the app does not know shows its `label`. The select's menu lists them in `stat_keys` order
(CPU, GPU active, Memory, GPU memory, CPU temperature, GPU temperature), each with the keyboard's label as the item's
right-hand caption in Geist Mono ("TEMP"). A strip may repeat a value.

Media capability line (status pill, then one sentence):

| `media.get` | Pill (dot) | Sentence |
|---|---|---|
| `enabled` true, `capability.level` `full` | "Works here" (`color.ok`) | "Now playing works on this computer." |
| `enabled` true, `transport` | "Buttons only" (`color.warn`) | "Only the app's name and the buttons work here: <message>." |
| `enabled` true, `unavailable` | "Not available" (`color.off`) | "Not available on this computer: <message>." |
| `enabled` false | "Off" (`color.off`) | "Media is off for this computer. Turn it on in Home screen." |
| `enabled` true, `unknown` | none | "Loading…" in `color.muted` after 300 ms |

`<message>` is `capability.message` with its first letter in lower case and no full stop of its own.

Now-playing row content: `full`: cover, title, artist; `transport` (presence only): placeholder tile, the app's name
(`now.app`) as the single line; title missing: the app's name. With `unavailable` or media off there is no row and no
"These buttons test…" caption; the privacy note stays. Nothing playing (`now` null, `full` or `transport`): the row
keeps its place with the placeholder tile, "Nothing is playing" in `color.muted` and the three buttons disabled.
A command error raises a toast: "<Previous|Play|Pause|Next> failed: <reason>", reasons from `data.reason`:
`nothing_playing` "nothing is playing", `not_supported` "the player does not allow it", `refused` "the player
refused", `off` "media is off", and for `-32002` "no reply", `-32003` "not available on this computer".

Sound capability value (the "This computer" row; glyphs first, `color.text-2`):

| What this computer can do | Glyphs | Value |
|---|---|---|
| volume control, mute and a microphone | `volu`, `mic` | "Volume, mute, microphone" |
| mute but no volume control (a microphone present) | `volx`, `mic` | "Mute only: this output has no volume control" |
| volume control and mute, no microphone | `volu` | "No microphone found" |
| mute only and no microphone | `volx` | "Mute only: this output has no volume control. No microphone found." |
| nothing (no output the service can control) | `volx` | "Not available on this computer"; the two switch rows are disabled and the reason shows as this row's caption |

Where the Sound panel's data comes from (sound contract, `docs/contracts/sound/`): the two switches are this
computer's Home settings `[home] sound` and `[home] sound_level`, default on, set with `home.set`; they reach the
keyboard over the sound channel, not in the Home profile file. The capability row reads `sound.get` `capability`
(`volume`, `mute`, `microphone`, and a reason when none is available), also while "Show sound controls on Home" is
off, and follows the `sound` topic.

Import outcomes: success: toast "Imported <name>", the card appears after the last user theme, not applied. Problems
(`-32602` with `data.errors`): the Problems [dialog](../../components/desktop/dialog.md) "Cannot import “<file>”"
with a [validation list](../../components/desktop/validation-list.md) and Close. Same id as a stored user theme
(`data.key` `id`): confirmation "Replace “<theme>”?", confirm "Replace" (danger), because replacing deletes the stored
theme. A built-in id: Problems dialog with the line "<id> is a built-in theme. Change the id in the file to import
it." Unreadable file (`-32004`): toast "Could not read “<file>”".

Add picture outcomes: a picture is processed in the service, usually in under 2 s; meanwhile its slot shows the
Processing fill. Refused (`-32602`, `data.reason`): toast "Could not add “<file>”: <reason>" with `unsupported` "it is
not a PNG or JPEG picture", `too_large` "it is too large", `corrupt` "the file is damaged", `full` "a wallpaper list
holds at most 64 pictures"; unreadable (`-32004`): toast "Could not read “<file>”".

## States

| State | What shows |
|---|---|
| Loading | five built-in cards draw at once from the generated tokens; user themes and the ring appear when `theme.list` and `theme.get` answer; "Loading…" only in the Wallpaper, Home screen and Media panels, after 300 ms |
| Saving | the page save pill: "Saving…", then "Saved" with an ok dot for 2 s; the ring moves when the `theme` notification confirms; Home screen changes save at once the same way |
| Not saved | `theme.set` failed: toast "Could not apply <name>: <reason>", save pill "Could not save" with an error dot; the ring stays. `home.set` failed: the controls return to the stored values; `-32602` with `data.key` naming a strip value (`widgets[1].keys[2]`) gives that select the error rim; toast "Could not save Home screen: <reason>". `settings.set` for the Clock failed: the selection returns to the keyboard's value and the same toast |
| Needs fixing | a stored user theme fails today's rules: its card shows "Needs fixing"; a click opens the editor |
| Add image menu open (`appearance-add`) | the Add image tile's dashed rim in `color.text-2`; the menu above it; Contour and Lanes (already listed) disabled with a 14 px `check` and "Added" |
| Home screen, three strips | Add strip disabled; its tooltip "Home has room for three strips." |
| Home screen, no strips | no strip rows; Add strip and no note |
| Media on Home off | caption "Nothing about media is read or sent."; the Media panel reads "Off" |
| Media states | the capability line and now-playing row above |
| Sound, Show sound controls on Home off | the Show the level row is disabled: label `color.muted`, switch disabled ([List and table](../../components/desktop/list-and-table.md), disabled setting row) |
| Sound, not available | both switch rows disabled; the capability row reads "Not available on this computer" with the reason as its caption |
| No keyboard | everything works (themes, wallpapers and the Home settings are stored by the service) but the Clock row, which is stored on the keyboard: a disabled setting row ([List and table](../../components/desktop/list-and-table.md)), label in `color.muted`, the segmented control disabled with the value last read still marked (none if none was read), and the caption "Connect the keyboard to change this." in place of the note, as the Sound rows give their reason; the pill stays. The Preview note reads "The keyboard is not connected. It gets the theme and wallpaper when it connects." |
| Firmware without the setting | `settings.get {"key": "clock.h12"}` answers `-32001` with `device_code` 4 (a firmware before the clock contract): the segmented control disabled with no segment marked, tooltip "Not available yet" |
| Service not running | the body is the service body of its state ([App states](states.md)); the scope pill is hidden; the app shows the built-in Graphite colours |
| Safe mode | as no keyboard |
| All computers view while this computer has its own theme | "STUDIO MAC DIFFERS" and "Show" on the Theme and Wallpaper panel heads; the panels show and edit the shared theme and wallpapers (`slot` `global`); interim form per [Scope](../../patterns/scope.md) only with a service that does not report `slots` |
| <Computer> only view | "Overrides all computers" and "Use all computers", or "Same as all computers", on the Theme and Wallpaper panel heads; Home screen, Media and Sound keep their fixed pill in every view, and the Clock row its "This keyboard" |

## Further states not rendered in the reference

* **Add picture.** After "Choose a picture…": the file chooser (PNG, JPEG), then a [dialog](../../components/desktop/dialog.md)
  (form kind, 520 wide) titled "Add picture": a 270 x 270 square crop frame over the picture, drag to move, scroll or
  pinch to zoom, a 106 preview of Home with the darkened result, buttons Cancel and "Add picture" (primary). After
  adding, the thumbnail shows the Processing fill until the computer has made the 480 x 480 image.
* **Picture too dark or too light to darken.** No such state: the computer darkens until the clock passes the
  contrast check, so every picture is accepted.
* **Thumbnail menu** (right-click, or the Menu key on a focused thumbnail): "Use as wallpaper", "Move left",
  "Move right", "Remove". Remove takes the picture out at once with no confirmation (it is not on the destructive
  list), toast "Removed <name>". Removing the last one leaves no wallpaper: Home shows the theme's plain background.
* **Default list.** While the slot has never been written (`default` true) the grid shows the theme's paired starter
  alone; the first edit stores it with the change.
* **Rotate select** options: "Off", "Every 10 minutes", "Every hour", "Every day" (`rotate_s` 0, 600, 3600, 86400).
  With rotation on, the first thumbnail carries the check (the keyboard starts its rotation there; which picture it
  shows now is not reported); the summary row reads "Every hour".
* **Media, buttons only** (`transport`): pill "Buttons only" with a warn dot, "Only the app's name and the buttons
  work here: <message>.", the row with the placeholder tile and the app's name ("Music").
* **Media, not available** and **Media off**: pill and sentence only, then the privacy note.
* **Sound, other capabilities**: the values in the Sound table above.
* **Many user themes.** The keyboard holds at most 8 user themes (`alt`); a ninth is kept by the service but the
  card's scheme line reads "Not on the keyboard" in `color.muted` until another is deleted.

## Copy

"Appearance"; "Theme and wallpaper for the keyboard screen. This app wears the same theme."; "All computers";
"Studio Mac only"; "Theme"; "Import theme"; "Graphite", "Slate", "Midnight", "Ember", "Paper"; "Dark", "Light";
"Edit"; "New theme"; "Needs fixing"; "Wallpaper"; "Rotate"; "Off"; "Add image"; "PNG or JPEG. Pictures are cropped
to 480 × 480 and darkened so the clock stays readable."; "Choose a picture…"; "PNG or JPEG"; "Starters" (shown
"STARTERS"); "Contour", "Phase", "Orbit", "Tide", "Fold", "Lanes"; "Added"; "Home screen"; "Clock"; "Kept on the
keyboard, the same with every computer."; "This keyboard"; "Connect the keyboard to change this."; "24-hour",
"12-hour"; "Media on Home"; "What plays on this computer shows on Home. Track titles go only to the keyboard.";
"Nothing about media is read or sent."; "Stats strips"; "CPU", "GPU active", "Memory", "GPU memory", "CPU
temperature", "GPU temperature"; "Move up", "Move down", "Remove" (icon button names and tooltips); "Add strip";
"Home has room for three strips."; "While media plays, only the first strip shows."; "Home screen settings are always
per computer."; "Media"; "Works here"; "Now playing works on this computer."; "Buttons only"; "Only the app's name and
the buttons work here: <message>."; "Not available"; "Not available on this computer: <message>."; "Media is off for
this computer. Turn it on in Home screen."; "Previous", "Play", "Pause", "Next" (icon button names and tooltips);
"Nothing is playing"; "These buttons test the controls without the keyboard."; "Track titles and covers go only to
the keyboard, over USB."; "<Previous> failed: <reason>"; "Sound"; "Volume and microphone controls on the keyboard’s
Home screen."; "Show sound controls on Home"; "A speaker button at the top right of Home opens volume and microphone
controls."; "Show the level when volume changes"; "A bar appears briefly on the keyboard when you change volume from
keys or the computer."; "This computer"; "Volume, mute, microphone"; "Mute only: this output has no volume control";
"No microphone found"; "Not available on this computer"; "Preview"; "Home", "Stats", "Quick Actions"; "Theme",
"Wallpaper", "Rotate", "Applies to"; "Home shows the wallpaper, or the cover while media plays. Stats, Quick Actions
and this app wear the theme’s colours."; "Sample values"; "Imported <name>"; "Cannot import “<file>”"; "Replace “<theme>”?";
"Replace"; "Could not apply <name>: <reason>"; "Could not save Home screen: <reason>"; "Add picture"; "Could not add
“<file>”: <reason>"; "Use as wallpaper", "Move left", "Move right", "Remove"; "Removed <name>".

## Open points

* Which picture the keyboard shows now with rotation on is not reported (imaging open point 1); the check marks the
  first.
* The page description names only theme and wallpaper; with Home screen, Media and Sound on the page it could read
  "Theme, wallpaper and Home for the keyboard screen. This app wears the same theme." (not changed here).
* Rotation intervals are a proposal.
