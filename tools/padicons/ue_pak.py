"""[MIKADO] T040: reads the button pictures out of an Unreal Engine 4 .pak.

The Xbox / PlayStation button packs the user supplies (third-party, from
GameBanana, CC BY-NC-ND, never in this repository) were made for an Unreal
Engine game: each holds a few Texture2D assets (`icon_button_s32` ... `s48`,
`msg_window_01`, ...) stored uncompressed as PF_B8G8R8A8. This reads the
pak's index (footer magic 0x5A6F12E1), inflates each entry's zlib blocks,
undoes the Switch's block-linear layout (the packs are Switch-cooked) and
writes every BGRA8 mip-0 picture as a PNG. Standard library only.

    python -I ue_pak.py <pack.pak> <out folder>
"""
import struct
import sys
import zlib
from pathlib import Path

MAGIC = 0x5A6F12E1
# the packs were cooked for the Switch, whose textures are block-linear
SWIZZLED = True


def png(path, width, height, rgba):
    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data) & 0xFFFFFFFF)
    rows = b"".join(b"\x00" + rgba[y * width * 4:(y + 1) * width * 4] for y in range(height))
    data = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0))
    data += chunk(b"IDAT", zlib.compress(rows, 9)) + chunk(b"IEND", b"")
    Path(path).write_bytes(data)


class Reader:
    def __init__(self, data, at=0):
        self.data, self.at = data, at

    def take(self, fmt):
        values = struct.unpack_from("<" + fmt, self.data, self.at)
        self.at += struct.calcsize("<" + fmt)
        return values if len(values) > 1 else values[0]

    def fstring(self):
        n = self.take("i")
        if n == 0:
            return ""
        if n < 0:  # UTF-16
            raw = self.data[self.at:self.at - n * 2]
            self.at += -n * 2
            return raw.decode("utf-16le").rstrip("\0")
        raw = self.data[self.at:self.at + n]
        self.at += n
        return raw.decode("latin1").rstrip("\0")


def entries(pak):
    magic, version, index_at, index_size = struct.unpack_from("<IiQQ", pak, len(pak) - 44)
    if magic != MAGIC:
        raise SystemExit("not an Unreal Engine 4 .pak (no footer)")
    if version > 4:
        raise SystemExit(f"pak version {version} is newer than this reader knows (3-4)")
    r = Reader(pak, index_at)
    mount = r.fstring()
    for _ in range(r.take("i")):
        name = r.fstring()
        offset, size, usize, method = r.take("qqqi")
        r.at += 20  # hash
        blocks = []
        if method:
            blocks = [r.take("qq") for _ in range(r.take("i"))]
        r.take("B")  # encrypted
        r.take("I")  # block size
        yield mount + name, offset, size, usize, method, blocks


def read_entry(pak, offset, size, usize, method, blocks):
    # each entry starts with a copy of its record
    if not method:
        start = offset + 53
        return pak[start:start + size]
    out = bytearray()
    for start, end in blocks:
        # block offsets are absolute in version 3, relative to the entry later
        a, b = (start, end) if start >= offset else (offset + start, offset + end)
        out += zlib.decompress(pak[a:b])
    return bytes(out[:usize])


def block_height(height):
    """the Tegra X1's default block height for a texture this tall, in GOBs"""
    gobs = (height + 7) // 8
    bh = 1
    while bh < 16 and bh < gobs:
        bh *= 2
    return bh


def deswizzle(data, width, height, bpp=4, bh=None):
    """a Switch-cooked texture is block-linear: 64-byte x 8-row GOBs stacked
    block_height high. This turns it back into plain rows."""
    bh = bh or block_height(height)
    row = width * bpp
    gobs_x = (row + 63) // 64
    out = bytearray(row * height)
    for y in range(height):
        base_y = (y // (8 * bh)) * 512 * bh * gobs_x + ((y % (8 * bh)) // 8) * 512 + ((y % 8) // 2) * 64 + (y % 2) * 16
        dst = y * row
        for x in range(0, row, 16):
            src = base_y + (x // 64) * 512 * bh + ((x % 64) // 32) * 256 + ((x % 32) // 16) * 32
            out[dst + x:dst + x + 16] = data[src:src + 16]
    return bytes(out)


def pictures(asset):
    """every PF_B8G8R8A8 mip 0 in a cooked texture: SizeX, SizeY, slices,
    then the format string, then the mips, each a bulk data record (flags,
    count, size on disk, offset) followed by its bytes"""
    tag = struct.pack("<i", 12) + b"PF_B8G8R8A8\0"
    at = 0
    while (at := asset.find(tag, at)) >= 0:
        width, height = struct.unpack_from("<ii", asset, at - 12)
        size = width * height * 4
        if 0 < width <= 8192 and 0 < height <= 8192:
            look = asset.find(struct.pack("<ii", size, size), at, at + 256)
            if look >= 0:
                start = look + 8 + 8  # count, size on disk, offset (8)
                bgra = asset[start:start + size]
                if len(bgra) == size:
                    if SWIZZLED:
                        bgra = deswizzle(bgra, width, height)
                    rgba = bytearray(bgra)
                    rgba[0::4], rgba[2::4] = bgra[2::4], bgra[0::4]
                    yield width, height, bytes(rgba)
        at += len(tag)


def main():
    pak = Path(sys.argv[1]).read_bytes()
    out = Path(sys.argv[2])
    out.mkdir(parents=True, exist_ok=True)
    assets = {}
    for name, *entry in entries(pak):
        assets[name] = read_entry(pak, *entry)
    for name in sorted(assets):
        if not name.endswith((".uasset", ".uexp")):
            continue
        whole = assets[name]
        if name.endswith(".uasset"):
            whole += assets.get(name[:-7] + ".uexp", b"") + assets.get(name[:-7] + ".ubulk", b"")
        elif name[:-5] + ".uasset" in assets:
            continue
        stem = Path(name).stem
        for i, (w, h, rgba) in enumerate(pictures(whole)):
            target = out / (f"{stem}.png" if i == 0 else f"{stem}_{i}.png")
            png(target, w, h, rgba)
            print(f"{target.name}: {w}x{h}")
    print(f"{len(assets)} files in the pak")


if __name__ == "__main__":
    main()
