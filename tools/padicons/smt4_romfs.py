"""[MIKADO] T042: reads Shin Megami Tensei IV's RomFS straight from the user's
decrypted .3ds, and its .stex textures (Atlus header over a PICA200 tiled
texture, see docs/ASSETS.md). Standard library only.

    python -I smt4_romfs.py list <rom.3ds> [substring]
    python -I smt4_romfs.py stex <rom.3ds> <substring> <out folder>

Everything it writes is derived from the game: keep it out of the repository.
"""
import struct
import sys
import zlib
from pathlib import Path

MEDIA = 0x200


class RomFs:
    def __init__(self, path):
        self.f = open(path, "rb")
        h = self.read(0, 0x200)
        ncch = struct.unpack_from("<I", h, 0x120)[0] * MEDIA if h[0x100:0x104] == b"NCSD" else 0
        n = self.read(ncch, 0x200)
        assert n[0x100:0x104] == b"NCCH", "no NCCH partition"
        romfs = ncch + struct.unpack_from("<I", n, 0x1B0)[0] * MEDIA
        ivfc = self.read(romfs, 0x60)
        assert ivfc[:4] == b"IVFC", "no RomFS (encrypted dump?)"
        master = struct.unpack_from("<I", ivfc, 8)[0]
        self.l3 = romfs + (0x60 + master + 0xFFF) // 0x1000 * 0x1000
        hdr = struct.unpack("<10I", self.read(self.l3, 0x28))
        _, _, _, dmo, dms, _, _, fmo, fms, self.fdo = hdr
        self.dirs = self.read(self.l3 + dmo, dms)
        self.files = self.read(self.l3 + fmo, fms)

    def read(self, at, n):
        self.f.seek(at)
        return self.f.read(n)

    def walk(self, d=0, prefix=""):
        parent, sib, child, first, nxt, nl = struct.unpack_from("<6I", self.dirs, d)
        name = self.dirs[d + 0x18:d + 0x18 + nl].decode("utf-16le")
        path = f"{prefix}{name}/" if d else ""
        f = first
        while f != 0xFFFFFFFF:
            _, fsib, off, size, _, fnl = struct.unpack_from("<IIQQII", self.files, f)
            fname = self.files[f + 0x20:f + 0x20 + fnl].decode("utf-16le")
            yield path + fname, self.l3 + self.fdo + off, size
            f = fsib
        c = child
        while c != 0xFFFFFFFF:
            yield from self.walk(c, path)
            c = struct.unpack_from("<I", self.dirs, c + 4)[0]


def lz11(data):
    """Nintendo's LZ11, what .cmp files are"""
    assert data[0] == 0x11
    size = int.from_bytes(data[1:4], "little")
    i = 4
    if size == 0:
        size = int.from_bytes(data[4:8], "little")
        i = 8
    out = bytearray()
    while len(out) < size:
        flags = data[i]
        i += 1
        for bit in range(7, -1, -1):
            if len(out) >= size:
                break
            if not flags >> bit & 1:
                out.append(data[i])
                i += 1
                continue
            b0 = data[i]
            ind = b0 >> 4
            if ind == 0:
                length = (((b0 & 15) << 4) | (data[i + 1] >> 4)) + 0x11
                disp = ((data[i + 1] & 15) << 8 | data[i + 2]) + 1
                i += 3
            elif ind == 1:
                length = (((b0 & 15) << 12) | (data[i + 1] << 4) | (data[i + 2] >> 4)) + 0x111
                disp = ((data[i + 2] & 15) << 8 | data[i + 3]) + 1
                i += 4
            else:
                length = ind + 1
                disp = ((b0 & 15) << 8 | data[i + 1]) + 1
                i += 2
            for _ in range(length):
                out.append(out[-disp])
    return bytes(out)


# (GL type, GL format) -> (name, bits per pixel)
FORMATS = {
    (0x1401, 0x6752): ("rgba8", 32), (0x1401, 0x6754): ("rgb8", 24), (0x8034, 0x6752): ("rgba5551", 16),
    (0x8363, 0x6754): ("rgb565", 16), (0x8033, 0x6752): ("rgba4", 16), (0x1401, 0x6758): ("la8", 16),
    (0x1401, 0x6757): ("l8", 8), (0x1401, 0x6756): ("a8", 8), (0x6760, 0x6758): ("la4", 8),
    (0x6761, 0x6757): ("l4", 4), (0x6761, 0x6756): ("a4", 4), (0x0000, 0x675A): ("etc1", 4),
    (0x0000, 0x675B): ("etc1a4", 8),
}
# the PICA200's number for each, as Citra names its pack files
PICA = {"rgba8": 0, "rgb8": 1, "rgba5551": 2, "rgb565": 3, "rgba4": 4, "la8": 5, "hilo8": 6, "l8": 7, "a8": 8,
        "la4": 9, "l4": 10, "a4": 11, "etc1": 12, "etc1a4": 13}


def parse_stex(data):
    if data[:1] == b"\x11":
        data = lz11(data)
    assert data[:4] == b"STEX", "not an STEX"
    _, _, target, w, h, gltype, glformat, size, offset = struct.unpack_from("<4sIIIIIIII", data, 0)
    name, bpp = FORMATS.get((gltype, glformat), FORMATS.get((0, glformat), (None, 0)))
    if name is None:
        raise ValueError(f"unknown format {gltype:#x}/{glformat:#x}")
    need = w * h * bpp // 8
    return name, w, h, data[offset:offset + need]


def morton(x, y):
    return (x & 1) | (y & 1) << 1 | (x & 2) << 1 | (y & 2) << 2 | (x & 4) << 2 | (y & 4) << 3


ETC = [[2, 8], [5, 17], [9, 29], [13, 42], [18, 60], [24, 80], [33, 106], [47, 183]]


def etc1_block(word):
    diff = word >> 33 & 1
    flip = word >> 32 & 1
    cols = []
    for second in (0, 1):
        if diff:
            base = []
            for sh in (59, 51, 43):
                v = word >> sh & 31
                d = (word >> (sh - 3) & 7)
                d = d - 8 if d >= 4 else d
                v = (v + d if second else v) & 0xFF
                base.append((v << 3 | v >> 2) & 0xFF)
        else:
            below = 4 if second else 0
            base = [((word >> (sh - below)) & 15) * 17 for sh in (60, 52, 44)]
        small, large = ETC[word >> (34 if second else 37) & 7]
        cols.append([[max(0, min(255, c + m)) for c in base] for m in (small, large, -small, -large)])
    out = [[None] * 4 for _ in range(4)]
    for x in range(4):
        for y in range(4):
            t = 4 * x + y
            half = (y >= 2) if flip else (x >= 2)
            pick = (word >> (16 + t) & 1) << 1 | (word >> t & 1)
            out[y][x] = cols[half][pick]
    return out


def decode(fmt, w, h, data):
    """RGBA8 rows from the top"""
    px = bytearray(w * h * 4)

    def put(x, y, rgba):
        o = (y * w + x) * 4
        px[o:o + 4] = bytes(rgba)

    if fmt.startswith("etc1"):
        alpha = fmt == "etc1a4"
        bs = 16 if alpha else 8
        for i in range(len(data) // bs):
            tile, inside = divmod(i, 4)
            tx, ty = tile % (w // 8) * 8, tile // (w // 8) * 8
            bx, by = tx + inside % 2 * 4, ty + inside // 2 * 4
            blk = data[i * bs:(i + 1) * bs]
            a = int.from_bytes(blk[:8], "little") if alpha else (1 << 64) - 1
            word = int.from_bytes(blk[-8:], "little")
            rgb = etc1_block(word)
            for x in range(4):
                for y in range(4):
                    put(bx + x, by + y, rgb[y][x] + [((a >> (4 * (4 * x + y))) & 15) * 17])
        return bytes(px)
    bpp = {"rgba8": 4, "rgb8": 3, "rgba5551": 2, "rgb565": 2, "rgba4": 2, "la8": 2, "l8": 1, "a8": 1, "la4": 1}.get(fmt)
    for ty in range(0, h, 8):
        for tx in range(0, w, 8):
            tile = (ty // 8 * (w // 8) + tx // 8) * 64
            for y in range(8):
                for x in range(8):
                    i = tile + morton(x, y)
                    if fmt in ("l4", "a4"):
                        n = data[i // 2] >> (4 * (i & 1)) & 15
                        c = n * 17
                        put(tx + x, ty + y, [c, c, c, 255] if fmt == "l4" else [0, 0, 0, c])
                        continue
                    t = data[i * bpp:(i + 1) * bpp]
                    if fmt == "rgba8":
                        rgba = [t[3], t[2], t[1], t[0]]
                    elif fmt == "rgb8":
                        rgba = [t[2], t[1], t[0], 255]
                    elif fmt in ("rgba5551", "rgb565", "rgba4"):
                        v = t[0] | t[1] << 8
                        if fmt == "rgba5551":
                            rgba = [(v >> 11 & 31) * 255 // 31, (v >> 6 & 31) * 255 // 31, (v >> 1 & 31) * 255 // 31, 255 * (v & 1)]
                        elif fmt == "rgb565":
                            rgba = [(v >> 11 & 31) * 255 // 31, (v >> 5 & 63) * 255 // 63, (v & 31) * 255 // 31, 255]
                        else:
                            rgba = [(v >> 12 & 15) * 17, (v >> 8 & 15) * 17, (v >> 4 & 15) * 17, (v & 15) * 17]
                    elif fmt == "la8":
                        rgba = [t[1], t[1], t[1], t[0]]
                    elif fmt == "l8":
                        rgba = [t[0], t[0], t[0], 255]
                    elif fmt == "a8":
                        rgba = [0, 0, 0, t[0]]
                    else:  # la4
                        l, a = (t[0] >> 4) * 17, (t[0] & 15) * 17
                        rgba = [l, l, l, a]
                    put(tx + x, ty + y, rgba)
    return bytes(px)


def png(path, w, h, rgba):
    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data) & 0xFFFFFFFF)
    rows = b"".join(b"\0" + rgba[y * w * 4:(y + 1) * w * 4] for y in range(h))
    Path(path).write_bytes(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 6, 0, 0, 0))
                           + chunk(b"IDAT", zlib.compress(rows, 6)) + chunk(b"IEND", b""))


def main():
    cmd, rom = sys.argv[1], sys.argv[2]
    fs = RomFs(rom)
    if cmd == "list":
        sub = sys.argv[3].lower() if len(sys.argv) > 3 else ""
        for path, _, size in fs.walk():
            if sub in path.lower():
                print(size, path)
    elif cmd == "stex":
        sub, out = sys.argv[3].lower(), Path(sys.argv[4])
        out.mkdir(parents=True, exist_ok=True)
        for path, at, size in fs.walk():
            if sub in path.lower() and path.lower().endswith((".stex", ".cmp")):
                try:
                    fmt, w, h, data = parse_stex(fs.read(at, size))
                except (AssertionError, ValueError) as e:
                    print("skip", path, e)
                    continue
                name = path.replace("/", "__")
                png(out / f"{name}.png", w, h, decode(fmt, w, h, data))
                print(f"{path}: {w}x{h} {fmt}")


if __name__ == "__main__":
    main()
