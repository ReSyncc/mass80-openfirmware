"""Writes the small JPEGs the m80-image tests decode (README "Acceptance tests", Service, "Decoding").

Generated, not photographs: flat 8 x 8 blocks of known colours (so the lossy codec returns them almost exactly), in
the four kinds the contract names, and one 2 x 3 picture stored under each EXIF orientation 1-8 so that every file
*displays* the same pixels. Needs Pillow (the repo's .venv). Deterministic for one Pillow / libjpeg version; the files
are checked in, so the tests never need Python.

    .venv/bin/python host/crates/m80-image/tests/data/gen.py
"""
import io
import os

from PIL import Image, ImageOps

HERE = os.path.dirname(os.path.abspath(__file__))

# 16 x 8: two flat 8 x 8 blocks per row of blocks, one block row: red-ish and blue-ish
BLOCKS = [(200, 40, 30), (30, 60, 210)]
# the displayed 2 x 3 picture of the orientation files: six far-apart colours, rows top to bottom
SHOWN = [[(255, 0, 0), (0, 255, 0)],
         [(0, 0, 255), (255, 255, 0)],
         [(255, 0, 255), (0, 0, 0)]]
# the stored picture for each orientation is the displayed one turned the other way
UNDO = {1: None, 2: Image.Transpose.FLIP_LEFT_RIGHT, 3: Image.Transpose.ROTATE_180,
        4: Image.Transpose.FLIP_TOP_BOTTOM, 5: Image.Transpose.TRANSPOSE, 6: Image.Transpose.ROTATE_90,
        7: Image.Transpose.TRANSVERSE, 8: Image.Transpose.ROTATE_270}


def blocks(mode):
    img = Image.new('RGB', (16, 8))
    for i, c in enumerate(BLOCKS):
        img.paste(c, (8 * i, 0, 8 * i + 8, 8))
    return img.convert(mode)


def save(name, img, **kw):
    buf = io.BytesIO()
    img.save(buf, 'JPEG', quality=100, subsampling=0, **kw)
    with open(os.path.join(HERE, name), 'wb') as f:
        f.write(buf.getvalue())
    return buf.getvalue()


def main():
    save('baseline.jpg', blocks('RGB'))
    save('progressive.jpg', blocks('RGB'), progressive=True)
    save('grey.jpg', blocks('L'))
    save('cmyk.jpg', blocks('CMYK'))
    shown = Image.new('RGB', (2, 3))
    for y, row in enumerate(SHOWN):
        for x, c in enumerate(row):
            shown.putpixel((x, y), c)
    for o, undo in UNDO.items():
        stored = shown if undo is None else shown.transpose(undo)
        exif = Image.Exif()
        exif[0x0112] = o
        data = save(f'orient_{o}.jpg', stored, exif=exif.tobytes())
        # check: Pillow shows every file as the same picture
        back = ImageOps.exif_transpose(Image.open(io.BytesIO(data))).convert('RGB')
        assert back.size == (2, 3), (o, back.size)
        for y, row in enumerate(SHOWN):
            for x, c in enumerate(row):
                got = back.getpixel((x, y))
                assert all(abs(a - b) <= 24 for a, b in zip(got, c)), (o, x, y, got, c)


if __name__ == '__main__':
    main()
