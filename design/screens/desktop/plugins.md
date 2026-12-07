# Plugins

## Purpose

Lists the plugins installed on this keyboard with the state of their two parts, and installs, turns on and off,
uninstalls and sets them up. A plugin package is shared by every computer; turning it on, its settings and its
computer part belong to this computer, which the fixed scope pill and the panel note say.

## Layout

Reference window 1200 x 760; window coordinates.

| Region | x | y | w | h | When the window is resized |
|---|---|---|---|---|---|
| Page header | 268 | 24 | 900 | 56 | full content width |
| Fixed scope pill "Studio Mac only" | 831 | 24 | 151 | 32 | right group, before the primary button |
| Install from folder (primary) | 994 | 24 | 174 | 32 | right edge |
| Installed panel ("Installed on this keyboard") | 268 | 104 | 900 | 428 | full width; height from its rows |
| Panel note ("Turning a plugin on, and its settings, apply to Studio Mac only.") | 289 | 157 | 858 | 20 | panel width; the first row follows 16 below, with no top hairline |
| Plugin row, plain (Weather) | 289 | 193 | 858 | 94 | 94 for the first row (no top padding), 111 for the next |
| Plugin row with the computer part not installed (Calendar) | 289 | 398 | 858 | 113 | 18 taller: the hint line |
| Tooltip on a stopped computer part (Focus Timer) | 685 | 346 | 260 | 66 | beside its pill, 8 to the right, its top 12 above the pill |
| Drop zone | 268 | 548 | 900 | 82 | full width |
| Info row ("Keyboard part", "Computer part") | 268 | 646 | 900 | 62 | two equal columns, gap 24 |
| Empty form: panel with the empty state | 268 | 104 | 900 | 226 | full width; drop zone at y 346, info row at y 444 |

End slot of a row (x at 1200): switch 923 (36 x 20), Settings 971 (80 x 28), Uninstall 1064 (83 x 28). In the
not-installed row: switch 749, "Install computer part" 797 (162 x 28), then Settings and Uninstall as above.

* One column at every width. At the 960 minimum window (660 content) the two info columns are 318 each.
* The page grows with the plugin list; the content area scrolls when it is taller than the window.

## Components used

[Page header](../../components/desktop/page-header.md), [Scope control](../../components/desktop/scope-control.md)
(fixed), [Button](../../components/desktop/button.md), [Panel](../../components/desktop/panel.md) (with its
description), [List and table](../../components/desktop/list-and-table.md) (plugin row, info row),
[Icon tile](../../components/desktop/icon-tile.md), [Status pill](../../components/desktop/status-pill.md),
[Tooltip](../../components/desktop/tooltip.md), [Switch](../../components/desktop/switch.md) (switch and checkbox),
[Drop zone](../../components/desktop/drop-zone.md), [Empty state](../../components/desktop/empty-state.md),
[Dialog](../../components/desktop/dialog.md), [Toast](../../components/desktop/toast.md).

## Data and actions

Who owns what: the plugin package (keyboard part and files) is installed onto the keyboard and shared by every
computer; whether a plugin is turned on, and its settings, belong to this computer's profile; the computer part is
installed on each computer.

| Shown or done | Service method or notification | Notes |
|---|---|---|
| Plugin rows: name, version, id | `plugins.list` → `PluginEntry` (`id`, `name`, `version`) | ordered as listed (install order); the same list on every computer |
| Description line | no contract yet | `PluginEntry` has none (the manifest's `description` is not returned); the line is left out until it is |
| Icon tile | no contract yet | plugins carry no icon or hue: a 40 px neutral icon tile with the `plug` glyph. The reference's sample icons (Weather `cloud` blue, Focus Timer `timer` orange, Calendar `cal` green) show the look once a contract supplies them |
| Keyboard part pill | `has_device`, `enabled`, `running` | wording in [List and table](../../components/desktop/list-and-table.md), "Part pills" |
| Computer part pill and tooltip | `has_host`, `enabled`, `host_loaded` | this service build tracks computer parts but does not run them |
| "Computer part not installed" state | no contract yet | `has_host` says only whether this service holds a computer part; nothing reports that the package has one this computer lacks |
| Count "3 plugins · 2 enabled" | `plugins.list` | "enabled" counts the plugins turned on for this computer |
| Turn on or off (switch), for this computer | no contract yet for per-computer enabling | interim: `plugins.enable` / `plugins.disable` `{"id"}`, which today change the keyboard for every computer; the switch is disabled while the call runs and the list is read again after it |
| Install computer part | no contract yet for installing only the computer part | interim: the folder chooser, then `plugins.install` `{"path", "enable"}` with the same plugin folder, which stores the computer part in this computer's service (and re-uploads the same keyboard files) |
| Settings, for this computer | no contract yet | per-plugin settings have no contract; the button is not shown until one exists |
| Uninstall, for every computer | `plugins.uninstall` `{"id"}`, after the confirmation "Uninstall <name>?" | removes the package from the keyboard, so every computer loses it; confirm "Uninstall" (danger) |
| Install from folder, for every computer | native folder chooser (`pickFolder`), then `plugins.install` `{"path", "enable"}` | the keyboard part goes onto the keyboard; the computer part, if any, stays in this computer's service; `enable` from the checkbox |
| Drop a folder on the drop zone or the window | `plugins.install` `{"path", "enable"}` | only a folder is accepted |
| Enable after install (checkbox) | none (sent as `enable`) | checked by default; remembered while the app runs |
| Fixed pill tooltip | none | "Turning plugins on, and their settings, apply to Studio Mac only." |

## States

| State | What shows |
|---|---|
| Loading | the Installed panel shows "Loading…" after 300 ms |
| No plugins | the panel shows the empty state "No plugins installed" with its body; drop zone and info row stay (`plugins-empty`) |
| Plugin turned on, both parts running | ok pills; switch on (`plugins`, Weather) |
| Computer part stopped | warn pill "Computer part stopped" with the tooltip (Focus Timer) |
| Computer part not installed here | second pill "Computer part not installed" with an off dot (neutral); the hint line "Needs its computer part on Studio Mac" with a 14 px `about` glyph under the name; switch off and disabled; small secondary "Install computer part" before Settings (Calendar) |
| Installing | Install from folder (or Install computer part) reads "Installing…"; the drop zone's title reads "Installing <folder name>…"; other installs are refused until it ends |
| Installed | toast "Installed <name> <version> (<n> files)"; the row appears; a plugin that already existed: toast "Updated <name> to <version>"; installing only the missing computer part: toast "Installed the computer part of <name>" |
| Install failed | toast (error, 8 s) "Could not install “<folder>”: <reason>"; invalid package (`-32005`) gives the reason from the service |
| Toggling | the switch is disabled; on failure it returns and a toast says "Could not turn on <name>: <reason>" (or off) |
| Uninstalled | toast "Uninstalled <name>"; the row leaves |
| No keyboard | `plugins.list` needs the keyboard: the panel shows "Plugins are stored on the keyboard. Connect it to see and change them." in `color.muted`; Install from folder and the drop zone are disabled with the tooltip "Connect the keyboard to install plugins." |
| Firmware without plugins (`-32003`) | the panel shows "This keyboard’s firmware does not support plugins."; install disabled |
| Service not running | the body is the service body of its state ([App states](states.md)) |
| Safe mode | as no keyboard ("Plugins are paused in safe mode." in place of the first sentence) |
| Error on `plugins.list` | the panel's error line "Could not load plugins: <reason>." with "Try again" |

## Further states not rendered in the reference

* **Drag over the window** with a folder: the drop zone takes its drag-over look ([Drop zone](../../components/desktop/drop-zone.md))
  and its title reads "Drop to install"; with files that are not one folder it reads "Drop one plugin folder".
* **More than four plugin pages.** The keyboard shows at most four plugin pages (8 pages in all). With more than four
  plugins turned on that have a keyboard part, the extra rows show the pill "Page not shown" (plain) and the tooltip
  "The keyboard has room for four plugin pages. Turn another plugin off to show this one." (design rule; no contract
  reports it).
* **Uninstall a plugin other computers use.** Same confirmation; the body adds "Every computer loses it, and its page
  leaves the keyboard."
* **No computer connected (on the keyboard).** A plugin page keeps its place in the pager and shows the empty state,
  as the keyboard specs have it ([Plugin kit](../../patterns/plugin-kit.md), rule 12).
* **Narrow window.** The end slot stays on the name line; the hint, description and pills wrap under the name.

## Copy

"Plugins"; "Pages from other people for the keyboard screen, with an optional part on this computer."; "Studio Mac
only"; "Install from folder"; "Installed on this keyboard"; "3 plugins · 2 enabled"; "Turning a plugin on, and its
settings, apply to Studio Mac only."; "Keyboard part running", "Keyboard part stopped", "Computer part running",
"Computer part stopped", "Computer part not installed"; "Needs its computer part on Studio Mac"; "The service does
not run computer parts yet. The keyboard part works on its own; its page shows no data from Studio Mac."; "Install
computer part"; "Settings"; "Uninstall"; "Drop a plugin folder here"; "The folder must contain a manifest.json.
Installing a plugin you already have upgrades it."; "Enable after install"; "Keyboard part"; "Installed on the
keyboard, so every computer shares it. It draws the plugin’s page on the keyboard screen."; "Computer part";
"Optional, installed on each computer. It gets data there, such as your calendar, and sends it to the keyboard
page."; "No plugins installed"; "Plugins add pages to the keyboard, like a weather forecast or a timer. Some also run
a part on this computer."; "Uninstall <name>?"; "This removes <id> and its files from the keyboard."; "Installing…";
"Drop to install"; "Page not shown"; "Turning plugins on, and their settings, apply to Studio Mac only.".

## Open points

* Turning a plugin on per computer, its per-computer settings, reporting a computer part this computer lacks, and
  installing only the computer part need contracts; the interim calls above act on the keyboard for every computer
  or re-install the whole folder.
* Plugin description, icon and hue have no contract.
