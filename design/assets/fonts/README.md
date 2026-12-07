# Fonts

Three families, each one variable TrueType file with a single weight axis (`wght` 100 to 900) and its SIL Open
Font License 1.1 text beside it. Only the upright files are vendored; no design uses italics. Files are kept
byte-for-byte as fetched (see `../.gitattributes`); `SHA256SUMS` lists them and the design tests check it.

| File | Family, version | Bytes | SHA-256 |
|---|---|---|---|
| `geist/Geist-Variable.ttf` | Geist, Version 1.800 | 169,056 | `73894e0448cae90a92b6c2f8732b7bb9acb7b94c418bff559dad4a18e1de9659` |
| `geist/OFL.txt` | licence | 4,387 | `1781d2806a07d91c4edf4740b88449fab7d0eadad53f7c351b94cd4d4eb8c00f` |
| `geistmono/GeistMono-Variable.ttf` | Geist Mono, Version 1.701 | 171,948 | `d00e590b8eb3a59acc329b2d044fd143ae935090b7da33199ebee27cc7de8196` |
| `geistmono/OFL.txt` | licence | 4,387 | `1781d2806a07d91c4edf4740b88449fab7d0eadad53f7c351b94cd4d4eb8c00f` |
| `alexandria/Alexandria-Variable.ttf` | Alexandria, Version 5.100 | 332,488 | `db8ae03b62d55a65aa4e04307878df8c00d6e5388e4800635cbe0e22b6411b64` |
| `alexandria/OFL.txt` | licence | 4,483 | `56372aed19c2701f50e6e784110af55bf8796ed51648805324ad1adb0a3860bb` |

## Source

All six files come from the Google Fonts repository, <https://github.com/google/fonts>, fetched at commit
`29b4ec6df2522a8aee279414b78a07910b065874` (main, 2026-11-13). Each file's git blob hash matched the repository's
listing. Raw URLs (the file name on the server has the axis in brackets, `[wght]`, encoded as `%5Bwght%5D`):

* `https://raw.githubusercontent.com/google/fonts/29b4ec6df2522a8aee279414b78a07910b065874/ofl/geist/Geist%5Bwght%5D.ttf`
  and `.../ofl/geist/OFL.txt`
* `https://raw.githubusercontent.com/google/fonts/29b4ec6df2522a8aee279414b78a07910b065874/ofl/geistmono/GeistMono%5Bwght%5D.ttf`
  and `.../ofl/geistmono/OFL.txt`
* `https://raw.githubusercontent.com/google/fonts/29b4ec6df2522a8aee279414b78a07910b065874/ofl/alexandria/Alexandria%5Bwght%5D.ttf`
  and `.../ofl/alexandria/OFL.txt`

| Family | Last google/fonts commit that changed the font file | Upstream (from the family's METADATA.pb) |
|---|---|---|
| Geist | `87a44ad3d4535f7b3a5a715a08e8944f144afd06` (2026-04-09, "Version 1.800 added") | <https://github.com/vercel/geist-font> at `a6d260e6cbc07eafdfad438f33601fe3c38b1e6f`, `fonts/Geist/variable/Geist[wght].ttf` |
| Geist Mono | `9e25e2ba265e5298f70f6182dd4e8a3ebf1b9123` (2026-05-20, "Version 1.701") | <https://github.com/vercel/geist-font> at `77f0563c03009d6c15c6342183fa53b352255b22`, `fonts/GeistMono/variable/GeistMono[wght].ttf` |
| Alexandria | `31738c3f5965574c19b2161e74d54274f9562956` (2022-11-04, "Version 5.100 added") | <https://github.com/Gue3bara/Alexandria> at `4fd1422be3488837c41fbdb84a77350f0f56a734`, `fonts/variable/Alexandria[wght].ttf` |

## Licence

SIL Open Font License 1.1 for all three. Copyright 2024 The Geist Project Authors
(https://github.com/vercel/geist-font) for Geist and Geist Mono; Copyright 2022 The Alexandria Project Authors
(https://github.com/Gue3bara/Alexandria) for Alexandria. The OFL allows bundling, embedding and redistribution
(firmware, app) provided the licence text travels with the fonts and the fonts are not sold on their own. Ship
each `OFL.txt` with the app's other licence notices and in the firmware's notices.

## Who uses which file

| File | Keyboard (bitmap fonts) | Desktop app |
|---|---|---|
| Geist | `type.text-s`, `type.text-m` at 500; `type.clock-l`, `type.clock-s` at 600 (theme switch `typeface` = geist; safe mode and the ambient clock always) | words at `weight.regular`, `weight.medium`, `weight.semibold`, `weight.bold` |
| Geist Mono | `type.mono-s`, `type.mono-m`, `type.num-m`, `type.num-l` at 500 (never substituted) | values, key caps, ids, paths, uppercase labels |
| Alexandria | `type.text-s`, `type.text-m` at 500; `type.clock-l`, `type.clock-s` at 600, when `typeface` = alexandria | words, when `typeface` = alexandria |

## Generating the firmware's bitmap fonts

Use the same method as `firmware/components/ui/fonts/gen_clock_font.py` (Pillow, 4 bpp, LVGL 9 layout), with
three additions:

1. **Weight.** Open the variable file and select the weight by its axis value before rendering anything:

   ```python
   from PIL import ImageFont
   font = ImageFont.truetype('design/assets/fonts/geist/Geist-Variable.ttf', 136)
   font.set_variation_by_axes([600])   # the only axis is wght; 500 = Medium, 600 = SemiBold
   ```

   `set_variation_by_name('SemiBold')` gives the same outlines (500 and 600 are named instances in all three
   files). The weight changes advances too, so measure `getlength` after setting it.
2. **Tabular digits.** Geist's and Alexandria's default digits are proportional (at 136 px Geist's advances run
   from 58 to 93 px). For the Latin-1 text sets (text-s, text-m: digits in running text must keep one advance) pass `features=['tnum']` to both `getlength` and
   `ImageDraw.text`; this needs Pillow built with libraqm (`PIL.features.check('raqm')`). With `tnum` every digit
   has one advance (Geist SemiBold 136: 1358/16 px; Alexandria SemiBold 136: 1523/16 px). Geist Mono's digits are
   equal without it and it has no `tnum` feature. The colon keeps its own, narrower advance in both faces.
   **The clock sets (clock-l, clock-s) are generated WITHOUT `tnum`**: the owner approved proportional clock figures;
   the clock is centred in a fixed 448 px box and the firmware repaints the whole box once a minute.
3. **Soft hyphen.** Geist has no glyph for U+00AD (the only Latin-1 gap in any of the three files). Emit it as an
   empty glyph with zero advance, which is how a soft hyphen renders inside a line.

`python tools/gen_tokens.py --font-budget` measures all twelve keyboard assets this way and checks them against the
budget in `tokens/core.json`; `measured.json` holds the committed result (table in `foundations/type.md`).
