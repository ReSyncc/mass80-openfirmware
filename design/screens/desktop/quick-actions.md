# Quick Actions

## Purpose

Edits this computer's Quick Actions ("Deck" in code and contracts): pages, the grid, and for each button its label,
icon, colour, kind and action, with a preview that is exactly the keyboard screen. Shows what each button runs and,
in the Activity panel, what did run ([Trust](../../patterns/trust.md)).

## Layout

Reference window 1200 x 760; window coordinates. The columns are 450 and 434: 450 is the 408 preview plus the
panel's 20 px padding and 1 px border on each side, so the whole keyboard screen shows. The toolbar belongs to the
grid and sits over the left column only; the inspector runs the full body height beside it.

| Region | x | y | w | h | When the window is resized |
|---|---|---|---|---|---|
| Page header | 268 | 24 | 900 | 56 | full content width |
| Fixed scope pill "Studio Mac only" | 876 | 24 | 151 | 32 | right group, before Add button |
| Add button (secondary, `plus` glyph; the page's one primary is Save) | 1039 | 24 | 129 | 32 | right edge |
| Toolbar: page tabs, Grid select | 268 | 104 | 450 | 32 | over the left column; tabs left, padding 12 (281 wide for Main, Media, Dev tools, the add tab and Page options); "Grid" label and a 96 wide select right (622) |
| Grid panel | 268 | 152 | 450 | 584 | fixed 450; fills the rest of the body height; the last-run bar sits at its bottom (289, 675, 408 x 40) |
| Device preview (tile grid editor) | 289 | 173 | 408 | 408 | fixed 408; the caption 12 under it (y 593) |
| Inspector panel, or Activity panel | 734 | 104 | 434 | 632 | `1fr`; the full body height, from the toolbar's top |

* Below a 1040 px window: one column, toolbar and Grid panel (450 wide, left-aligned), then the inspector at full
  width. From 1040 to 1199 the inspector is 274 to 433 wide: the hue picker and the icon row wrap, and the inspector's
  action row wraps Remove onto a second line.
* The inspector scrolls inside its panel when its content is taller than the panel (a long multi-step action, or an
  icon search with two rows of results on a short window); the action row (Save, Duplicate, Remove) stays pinned at
  the panel bottom. The Activity list scrolls inside its panel.

## Components used

[Page header](../../components/desktop/page-header.md) (toolbar), [Scope control](../../components/desktop/scope-control.md)
(fixed), [Button](../../components/desktop/button.md), [Tabs](../../components/desktop/tabs.md),
[Field](../../components/desktop/field.md), [Tile grid editor](../../components/desktop/tile-grid-editor.md),
[Device preview](../../components/desktop/device-preview.md), [Icon tile](../../components/desktop/icon-tile.md) (mini
tile), [Icon picker](../../components/desktop/icon-picker.md), [Hue picker](../../components/desktop/hue-picker.md),
[Segmented control](../../components/desktop/segmented-control.md), [Key cap](../../components/desktop/key-cap.md),
[Banner](../../components/desktop/banner.md) (inline note), [List and table](../../components/desktop/list-and-table.md)
(log row), [Status pill](../../components/desktop/status-pill.md), [Menu](../../components/desktop/menu.md),
[Tooltip](../../components/desktop/tooltip.md), [Dialog](../../components/desktop/dialog.md) (all icons),
[Toast](../../components/desktop/toast.md).

Inspector order, top to bottom (gaps 12): head (40 px mini tile, name in `type.desktop-emphasis` `weight.semibold`,
caption "Row 1, column 1 · Main", the "Imported" or "Not tested" status pill when it applies, Test at the right with
the `playo` glyph); the imported caption 8 under the head when it applies; Label; Icon (search field, then the picker
row); Colour; Kind; Action (select, then the action's fields); trust note; action row (Save primary, Duplicate
secondary, spacer, Remove quiet danger). Field labels are `type.desktop-caption`, `weight.medium`, `color.muted`, 8
above the field. Reference positions (`quick-actions`): head 755, 125, 392 x 40; Label group at y 177; Icon group 245
(picker row 309, seven 40 px tiles 48 apart from x 755, "Show all" at 1091); Colour 361; Kind 421; Action 489; trust
note 593; action row 671 to 715.

## Data and actions

| Shown or done | Service method or notification | Notes |
|---|---|---|
| Pages, grid, buttons, actions | `deck.get` → `pages` (`PageCfg`, `ButtonCfg` with `action`, `icon_src`, `imported`), `rev`, `delivery` | the first page is the keyboard's Quick Actions page |
| Page tabs, add page (+), rename, delete, reorder | held in the draft; written by Save | page menu: "Rename", "Move left", "Move right", "Delete page" (no confirmation; nothing is sent until Save); a right click on a tab opens it, and so does the "Page options" button after the add tab, for the selected page ([Tabs](../../components/desktop/tabs.md)) |
| Grid select (1 × 1 to 6 × 6) | draft (`cols`, `rows`) | sizes that would not fit the page's buttons are disabled |
| Drag to rearrange, add on an empty cell | draft (`x`, `y`, `w`, `h`) | [Tile grid editor](../../components/desktop/tile-grid-editor.md) |
| Label | draft `label` (at most 48 bytes) | |
| Icon search placeholder | `deck.icons.search` `total` | "Search <total> icons or drop an image", the number with a thousands separator ("2,356", the whole Lucide set the design fixes); before the first answer "Search icons or drop an image" |
| Icon results in the picker row | `deck.icons.search` `{"q", "limit": 15}`; each tile `deck.icons.preview` `{"src": "lib:<id>", "size": 40}` (80 at 2x) | before a query: the current icon and six suggestions (from the answer to an empty `q`); with a query: up to 15 results; "Show all" after the last tile in both; tiles drawn in the button's hue |
| Show all | a [dialog](../../components/desktop/dialog.md) with the same field and `deck.icons.search` `{"q", "limit": 200}` | 8 tiles per row, scrolling; when `matches` is above 200: "Showing 200 of <matches>. Type to narrow the search." under the grid |
| Image as icon (drop or choose) | draft `icon_src` (a local path); rendered by the service on Save | full colour, never tinted; PNG, JPEG or SVG. Another kind of file: "Use a PNG, JPEG or SVG file."; one that cannot be read: "That file is not an image this app can read." ([Icon picker](../../components/desktop/icon-picker.md)) |
| Colour (hue 0 to 8) | draft `hue` | buttons with explicit `bg`/`fg` show "Custom colours" and a quiet "Use theme colours" that removes them |
| Kind | draft `kind`: `push`, `toggle`, `folder` | folder: `target` page instead of an action |
| Action types and their forms | `deck.actions` → `types` (`id`, `name`, `plugin`, `params` JSON-Schema, `state`) | built-in forms below; plugin types get a form generated from `params` |
| Test | `deck.test` `{"action", "button"}` → `{ok, result, detail, ms, log}` | runs once on this computer, as a real press does; with `button` it clears that button's `imported` mark whatever the outcome |
| Imported pill and caption | `ButtonCfg.imported` | set by `profile.import` on every button with an action; cleared by Test, by changing the action, or by Save after the button was opened in the inspector |
| Save | `deck.set` `{"pages"}` → `{rev, pages}` | validates, stores in this computer's profile, renders icons, hands the layout to the profile sync; sends `"imported": false` for each imported button the person opened in the inspector since the last save |
| Delivery caption under the preview | `deck.get` `delivery`; topic `deck` `{"delivery"}` | replaces the plain caption while it applies (States) |
| Send again (failed delivery) | no contract yet | no method retries a profile sync (the profile feature retries after the next change or handshake); the link is not shown until one exists |
| Duplicate | draft | the copy goes into the next empty cell of the page, label "<Label> copy" |
| Remove | draft | no confirmation; the button leaves the preview at once |
| Add button (header) | draft | first empty cell of the current page; selects it and focuses Label. A new button is a push button with no label, no icon and no action, so its first message ("Give the button a label or an icon.") shows at once |
| Last-run bar, Activity rows | `deck.log` `{"limit": 200}` → `entries` (`result`, `ms`, `detail`, `source`); topic `deck` `{"result"}` | newest first; refused presses are listed |
| Clear log (quiet small, Activity head) | `deck.log_clear` → `{}`; topic `deck` `{"log_cleared": true}` | no confirmation; `-32004`: toast "Could not clear the log: <reason>" (the list empties anyway: the service clears its memory) |
| Fixed pill tooltip | none | "Quick Actions are always per computer." |

Built-in action forms (select label, then fields; each field 32 high, full width unless noted):

| Type | Select label | Fields | Trust note (inline note, `shield` glyph) |
|---|---|---|---|
| `hotkey` | "Press a hotkey" | key caps and "Record shortcut" | "Presses ⇧⌘M on Studio Mac, as you. The keyboard stores only the label and icon; nothing about the action." |
| `command` | "Run a command" | Program (path field with "Choose…"), Arguments (one field per argument, "Add argument" quiet, a remove icon button per row), Working folder (optional, "Choose…"), Environment (optional NAME=value rows) | the exact command line in Geist Mono, unwrapped then wrapped without changes, then "Runs as you. It can do anything you can do on this computer." |
| `open` | "Open a file, app or link" | Target (field with "Choose file" and "Choose app"). "Choose file" opens the system's file chooser. "Choose app" opens it for an application: on macOS an app (a bundle, which the chooser picks as a folder), starting in Applications; on Windows and Linux a program file | "Opens <target> on Studio Mac, as you." |
| `media` | "Press a media key" | Key (select from the `key` values in `params`) | "Presses the <key> media key on Studio Mac." |
| `text` | "Type text" | Text (multi-line field, 3 lines, grows to 8) | "Types this text on Studio Mac, as you." |
| `page` | "Go to a page" | Page (select of this computer's pages) | none |
| `multi` | "Several steps" | ordered step list: each step a boxed group with its own action select and fields, a drag handle (`grip`) and "Move up" and "Move down" quiet icon buttons (disabled at the ends), so the order can be changed without a pointer; a step can be any type but "Several steps"; "Add step" (quiet) adds a "Run a command" step; Delay between steps (stepper, ms) | the steps' notes, numbered |
| plugin | "<type name>" with the caption "From <plugin>" | generated: string → text field, number → stepper, boolean → switch, enum → select, required marked by the absence of "(optional)" | "Runs <type name> from the plugin <plugin> on Studio Mac." |

A folder button shows "Opens" in place of Action, and no Test. The select lists this computer's pages other than
the first (every folder already leads back to it) and the folder's own, then "New page".

## States

| State | What shows |
|---|---|
| Loading | preview placeholder; inspector "Loading…" after 300 ms |
| Nothing selected | inspector body "Select a button to edit it, or click an empty cell to add one." in `color.muted`, centred; the action row stays with Duplicate and Remove disabled |
| Empty page | the preview shows the empty grid; hovering a cell shows the plus; inspector as nothing selected |
| Not saved | header pill "Not saved" (plain) left of the fixed scope pill; Save enabled. The pill is for edits only: opening an imported button without changing it enables Save (saving confirms the button) and shows no pill |
| Saving | Save reads "Saving…"; header pill "Saving…" |
| Saved | header pill "Saved" with an ok dot for 2 s; the keyboard shows the new layout when its profile sync commits (`delivery`) |
| Delivery `sending` | the caption under the preview reads "Sending to the keyboard…" (`color.muted`), the grid size still at the right (`quick-actions-imported`) |
| Delivery `failed` | "The keyboard did not get these buttons: <message>" in `color.error`, then a "Send again" link once a method exists; `<message>` is `delivery.message` |
| Delivery `unsupported` | "This keyboard's firmware cannot show Quick Actions." (`color.muted`) |
| Delivery `waiting` (no keyboard) | "The keyboard gets these buttons when it connects." (`color.muted`) |
| Delivery `delivered` | the plain caption "Drag to rearrange. This is exactly what the keyboard shows." |
| Imported (`quick-actions-imported`) | inspector head: status pill "Imported" with a `color.warn` dot (85 x 24, 12 before Test); caption 8 under the head, one line: "From an imported profile. Test it once before it runs from the keyboard." (`type.desktop-caption`, `color.text-2`); the groups below move down by 24. While set, a press on the keyboard is refused ("<Label> failed: not tested here"). It replaces "Not tested" |
| Could not save | field errors from `-32602` `data.key` on the offending field; other failures: toast "Could not save Quick Actions: <reason>", pill "Could not save" |
| Field validation (before Save) | a message shows under a field as soon as it is invalid, a new button's included. Save keeps its enabled look while there is something to save: with an invalid field a click saves nothing, selects the first invalid button and puts focus in its first invalid field. Save is disabled only when nothing changed, and while saving |
| Testing | Test reads "Testing…"; the result box appears under the trust note |
| No keyboard | everything works; the delivery caption reads "The keyboard gets these buttons when it connects." |
| Service not running | the body is the service body of its state ([App states](states.md)); the draft is kept |
| Safe mode | as no keyboard |

Validation messages (field hint in `color.error`): no label and no icon: "Give the button a label or an icon.";
label too long: "Use a shorter label."; no program: "Choose the program to run."; missing path: "That path does
not exist."; no target: "Choose what to open."; no shortcut: "Record a shortcut."; empty text: "Type the text to
send."; no page: "Choose a page."; no steps: "Add at least one step."; folder without target: "Choose the page this
folder opens."; a required field of a plugin's form left empty: "<Title> is required." (the field's title from
`params`); page full (Add button disabled, tooltip): "This page is full. Make the grid bigger or add a page.".

Drafts: unsaved changes are kept in the app's local storage until saved, so leaving the page or quitting loses
nothing and needs no confirmation.

## Further states not rendered in the reference

* **Toggle kind.** Fields as for push; a caption under Kind: "The keyboard shows on or off as the computer reports
  it." The preview tile shows the off look unless the service reports on (`ButtonCfg.state`).
* **Test result box** (under the trust note): `color.surface-2`, padding 12, corners `radius.desktop-control`; a
  16 px `check` in `color.ok` and "Finished in <n> ms" (`ms` from `deck.test`), `x` in `color.error` and "Failed:
  <detail>", or `refused` in `color.off` and "Refused: <detail>". A run still going after 10 s (`detail` "still
  running") reads "Still running" with the `clock` glyph in `color.muted`; it appears in Activity when it ends. Up to
  6 lines of `log` in Geist Mono `type.desktop-caption`, scrolling beyond.
* **Not tested.** Until Test has run once for the current action, the inspector head shows a [status pill](../../components/desktop/status-pill.md)
  "Not tested" with a `color.warn` dot. Kept by the app (the deck contract leaves it app-local); see
  [Trust](../../patterns/trust.md). An imported button shows "Imported" instead.
* **Icon search with a query.** Up to 15 results in two rows (8 and 7 at the reference width), "Show all" in the last
  slot of the second row; the inspector grows by 48 and scrolls inside its panel if it must.
* **Activity panel** (`quick-actions-log`): replaces the inspector; head "Activity", "Clear log" (quiet small) and a
  close icon button (`x`); description "Every run on Studio Mac, newest first."; log rows with the result glyphs
  `check` (finished), `x` (failed) and `refused` (refused; the sample Deploy button's mini tile uses `deploy`); empty,
  and after Clear log: "No button has run on Studio Mac yet.". The last-run bar's "Activity" link shows its current
  state.
* **Icon search** with no result: "No icon matches “<q>”." under the field. An image that is not a PNG, JPEG or
  SVG: "Use a PNG, JPEG or SVG file."; one that cannot be read: "That file is not an image this app can read."
* **Invalid drop** in the grid: the dashed target turns `color.off` and the tooltip reads "<Label> needs <w> by <h>
  cells." ("Deploy needs 2 by 1 cells."; a button with no label is "Button"). The one sentence serves every invalid
  target: part of the button would be off the grid, or over a button that a swap cannot free.
* **Test** marks the action as tested whatever the outcome: the person has seen what it does.
* **Hotkey caps** name the physical key that was pressed, so a shortcut presses the same keys on any layout
  ([Key cap](../../components/desktop/key-cap.md)).

## Copy

"Quick Actions"; "Buttons on the keyboard screen. Each one runs an action on this computer."; "Studio Mac only";
"Add button"; "Main", "Media", "Dev tools"; "Grid"; "4 × 4"; "Drag to rearrange. This is exactly what the keyboard
shows."; "Sending to the keyboard…"; "The keyboard did not get these buttons: <message>"; "Send again"; "This
keyboard's firmware cannot show Quick Actions."; "The keyboard gets these buttons when it connects."; "Mute"; "ran at
10:39, finished in 12 ms"; "Activity"; "Row 1, column 1 · Main"; "Imported"; "From an imported profile. Test it once
before it runs from the keyboard."; "Test"; "Label"; "Icon"; "Search 2,356 icons or drop an image" ("Search <total>
icons or drop an image"); "Search icons or drop an image"; "Show all"; "Showing 200 of <matches>. Type to narrow the
search."; "Colour"; "Red"; "Kind"; "Push", "Toggle", "Folder"; "Action"; "Press a hotkey"; "Record shortcut";
"Save"; "Duplicate"; "Remove"; "Not saved"; "Not tested"; "Every run on Studio Mac, newest first."; "Clear log";
"Could not clear the log: <reason>"; "Finished in 12 ms"; "Failed: exit code 1"; "Refused: computer locked"; "Still
running"; "No button has run on Studio Mac yet."; "Opens"; "New page"; "Page options"; "Rename", "Move left", "Move
right", "Delete page"; "Choose file", "Choose app"; "Add step", "Move up", "Move down"; "Use a PNG, JPEG or SVG
file."; "That file is not an image this app can read."; "No icon matches “<q>”."; "<Title> is required."; "<Label>
needs <w> by <h> cells.".

## Open points

* "Send again" for a failed delivery needs a method that retries the profile sync.
* With the Activity panel open, Save is not visible; the header pill "Not saved" is the reminder.
* Imported buttons are not marked on the grid preview (the preview stays exactly the keyboard's look); a mark on top
  of the tile, as the editor's rings are, is not designed.
* A label too long for its place is cut by the app with its own ellipsis ("…"), in the preview's tiles too; the
  keyboard cuts with three dots ("..."), since "…" is not in its fonts. It is the one place where the preview is
  not exactly the keyboard's picture.
* On a keyboard layout other than US, a cap shows the US name of the physical key, not the letter printed on it.
* The deck contract's design questions stay open: a separate long-press action, a control for full-tile images
  (`icon_fill`), and how the app guides a person to grant the macOS Accessibility permission.
