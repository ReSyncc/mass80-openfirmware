# Image background

## Purpose

Home's full-screen wallpaper or album artwork, and the on-image token set that everything drawn over it uses. Only
Home shows an image.

## Anatomy

| Part | Position and size | Colour | Type |
|---|---|---|---|
| Image | 0, 0, 480, 480; a finished RGB565 image from the computer | picture content | |
| No image | 0, 0, 480, 480 | `color.bg` | |

The computer crops the picture to 480 x 480, darkens it (artwork is also blurred), dithers it and checks that
`image.text` reaches 7:1 against it. The keyboard only draws it.

**On-image set.** Anything drawn over an image uses these tokens, not the theme's neutrals:

| Token | Used for |
|---|---|
| `image.text` | clock, media title, stats-strip values, transport glyphs |
| `image.text-2` | date, chip text, artist, media times |
| `image.muted` | media source, stats-strip labels |
| `image.panel` | widget panel fill (46 % opacity) |
| `image.line` | widget panel rim |
| `image.control` | transport previous and next, cover placeholder |
| `image.track` | bar tracks, other page-indicator marks, pressed fill of on-image controls |
| `image.hue-red`, `image.hue-orange`, `image.hue-yellow`, `image.hue-green`, `image.hue-teal`, `image.hue-blue`, `image.hue-purple`, `image.hue-pink` | hue squares and hue-coloured glyphs (fixed hues; the theme's hues are not used on an image) |

Theme tokens that still apply on an image: `color.accent` and `color.on-accent` (play or pause, progress fill,
current page mark), `color.ok` (chip dot). A neutral mark (hue 0) on an image uses `image.text-2`.

## Tokens used

`color.bg`, `color.accent`, `color.on-accent`, `color.ok`, `image.text`, `image.text-2`, `image.muted`,
`image.panel`, `image.line`, `image.control`, `image.track`, `image.hue-red`, `image.hue-orange`,
`image.hue-yellow`, `image.hue-green`, `image.hue-teal`, `image.hue-blue`, `image.hue-purple`, `image.hue-pink`.

## States

| State | What shows | Tokens |
|---|---|---|
| Artwork | while a media widget with artwork shows | on-image set |
| Wallpaper | otherwise, when the user has set one; rotates at the interval the computer set | on-image set |
| No image | no wallpaper and no artwork, or no computer | theme tokens, `color.bg` |
| Dimmed | no change | |

## Behaviour

* Not a control.
* The keyboard never blurs, scales, darkens or cross-fades. A change of image is one full repaint.
* Rotation runs on the keyboard from the list in the theme section; artwork arrives with the media state.
* Pixel shift moves the image with the UI; the strip revealed at the edge is `color.bg`.

## Variants by theme switch

None. The theme supplies only the accent and the bar style of what is drawn over the image.

## Repaint cost

| Change | Area | How often |
|---|---|---|
| New image (track change with artwork, wallpaper rotation, image to no image) | 230,400 px (100 %), one-off full repaint | per track or rotation, never continuously |
| Any box repainted over the image | the box's area; the image under it is redrawn with it | per that component |

## Do / Don't

* Do use the on-image set for every colour drawn over an image.
* Don't use a theme neutral (`color.text`, `color.surface`) over an image.
* Don't fade between images.

## Reference

`home-idle`, `home-media`, `home-two`, `home-transport` (image); `home-noart`, `home-none` (no image).
