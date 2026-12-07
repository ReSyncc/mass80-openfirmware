# Scope: all computers or this computer

One keyboard can be used with several computers. Some settings can be shared by every computer or be this computer's
own. The **scope control** is how the desktop app shows which, and the panel notes say where a value differs.
Component: [Scope control](../components/desktop/scope-control.md).

## What has scope

| Setting | Scope | Contract |
|---|---|---|
| Theme | "All computers" or this computer's own | `theme.set` `{"scope"}`, `theme.get` `active.scope` |
| Wallpaper and its rotation | same, travels with the theme: one scope for both | `imaging.*` `{"scope"}` switches theme and wallpaper together; `imaging.get` `scope` |
| Brightness, sleep policy and screen protection | same; one scope for all their keys (brightness is a key of the power policy) | `power.set_policy` `{"policy", "scope"}`, `power.get` `scope` |
| Quick Actions | always per computer | no scope control; fixed pill |
| Home screen (strips, media on Home), Media, Sound | always per computer | no scope control; the fixed pill in each panel head on Appearance (`home.set` has no scope; Sound has no contract yet) |
| Plugins | installed for every computer (one package on the keyboard); turning a plugin on, its settings and its computer part are per computer | no scope control; fixed pill. `plugins.install` is shared; per-computer turning on and settings: no contract yet (`plugins.enable` acts on the keyboard for every computer) |
| 12 or 24 hour time; screen off without a computer | the keyboard's own, the same with every computer | no scope control; the fixed pill "This keyboard" (a plain status pill, below). `settings.get` / `settings.set` with `clock.h12` and `power.unlinked_off_s`; a change made on the keyboard arrives as the `settings_device` notification (clock contract K2) |

The default is all computers. Scope belongs to a setting, not to the app.

## The control

A 32 px **pill in the page header**, at the right, on every page with scoped settings (Appearance, Display &
Sleep). A click opens a menu with two items:

| Item | Caption |
|---|---|
| All computers | The shared value, for every computer without its own |
| <Computer name> only ("Studio Mac only") | Only while the keyboard is connected to <Computer name> |

The current item has a check in `color.accent`. The pill shows the computer glyph, the current item's words and a
chevron.

Pages whose changes are always per computer (Quick Actions; Plugins, where turning a plugin on and its settings are
per computer while the package is shared) show a **fixed pill** in the same place, "<Computer name> only", with no
chevron and no fill. It is not a button; hovering it shows "Quick Actions are always per computer." or, on Plugins,
"Turning plugins on, and their settings, apply to <Computer name> only."

A page with a scope control can also hold settings that are always per computer (Appearance: Home screen, Media,
Sound). Their panels carry the same fixed pill at the right of the panel head, so the header pill plainly does not
cover them; hovering it shows "Home screen settings are per computer, except 12 or 24 hour time."

Settings kept on the keyboard itself (12 or 24 hour time on Appearance, Without a computer on Display & Sleep) are
the same with every computer and with none, so no view changes them. They carry the pill **"This keyboard"** where a
scope note would sit: at the right of the panel head when the whole panel is the keyboard's (Display & Sleep:
Without a computer), or in the row's end slot, before the control, when one row of a panel is (Appearance: the Clock
row of the per-computer Home screen panel).

| Part | Look |
|---|---|
| Pill | a plain [Status pill](../components/desktop/status-pill.md): 24 high, `color.surface-2` fill, 1 px rim `color.line`, "This keyboard" in `color.text-2`, `type.desktop-caption`, `weight.medium`; no dot, no glyph |
| Tooltip | "Kept on the keyboard, the same with every computer." (the pill is focusable only for it) |
| States | none: not a control, no hover, press or menu; it does not change with the view, and neither does the value it marks |

It is a status pill rather than the scope control's fixed pill: in a row it reads as a label beside the control, not
as a second control, and on Display & Sleep it stands where the other panels carry their scope notes, which are status
pills too. It needs no CSS of its own.

Rules:

* The scope control sits in the page header, never inside a panel, so it clearly covers the page. Only the fixed pill
  may sit in a panel head, to mark a per-computer panel on a scoped page, and the "This keyboard" pill, to mark a
  setting kept on the keyboard.
* It is a **view**: choosing an item changes only which value the page shows and edits. Nothing is applied when the
  view changes.
* Every page opens on "All computers" when the app starts; the choice is then remembered per page while the app runs.
* The computer's name comes from `profile.get` (`name`); with no name, "This computer only".

## What an edit does

The service keeps, per feature, a shared value and this computer's own value, and one **scope in effect** that says
which of the two this computer uses (the contracts call them the global and the `this_computer` slots).

| View | This computer uses | Panel head note | An edit |
|---|---|---|---|
| All computers | the shared value | none | changes the shared value |
| All computers | its own value | uppercase status pill "STUDIO MAC DIFFERS" and a "Show" link that switches the view to "Studio Mac only" | changes the shared value (`"slot": "global"`); this computer keeps its own |
| Studio Mac only | its own value | status pill "Overrides all computers" (`color.accent` text) and a quiet small button "Use all computers" | changes this computer's value; "Use all computers" makes it use the shared value again |
| Studio Mac only | the shared value | "Same as all computers" in `color.muted` | the first edit gives this computer its own value, starting from the shared one |

The note names this computer because in v1 a computer knows only its own override, not other computers'. It never
counts computers. Notes sit at the right of the panel head of every panel the setting covers. Where several panels
share one scope (Display & Sleep: Brightness, Sleep and Screen protection; Appearance: Theme and Wallpaper) their
pills always agree, and the action that goes with them ("Show", "Use all computers") sits once, on the first of
those panels.

Mapping to the contracts (power shown; theme is the same with `theme.set`, wallpapers with `imaging.add`, `remove`
and `set`):

| Action | Call |
|---|---|
| Edit while this computer uses the value the view shows | `power.set_policy` `{"policy": <changed keys>}` |
| Edit in "All computers" while this computer uses its own value | `power.set_policy` `{"policy": <changed keys>, "slot": "global"}` |
| First edit in "<Computer> only" while it uses the shared value | `power.set_policy` `{"policy": <changed keys>, "scope": "this_computer"}` |
| Use all computers | `power.set_policy` `{"policy": {}, "scope": "global"}` |

The switch between the two (without editing a value) is on the Computers page, in the "What is shared" table, one
segmented control per scope: Theme (the wallpaper row reads "Same as the theme") and Display & Sleep (brightness,
sleep and screen protection) ([Computers](../screens/desktop/computers.md)).

## The shared value while this computer uses its own

`power.get {"slot": "global"}`, `theme.get {"slot": "global"}` and `imaging.get {"slot": "global"}` read the shared
value without changing the scope in effect, and `power.set_policy`, `theme.set` and `imaging.*` with `"slot":
"global"` write it (the gaps1 contract's row 7, the imaging contract). So the "All computers" view of an overridden
setting shows and edits the shared value, under the "STUDIO MAC DIFFERS" note. The app sends `slot` only when the
service reported `slot` (power, imaging) or `slots` (theme); with an older service it shows the interim form: the
panel keeps its head and the note with "Show", and its rows are replaced by one line in `color.text-2`: "Studio Mac
uses its own settings, so the shared ones are not shown here."

The this-computer slot starts as a copy of the shared one for every scoped setting (theme, power with brightness,
wallpapers).

## On the keyboard

The keyboard has no scope control. A change made on the keyboard (theme, brightness) applies at once and is
reported to the MASS80 service, which writes it to the scope in effect for that setting on the connected computer:
this computer's own value if it uses one, otherwise the shared value. The service stays the source of truth; if it
answers with a different value, the keyboard follows it. Sleep now and Keep awake are temporary power overrides, not
stored settings, so they have no scope.

The keyboard's own settings (24-hour time, Screen off without a computer) are the exception: the keyboard is their
source of truth. A change made on it is stored there and reported to a linked computer, whose service only
acknowledges it; the app's control follows the `settings_device` notification in place. A change made in the app is
written to the keyboard at once with `settings.set` and needs the keyboard connected.

## Do and don't

* Do show the scope in words, never as an icon alone.
* Do keep one scope control per page header.
* Don't apply anything when the view changes.
* Don't hide a value that differs. A user must always be able to see that this computer has its own.
* Don't use `color.error` or `color.warn` for a value that differs; it is information, not a problem.
* Don't give a setting kept on the keyboard a scope note or a place under the scope control; mark it "This keyboard".

## Open points

* Turning a plugin on and its settings per computer need a contract; today `plugins.enable` and `plugins.disable`
  change the keyboard for every computer.
