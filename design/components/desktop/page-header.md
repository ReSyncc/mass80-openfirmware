# Page header

## Purpose

The top of every page: an optional back control, the page title with one line of description, and the page-wide
controls at the right (scope pill, status pill, the page's main button). Also the toolbar row and breadcrumb under it.

## Anatomy

Content-area coordinates at 1200 x 760 (content x 268 to 1168). Header: flex row, gap 16 (`space.4`), items aligned
to the top.

| Part | Position and size (px) | Colour | Type |
|---|---|---|---|
| Header | 268, 24, 900, at least 56 (`size.desktop-header`) | none | |
| Back control (sub-pages only) | 268, 24, 32 x 32 quiet icon button ([Button](button.md)); `chevl` 20 px; margin-right -4, so the title starts at x 312 | glyph `color.text-2` | |
| Title | x 268 (312 with back), y 24, one line, 32 high | `color.text` | `type.desktop-title` (25/32, tracking -0.5), `weight.bold` |
| Description | under the title, 4 below (`space.1`): y 60, one line, 20 high; cut with an ellipsis | `color.muted` | `type.desktop-body`, `weight.regular` |
| Right group | right edge at 1168, y 24, at least 32 high; gap 12 (`space.3`), items centred | | |
| Right-group items | [Scope control](scope-control.md) pill, [Status pill](status-pill.md) (theme editor "Not saved", y 28), buttons 32 high, the Files storage readout (200 x 36: caption line, 8 gap, bar) | per component | |
| Toolbar row (first body row) | 268, 104, 900, 32; gap 12; a flexible spacer pushes the right part to 1168 | none | |
| Toolbar content | left: [Tabs](tabs.md) (Quick Actions) or the breadcrumb (Files); right: label and select, icon and text buttons | per component | |
| Next body region | 16 below the toolbar (`space.4`): y 152 | | |

Breadcrumb (Files), vertically centred in the toolbar row (y 110, 20 high), gap 4 (`space.1`):

| Part | Position and size (px) | Colour | Type |
|---|---|---|---|
| Root glyph (`sd`, drawn as a drive) | 16 x 16, x 268 | `color.muted` | |
| Ancestor ("SD card") | auto x 20 | `color.text-2` | `type.desktop-body`, `weight.medium` |
| Separator (`chevr`) | 14 x 14 | `color.muted` | |
| Current folder ("pictures") | auto x 20 | `color.text` | `type.desktop-body`, `weight.semibold` |

## Tokens used

`color.text`, `color.text-2`, `color.muted`, `color.surface`, `color.raise`, `color.accent`,
`type.desktop-title`, `type.desktop-body`, `weight.bold`, `weight.regular`, `weight.medium`, `weight.semibold`,
`size.desktop-header`, `size.desktop-control`, `space.1`, `space.3`, `space.4`, `space.6`,
`radius.desktop-control`, `motion.desktop-hover`, `motion.desktop-ease-enter`, `motion.desktop-ease-leave`.

## States

| State | What changes | Tokens |
|---|---|---|
| Default | as above | |
| Long title | stays one line; cut with an ellipsis before the right group; the full title in a tooltip | `color.text` |
| Long description | one line, cut with an ellipsis; the full text in a tooltip on hover | `color.muted` |
| Narrow window | the title block shrinks; the right group never shrinks or wraps | |
| Back control hover / pressed / focus-visible | fill surface (on `color.bg-app`) / raise; glyph text / 2 px accent ring, 2 px gap | `color.surface`, `color.raise`, `color.text`, `color.accent` |
| Breadcrumb ancestor hover | label text, underline | `color.text` |
| Breadcrumb ancestor focus-visible | 2 px accent ring, 2 px gap, corners `radius.desktop-control` + 2 | `color.accent` |
| Breadcrumb too long | the middle ancestors collapse into one "..." item that opens a [Menu](menu.md) of the hidden folders; root and current stay | `color.text-2` |
| Service down, no keyboard | header unchanged; the right group hides controls that need the service (each page spec says which) | |

## Behaviour

* Tab order: back control, then right-group controls left to right, then the toolbar row left to right, then the
  body. Status pills and the storage readout are not tab stops unless they carry a tooltip.
* Back: click, Enter or Space returns to the parent page (theme editor to Appearance). Also Cmd+[ on macOS and
  Alt+Left on Windows. Leaving with unsaved changes follows the page spec.
* Breadcrumb: each ancestor is a button that opens that folder; the current folder is plain text. Enter or Space
  activates; the separator is not a target. Hit area: the label plus 4 px on each side, at least 28 high.
* The header stays in place; the body scrolls under it ([App shell](app-shell.md)), so the scope pill stays in
  view on a long page.
* Hover and press colours: `motion.desktop-hover`, `motion.desktop-ease-enter` in, `motion.desktop-ease-leave` out;
  none with reduced motion.
* At most one accent-filled button in the header and the body together ([Button](button.md)).

## Accessibility

* The title is the page's `h1`; the description is its `aria-describedby`. Screen reader on page entry: "Display &
  Sleep, heading level 1".
* Back control: `aria-label` "Back to <parent page>" and the same tooltip.
* Breadcrumb: `nav` named "Folder path", an ordered list; the current folder has `aria-current="page"`. Heard:
  "SD card, button; pictures, current page".
* Contrast: the description in `color.muted` on `color.bg-app`; `color.bg-app` is within one step of `color.bg`,
  where `color.muted` passes 4.5:1.

## Variants by theme switch

| Switch | Effect |
|---|---|
| `typeface` | title, description and breadcrumb labels in Geist or Alexandria |
| `radius` | back control and focus ring corners only |
| `tile-style`, `bar-style` | none (the storage readout's bar follows `bar-style`, [Bar and storage bar](storage-bar.md)) |

## Do / Don't

* Do keep the description to one line that says what the page is for.
* Do put the scope pill first in the right group, then status, then the page's main button.
* Don't put panel-specific controls in the header.
* Don't wrap the title or move the right group below it.

## Reference

Every page; `theme-editor` (back control, status pill); `appearance`, `display-sleep` (scope pill);
`quick-actions` (fixed pill, toolbar with tabs and select); `files` (storage readout, toolbar with breadcrumb);
`plugins` (primary button).
