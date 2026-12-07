#!/usr/bin/env python3
"""Build a FAT32 SD-card image for the emulator from a host directory.
usage: mksdcard.py <src_dir> <out.img> [size_mb=512]"""
import sys, os
from pyfatfs.PyFat import PyFat
from pyfatfs.PyFatFS import PyFatFS
src, out = sys.argv[1], sys.argv[2]
size = int(sys.argv[3]) * 1024 * 1024 if len(sys.argv) > 3 else 512 * 1024 * 1024
with open(out, 'wb') as f: f.truncate(size)
pf = PyFat(); pf.mkfs(out, fat_type=PyFat.FAT_TYPE_FAT32, size=size, label='MASS80'); pf.close()
fs = PyFatFS(out)
n = 0
for root, dirs, files in os.walk(src):
    rel = os.path.relpath(root, src)
    base = '/' if rel == '.' else '/' + rel.replace(os.sep, '/')
    for d in dirs:
        if not d.startswith('.'): fs.makedirs(base.rstrip('/') + '/' + d, recreate=True)
    for fn in files:
        if fn.startswith('.'): continue
        with open(os.path.join(root, fn), 'rb') as fi: fs.writebytes(base.rstrip('/') + '/' + fn, fi.read()); n += 1
fs.close()
print(f'wrote {out}: {n} files')
