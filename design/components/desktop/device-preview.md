# Device preview

## Purpose

The keyboard screen shown inside the app, at reduced size, drawn from the same component specs and tokens as the
firmware. It shows what the keyboard shows; it is never a screenshot taken from the keyboard.

## Anatomy

The keyboard screen is laid out at its true 480 x 480 and scaled with one transform, `scale(size / 480)`, origin top
left. Everything inside scales with it: a 3 px ring is 2.55 px at 408, a `radius.tile` of 18 is 15.3.

| Part | Position and size (px) | Colour | Type |
|---|---|---|---|
| Frame | size x size; corners `radius.desktop-control` (in a theme card `radius.desktop-panel` minus 4: 0, 8, 14); clips its content | | |
| Frame rim | 1 px outline outside the frame (takes no space) | `color.line` | |
| Screen | 480 x 480 root, scaled; drawn per `design/screens/keyboard/` | the previewed theme's own tokens | keyboard type tokens, scaled |
| Caption (optional) | 12 under the frame, full frame width, two ends, gap 12 | `color.muted` | `type.desktop-caption`; the right end in Geist Mono |
| Placeholder | size x size, no content; used while loading or when the screen cannot be drawn | `color.surface-2` | |

| Size | Scale | Where | Mode |
|---|---|---|---|
| 106 | 0.2208 | [Theme card](theme-card.md) | static, the card's own theme |
| 270 | 0.5625 | Appearance, Preview panel | static content, active theme and wallpaper |
| 280 | 0.5833 | Overview, Showing now | live |
| 300 | 0.625 | Theme editor | static content, the theme being edited |
| 408 | 0.85 | Quick Actions, [Tile grid editor](tile-grid-editor.md) | live layout, the page being edited |

## Tokens used

Frame and caption: `color.line`, `color.surface-2`, `color.muted`, `radius.desktop-control`, `radius.desktop-panel`,
`type.desktop-caption`, `weight.regular`, `space.3`. Inside the frame: exactly the tokens listed by the keyboard
screen spec it draws (`design/screens/keyboard/home.md`, `stats.md`, `quick-actions.md`) and their components,
resolved from the previewed theme, plus the on-image set (`image.text`, `image.panel` and the rest) over a wallpaper.

## States

| State | What changes | Tokens |
|---|---|---|
| Static | sample content from the keyboard reference: clock 10:41, date "THURSDAY 12 NOVEMBER", sample stats and buttons; real theme, switches and wallpaper | previewed theme |
| Live | real data the app holds: the current time, the current wallpaper, live stats, the deck layout being edited; repaints when that data changes | active theme |
| Previewing another theme | the screen root carries that theme's colours as `--m80-*` properties and its four `data-*` switches; the frame and caption keep the active theme | |
| Invalid theme being edited | drawn from the resolved theme `theme.validate` returns even when `valid` is false, so the problem is visible | |
| Loading | the placeholder until the theme and, for live previews, the data have arrived; no spinner | `color.surface-2` |
| Cannot draw (a stored theme that fails validation, `ThemeInfo.theme` null) | the placeholder; the owner of the preview says why (theme card: "Needs fixing") | `color.surface-2` |
| No keyboard | no change: themes, wallpapers and layouts come from the service, not the keyboard | |
| Hover, focus-visible, pressed | none: the preview is not interactive (the grid editor adds its own hit areas) | |

## Behaviour

* Not focusable and not a pointer target, except through [Tile grid editor](tile-grid-editor.md).
* The preview is drawn at full brightness, without pixel shift, dimming or the page indicator's hide timer; the page
  indicator is drawn as on a fresh touch.
* Live previews repaint on data change only (stats once per sample, the clock once a minute), never on a timer of
  their own.
* The app draws Home in the preview because no contract reports which page the keyboard is showing.
* Live button states (on, badge, progress) are not exposed over IPC; until they are, live grid previews draw every
  button in its resting look (toggles off, no badge, no progress).
* Media on Home has no contract; live previews show Home without the media widget until one exists.
* `prefers-reduced-motion: reduce`: nothing moves inside a preview anyway.

## Accessibility

* A standalone preview is `role="img"` with a name that says what it shows: "Keyboard screen preview: Home, Graphite
  theme". A theme card's preview is `aria-hidden="true"`, since the card is named.
* The keyboard tokens inside pass their own validation; the frame rim is decorative.

## Variants by theme switch

| Switch | Effect |
|---|---|
| `tile-style`, `bar-style`, `radius`, `typeface` | inside the frame, exactly as on the keyboard for the previewed theme |
| `radius` | frame corners through `radius.desktop-control` (or `radius.desktop-panel` minus 4 in a theme card) of the active theme |

## Do / Don't

* Do draw the preview from the keyboard component specs so it changes when they change.
* Do keep one scale transform on a 480 px root; never lay the screen out at the preview size.
* Don't show data the keyboard would not show (no hover values, no extra labels inside the frame).
* Don't fake live data in a live preview; show what is known and leave the rest in its absent form.

## Reference

`overview` (280, live), `appearance` (270 and 106), `theme-editor` (300, Tide), `quick-actions` (408, in a 450 px column:
408 plus 2 x 20 padding plus 2 x 1 border, so the whole screen shows).
