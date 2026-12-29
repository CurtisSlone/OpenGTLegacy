# grid.py OUT COLS SCALE A.png B.png ...: pictures in a grid (row-major), each shrunk by SCALE (box average), 6 px
# gaps; plain PNG I/O (no packages). Missing pictures are left black.
import sys, zlib, struct, os

def read(p):
    d = open(p, 'rb').read(); assert d[:8] == b'\x89PNG\r\n\x1a\n'
    i = 8; idat = b''; w = h = 0; bpp = 3
    while i < len(d):
        n, t = struct.unpack('>I4s', d[i:i+8]); c = d[i+8:i+8+n]; i += 12 + n
        if t == b'IHDR':
            w, h, bd, ct = struct.unpack('>IIBB', c[:10]); assert bd == 8 and ct in (2, 6); bpp = 3 if ct == 2 else 4
        elif t == b'IDAT': idat += c
    raw = zlib.decompress(idat); stride = w * bpp; rows = []; prev = bytearray(stride); o = 0
    for y in range(h):
        f = raw[o]; line = bytearray(raw[o+1:o+1+stride]); o += 1 + stride
        if f == 1:
            for x in range(bpp, stride): line[x] = (line[x] + line[x-bpp]) & 255
        elif f == 2:
            for x in range(stride): line[x] = (line[x] + prev[x]) & 255
        elif f == 3:
            for x in range(stride):
                a = line[x-bpp] if x >= bpp else 0
                line[x] = (line[x] + (a + prev[x]) // 2) & 255
        elif f == 4:
            for x in range(stride):
                a = line[x-bpp] if x >= bpp else 0; b = prev[x]; c = prev[x-bpp] if x >= bpp else 0
                pa, pb, pc = abs(b - c), abs(a - c), abs(a + b - 2 * c)
                line[x] = (line[x] + (a if pa <= pb and pa <= pc else b if pb <= pc else c)) & 255
        rows.append(bytes(line)); prev = line
    return w, h, bpp, rows

def shrink(img, s):
    w, h, bpp, rows = img
    W, H = w // s, h // s
    out = []
    for Y in range(H):
        line = bytearray(W * 3)
        for X in range(W):
            acc = [0, 0, 0]
            for dy in range(s):
                r = rows[Y * s + dy]
                for dx in range(s):
                    k = ((X * s + dx) * bpp)
                    acc[0] += r[k]; acc[1] += r[k+1]; acc[2] += r[k+2]
            n = s * s
            line[X*3:X*3+3] = bytes((acc[0] // n, acc[1] // n, acc[2] // n))
        out.append(bytes(line))
    return W, H, out

out, cols, s = sys.argv[1], int(sys.argv[2]), int(sys.argv[3])
ims = []
for p in sys.argv[4:]:
    ims.append(shrink(read(p), s) if os.path.exists(p) else None)
cw = max(i[0] for i in ims if i); ch = max(i[1] for i in ims if i)
rows_n = (len(ims) + cols - 1) // cols; gap = 6
W = cols * cw + (cols - 1) * gap; H = rows_n * ch + (rows_n - 1) * gap
canvas = [bytearray(b'\x14' * (W * 3)) for _ in range(H)]
for k, im in enumerate(ims):
    if not im: continue
    cx, cy = (k % cols) * (cw + gap), (k // cols) * (ch + gap)
    for y in range(im[1]):
        canvas[cy + y][cx*3:cx*3 + im[0]*3] = im[2][y]
raw = b''.join(b'\x00' + bytes(r) for r in canvas)
def chunk(t, c): return struct.pack('>I', len(c)) + t + c + struct.pack('>I', zlib.crc32(t + c) & 0xffffffff)
open(out, 'wb').write(b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('>IIBBBBB', W, H, 8, 2, 0, 0, 0)) + chunk(b'IDAT', zlib.compress(raw, 6)) + chunk(b'IEND', b''))
