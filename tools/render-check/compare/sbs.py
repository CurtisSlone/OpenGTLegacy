# sbs.py OUT A B [C]: pictures of the same height side by side (8 px gaps), plain PNG I/O (no PIL)
import sys, zlib, struct
def read(p):
    d = open(p, 'rb').read(); assert d[:8] == b'\x89PNG\r\n\x1a\n'
    i = 8; idat = b''; w = h = 0
    while i < len(d):
        n, t = struct.unpack('>I4s', d[i:i+8]); c = d[i+8:i+8+n]; i += 12 + n
        if t == b'IHDR':
            w, h, bd, ct = struct.unpack('>IIBB', c[:10]); assert bd == 8 and ct in (2, 6); bpp = 3 if ct == 2 else 4
        elif t == b'IDAT': idat += c
    raw = zlib.decompress(idat); stride = w * bpp; rows = []; prev = bytearray(stride); o = 0
    for y in range(h):
        f = raw[o]; line = bytearray(raw[o+1:o+1+stride]); o += 1 + stride
        for x in range(stride):
            a = line[x-bpp] if x >= bpp else 0; b = prev[x]; c = prev[x-bpp] if x >= bpp else 0
            if f == 1: line[x] = (line[x] + a) & 255
            elif f == 2: line[x] = (line[x] + b) & 255
            elif f == 3: line[x] = (line[x] + (a + b) // 2) & 255
            elif f == 4:
                pa, pb, pc = abs(b - c), abs(a - c), abs(a + b - 2 * c)
                line[x] = (line[x] + (a if pa <= pb and pa <= pc else b if pb <= pc else c)) & 255
        rows.append(bytes(line if bpp == 3 else b''.join(bytes(line[k:k+3]) for k in range(0, stride, 4)))); prev = line
    return w, h, rows
out = sys.argv[1]; ims = [read(p) for p in sys.argv[2:]]
h = max(i[1] for i in ims); gap = b'\x14' * 24
raw = b''
for y in range(h):
    row = gap.join(i[2][y] if y < i[1] else b'\x00' * (3 * i[0]) for i in ims)
    raw += b'\x00' + row
W = sum(i[0] for i in ims) + 8 * (len(ims) - 1)
def chunk(t, c): return struct.pack('>I', len(c)) + t + c + struct.pack('>I', zlib.crc32(t + c) & 0xffffffff)
open(out, 'wb').write(b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('>IIBBBBB', W, h, 8, 2, 0, 0, 0)) + chunk(b'IDAT', zlib.compress(raw, 6)) + chunk(b'IEND', b''))
