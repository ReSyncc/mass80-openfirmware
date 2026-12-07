Fixtures of the imaging contract (`../README.md`, `../ipc.md`); every lane's tests load them relative to the repo
root. Byte strings and hashes are lowercase hex text. Every JSON file here is **generated** by `gen_fixtures.py` (pure
Python with cbor2, the repo's `.venv`), which is also the reference implementation of the pipeline's exact steps:

    .venv/bin/python docs/contracts/imaging/fixtures/gen_fixtures.py          # write
    .venv/bin/python docs/contracts/imaging/fixtures/gen_fixtures.py --check  # compare

Pipeline (`../README.md` "The image pipeline"):

| file | content |
|---|---|
| `pipeline_dither.json` | an 8 x 4 picture (`rgb888`, rows of a red, green, blue and grey ramp between RGB565 levels) and its RGB565 words with the ordered dither (`dither`) and with the nearest snap (`nearest`), row by row; `m80i_dither_hex` the fmt 0 file of the dithered words |
| `pipeline_legible.json` | `cases`: a light 8 x 8 picture (`bright`) and a dark one with one white pixel (`dark`), the check region (`[x, y, w, h]`, here the whole picture), the chosen `k`, `y98` (rounded to 1e-9), `contrast` (rounded to 1e-6) and the dithered words. `dark` passes at K = 60 although its one white pixel (1.6 % of the region) is brighter than the limit: the brightest 2 % are ignored |

The image file format itself is tested with the theme contract's `docs/contracts/theme/fixtures/image_fmt*.json`.

Theme section with wallpaper keys (`../README.md` "The theme section keys"; the theme contract's "Profile section"):

| file | content |
|---|---|
| `section_theme_wp.json` | `section_graphite` plus `wp` = two example hashes (SHA-256 of the texts `m80 imaging example wallpaper A` / `B`) and `wp_rotate_s` 3600: `cbor_hex` (canonical; key order `c`, `v`, `id`, `sw`, `wp`, `scheme`, `wp_rotate_s`) and `decoded` |
| `section_theme_wp_single.json` | the same with one entry and rotation 0: no `wp_rotate_s` key |

IPC (`{"params": object | null, "result": object}`, or `{"params", "error": {"code", "message", "data"}}`; the
notification file is the params of one `imaging` notification). One story: the global scope is active; the list is the
starter `contour` and a picture "Lake at dusk", rotating hourly; the person adds a cropped JPEG "Field", reorders,
switches to this computer's own wallpapers. Hashes are examples (SHA-256 of `m80 imaging example <name>`): a picture's
`id` is the first 16 hex digits of its hash; service tests compare `sha256` (and therefore picture ids) for shape
only, since real values depend on the pipeline's output.

| file | method |
|---|---|
| `ipc_imaging_get.json` | `imaging.get` |
| `ipc_imaging_get_default.json` | `imaging.get` with a never-written slot and a theme whose `default-wallpaper` is `orbit` (`default` true) |
| `ipc_imaging_inspect.json` | `imaging.inspect` of a 4032 x 3024 JPEG: a 448 x 336 preview (a real flat-colour PNG) |
| `ipc_imaging_add.json` | `imaging.add` of that JPEG with a 3024 square crop |
| `ipc_imaging_add_starter.json` | `imaging.add {"starter": "orbit"}` |
| `ipc_imaging_add_error_unsupported.json` | a TIFF → `-32602`, `reason` `unsupported` |
| `ipc_imaging_add_error_crop.json` | a crop leaving the picture → `-32602`, `reason` `outside` |
| `ipc_imaging_remove.json` | `imaging.remove` of the lake picture |
| `ipc_imaging_set.json` | `imaging.set` reordering and rotating every 10 minutes |
| `ipc_imaging_set_scope.json` | `imaging.set {"scope": "this_computer", "rotate_s": 0}`: the global list copied into this computer's slot, rotation off |
| `ipc_imaging_set_error_unknown.json` | an unknown id → `-32602`, `data.key` `wallpapers[1]` |
| `ipc_imaging_get_slot.json` | `imaging.get {"slot": "global"}` while this computer uses its own wallpapers (`scope` `this_computer`, `slot` `global`) |
| `ipc_imaging_set_slot.json` | `imaging.set {"slot": "global", "wallpapers": ["fold"]}`: the shared list changes, the scope does not (no section change, no notification) |
| `ipc_imaging_set_slot_error.json` | `slot` with `scope` → `-32602`, `data.key` `slot` |
| `ipc_imaging_image.json` | `imaging.image` of `contour` at 128 (a real flat-colour PNG) |
| `ipc_imaging_notification.json` | the `imaging` notification after `ipc_imaging_set.json` |
