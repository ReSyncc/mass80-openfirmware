# Quick Actions icon library

`library.json` is the icon library the service ships (`deck.icons.search`, `deck.icons.preview`, the library icons
rendered to alpha-only bitmaps). Format: `docs/contracts/deck/README.md` "Lanes and ownership".

## Source and licence

| Item | Value |
|---|---|
| Set | **Lucide**, all 2,356 icons of `lucide-static` **1.72.0** (the one version the design fixes, `design/foundations/icons.md`) |
| Source | the npm registry package `lucide-static` (<https://registry.npmjs.org/lucide-static/-/lucide-static-1.72.0.tgz>), upstream <https://github.com/lucide-icons/lucide> |
| Tarball | 7,431,107 bytes, SHA-256 `3d3b3a42e4c5498d2161c86c9f3e97808b0aa3a1b8e54429890b212096902e0c` (the same tarball `design/assets/icons/README.md` records) |
| Licence | ISC, Copyright (c) 2026 Lucide Icons and Contributors, plus the MIT notice (Copyright (c) 2013-present Cole Bemis) for the icons derived from Feather; both in `LICENSE` |
| `LICENSE` | `package/LICENSE` of the tarball, byte for byte, 3,208 bytes, SHA-256 `b495047bd93a9b06913511076f504daba17d5bbeb3e0650f3bb53a4220329c57`; the pack's `notice` is `lucide/LICENSE` |

All icons are Lucide's; none was drawn or altered by this project and no other set is mixed in. The tarball was
fetched with a plain GET of that URL (nothing about this project was sent), unpacked in memory by the build
script, and nothing in it was installed or run.

## Files

| File | What it is |
|---|---|
| `library.json` | 2,356 icons sorted by `id`: `id` `lucide/<slug>`, `name` the slug with spaces (`mic off`, as the contract's `IconInfo` and fixtures), `pack`, `tags` from the package's `tags.json` (304 icons have none: `[]`), `svg` = the package's `icons/<slug>.svg` byte for byte. `suggested`: 30 icons an empty search shows first. 2,040,849 bytes, SHA-256 `24163f8360a0bc1712f8679b9352682784b7ca47b841e71c0a4f27ba8aa69fb2` |
| `LICENSE` | the licence text, shipped with the app's other notices (`host/ui/THIRD-PARTY-NOTICES.md`) |
| `build_library.py` | builds `library.json` from the tarball and checks it |
| `test_build_library.py` | pytest: format, ordering, the 14 icons of `fixtures/library_test.json` and the 71 vendored under `design/assets/icons/lucide/` identical byte for byte, SVG refusals |

## Build and check

    curl -sSfO https://registry.npmjs.org/lucide-static/-/lucide-static-1.72.0.tgz
    python -I host/assets/icons/build_library.py --tarball lucide-static-1.72.0.tgz      # writes library.json, LICENSE
    python -I host/assets/icons/build_library.py --check [--tarball lucide-static-1.72.0.tgz]
    .venv/bin/python -I -m pytest host/assets/icons -q -p no:cacheprovider

The script refuses a tarball whose SHA-256 is not the one above, and refuses any SVG that is not a plain 24 x 24,
2 px stroke, round-capped icon of path, circle, ellipse, rect, line, polyline or polygon elements with
geometry attributes only (no script, style, link, image, entity or foreign attribute). Output is deterministic.
`--check` alone is offline: it verifies the file's structure, ordering, SVGs, LICENSE hash and canonical form;
with `--tarball` it also rebuilds and compares byte for byte.

## Changing the version

Deliberate only: it must move together with `design/assets/icons/` (one version for the whole product). Update
`VERSION`, `TARBALL_SHA256` and `LICENSE_SHA256` in the script, rebuild, update this file.
