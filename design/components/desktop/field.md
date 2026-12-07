# Field

## Purpose

Text entry and choice in one shape: text field, search field, select, inline edit and multi-line text, with their
label, hint and error line. Values that are ids, paths, commands or numbers use the mono face.

## Anatomy

| Part | Position and size (px) | Colour | Type |
|---|---|---|---|
| Label (stacked) | above the field, 16 high, 8 below it (`space.2`) | `color.muted` | `type.desktop-caption`, `weight.medium` |
| Label (form grid, theme editor) | a 112 px column, 16 gap to the field, vertically centred, 20 high | `color.text-2` | `type.desktop-body`, `weight.regular` |
| Box | width from the layout (min 96); 32 high (`size.desktop-control`); padding 0 12, gap 8; corners `radius.desktop-control` | `color.surface-2`, 1 px rim `color.line` | |
| Value | one line, cut with an ellipsis when not focused | `color.text` | `type.desktop-body`; Geist Mono for ids, paths, commands, numbers |
| Placeholder | same place | `color.muted` | same |
| Leading glyph (search: `search`) | 16 x 16 | `color.muted` | |
| End slot | right-aligned, gap 8: `chev` 14 (select), `pencil` 14 (inline edit), a unit, the palette sample (theme editor) | `color.muted` | `type.desktop-body` |
| Hint | 8 below the box (`space.2`), wraps | `color.muted` | `type.desktop-caption` |
| Error line | replaces the hint | `color.error` | `type.desktop-caption` |
| Multi-line box | as the box, at least 72 high (3 lines), padding 6 12, grows to 8 lines then scrolls | as the box | as the value |

Kinds: **text** (Label, Name), **search** (leading glyph, placeholder "Search 2,356 icons or drop an image"),
**select** (a button that looks like a field and opens a [Menu](menu.md); value plus chevron), **inline edit**
(Computers "Name": a text field with the pencil in the end slot, saved on commit), **multi-line** (Quick Actions
"Type text" and command arguments, mono).

## Tokens used

`color.surface`, `color.surface-2`, `color.raise`, `color.line`, `color.text`, `color.text-2`, `color.muted`,
`color.off`, `color.accent`, `color.error`, `radius.desktop-control`, `size.desktop-control`, `space.2`, `space.3`,
`space.4`, `type.desktop-body`, `type.desktop-caption`, `weight.regular`, `weight.medium`, `motion.desktop-hover`,
`motion.desktop-ease-enter`, `motion.desktop-ease-leave`.

## States

| State | What changes | Tokens |
|---|---|---|
| Default | as above | |
| Hover | rim text-2; the fill does not change (exception to the hover ladder: typed text keeps its ground) | `color.text-2` |
| Focused (any input) | rim accent; caret in text | `color.accent` |
| Focus-visible | rim accent plus the 2 px accent ring, 2 px gap, corners `radius.desktop-control` + 2 | `color.accent` |
| Select pressed | fill raise | `color.raise` |
| Select open | rim text-2; menu shown, current option checked | `color.text-2` |
| Disabled | fill surface, rim line, value and glyphs off; no hover | `color.surface`, `color.line`, `color.off` |
| Error | rim error; the error line replaces the hint | `color.error` |
| Saving (inline edit) | the hint reads "Saving…"; the field stays editable | `color.muted` |
| Saved | the hint returns; no extra mark | |
| Loading (select options) | the menu shows one row "Loading…" in muted | `color.muted` |

## Behaviour

* Keyboard: each field is one tab stop. Text and search: standard editing; Escape in a search field clears it when
  it has text, else does nothing. Select: Enter, Space, Down or Up opens the menu on the current option; Up and
  Down move; typing a letter jumps; Enter chooses; Escape closes without change; Tab closes.
* Commit: text and inline edit commit on Enter or when focus leaves; Escape restores the last saved value. In a
  dialog, Enter in a field activates the dialog's primary button. Multi-line: Enter adds a line; Cmd+Enter (macOS)
  or Ctrl+Enter (Windows) commits.
* Search results update 150 ms after the last keystroke; no button is needed.
* Validation: checked on commit and on submit, not while the first value is typed; once shown, an error clears as
  soon as the value becomes valid. A server error naming the key (`-32602` with `data.key`) puts its message on the
  field for that key. Message form: what is needed, one sentence: "Enter a name.", "Use 1 to 48 characters.",
  "That path does not exist.", "Must be 5 s to 24 h."
* Select menus: width = the field's width (at least 160), 4 below the field, flipping above when there is no room.
* Hit area: the whole box (32 high), plus the label in stacked and grid forms.
* Rim colours change over `motion.desktop-hover`; instant with reduced motion.

## Accessibility

* Every field has a visible label tied with `for`/`id` (form grid included); the hint and the error line are its
  `aria-describedby`; an error sets `aria-invalid="true"` and is announced politely.
* Search: `role="searchbox"`, named by its label or placeholder text ("Search icons").
* Select: a button with `aria-haspopup="listbox"`, options `role="option"` with `aria-selected`. Heard: "Action,
  Press a hotkey, pop-up button".
* Inline edit: the pencil is decorative (`aria-hidden`); the field is named "Name".
* Contrast: value `color.text` and placeholder `color.muted` on `color.surface-2` are validated.

## Variants by theme switch

| Switch | Effect |
|---|---|
| `radius` | box corners 3/8/12 |
| `typeface` | Geist values and labels in Geist or Alexandria; mono values stay Geist Mono |
| `tile-style`, `bar-style` | none |

## Do / Don't

* Do use mono for anything the user might copy exactly (paths, commands, ids, numbers).
* Do keep labels above fields, except in the theme editor's form grid.
* Don't use a placeholder as the only label.
* Don't block typing while saving; show "Saving…" in the hint.

## Reference

`quick-actions` (text, search, select, label, key caps row), `theme-editor` (form grid labels, select with palette
sample), `computers` (inline edit with pencil, hint), `appearance` (select "Rotate", 176 wide), `quick-actions`
toolbar ("Grid" select 96 wide, mono).
