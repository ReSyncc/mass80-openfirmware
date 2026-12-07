# Illustrations

Line drawings for the desktop app, in the icon set's manner: 2 px strokes, round caps and joins, no fill but the
keyboard's body. They are original drawings made for this project (not taken or traced from any other work), and
they carry no text.

| File | Shows | Used by |
|---|---|---|
| `usb-unplug.svg` | the right-hand end of the keyboard with its USB-C port; the plug about 56 px clear of the port; between them an arrow pointing right, away from the keyboard | the firmware update's catch, "Unplug the keyboard" (`fw-unplug`) |
| `usb-plug-in.svg` | the same keyboard end; the plug about 20 px from the port; above it an arrow pointing left, into the port | the catch, "Plug the keyboard in" (`fw-plug-in`) |

Canvas 472 x 120 (`viewBox="0 0 472 120"`), shown at 1:1 on a panel filled `color.surface-2` with a 1 px
`color.line` rim and `radius.desktop-control` corners. The keyboard's body runs off the left edge of the canvas and
the cable off the right edge.

## Colours

No colour is written in the files; the app inlines them and colours three classes from the theme's tokens:

| Class | Paints | Token |
|---|---|---|
| `ill-body` | the fill of the keyboard's body | `color.raise` |
| `ill-line` | the stroke of the keyboard's body, the plug and the cable | `color.text-2` |
| `ill-accent` | the stroke of the arrow | `color.accent` |

The keyboard's body carries both `ill-body` and `ill-line`. Opened on their own (or through an `img` element) the
files draw nothing, since no colour is set until the classes are styled. The desktop reference
(`design/reference/desktop/pages.js`) carries the same shapes inline and `desktop.css` styles the classes.

They are decoration (`aria-hidden`): the dialog's title and paragraph say everything.
