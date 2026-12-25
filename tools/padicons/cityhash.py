"""[MIKADO] T042: CityHash64 (v1.1, what Citra and Zakuro name texture pack
pictures by) and Citra's legacy texture layout for the hash: rows from the
bottom, LA8 and the formats after RGBA4 decoded to RGBA8. Standard library.
"""
import struct

M = (1 << 64) - 1
K0, K1, K2 = 0xC3A5C85C97CB3127, 0xB492B66FBE98F273, 0x9AE16A3B2F90404F
KMUL = 0x9DDFEA08EB382D69


def f64(s, i):
    return struct.unpack_from("<Q", s, i)[0]


def f32(s, i):
    return struct.unpack_from("<I", s, i)[0]


def rot(v, s):
    return v if s == 0 else ((v >> s) | (v << (64 - s))) & M


def smix(v):
    return v ^ (v >> 47)


def h16(u, v, mul=KMUL):
    a = ((u ^ v) * mul) & M
    a ^= a >> 47
    b = ((v ^ a) * mul) & M
    b ^= b >> 47
    return (b * mul) & M


def bswap(v):
    return int.from_bytes(v.to_bytes(8, "little"), "big")


def len0to16(s, n):
    if n >= 8:
        mul = (K2 + n * 2) & M
        a = (f64(s, 0) + K2) & M
        b = f64(s, n - 8)
        c = (rot(b, 37) * mul + a) & M
        d = ((rot(a, 25) + b) * mul) & M
        return h16(c, d, mul)
    if n >= 4:
        mul = (K2 + n * 2) & M
        a = f32(s, 0)
        return h16((n + (a << 3)) & M, f32(s, n - 4), mul)
    if n > 0:
        a, b, c = s[0], s[n >> 1], s[n - 1]
        y = (a + (b << 8)) & 0xFFFFFFFF
        z = (n + (c << 2)) & 0xFFFFFFFF
        return (smix(((y * K2) ^ (z * K0)) & M) * K2) & M
    return K2


def len17to32(s, n):
    mul = (K2 + n * 2) & M
    a = (f64(s, 0) * K1) & M
    b = f64(s, 8)
    c = (f64(s, n - 8) * mul) & M
    d = (f64(s, n - 16) * K2) & M
    return h16((rot((a + b) & M, 43) + rot(c, 30) + d) & M, (a + rot((b + K2) & M, 18) + c) & M, mul)


def len33to64(s, n):
    mul = (K2 + n * 2) & M
    a = (f64(s, 0) * K2) & M
    b = f64(s, 8)
    c = f64(s, n - 24)
    d = f64(s, n - 32)
    e = (f64(s, 16) * K2) & M
    f = (f64(s, 24) * 9) & M
    g = f64(s, n - 8)
    h = (f64(s, n - 16) * mul) & M
    u = (rot((a + g) & M, 43) + (rot(b, 30) + c) * 9) & M
    v = (((a + g) ^ d) + f + 1) & M
    w = (bswap(((u + v) * mul) & M) + h) & M
    x = (rot((e + f) & M, 42) + c) & M
    y = ((bswap(((v + w) * mul) & M) + g) * mul) & M
    z = (e + f + c) & M
    a = (bswap(((x + z) * mul + y) & M) + b) & M
    b = (smix(((z + a) * mul + d + h) & M) * mul) & M
    return (b + x) & M


def weak(s, i, a, b):
    w, x, y, z = f64(s, i), f64(s, i + 8), f64(s, i + 16), f64(s, i + 24)
    a = (a + w) & M
    b = rot((b + a + z) & M, 21)
    c = a
    a = (a + x + y) & M
    b = (b + rot(a, 44)) & M
    return (a + z) & M, (b + c) & M


def cityhash64(s):
    n = len(s)
    if n <= 16:
        return len0to16(s, n)
    if n <= 32:
        return len17to32(s, n)
    if n <= 64:
        return len33to64(s, n)
    x = f64(s, n - 40)
    y = (f64(s, n - 16) + f64(s, n - 56)) & M
    z = h16((f64(s, n - 48) + n) & M, f64(s, n - 24))
    v = weak(s, n - 64, n, z)
    w = weak(s, n - 32, (y + K1) & M, x)
    x = (x * K1 + f64(s, 0)) & M
    left = (n - 1) & ~63
    i = 0
    while True:
        x = (rot((x + y + v[0] + f64(s, i + 8)) & M, 37) * K1) & M
        y = (rot((y + v[1] + f64(s, i + 48)) & M, 42) * K1) & M
        x ^= w[1]
        y = (y + v[0] + f64(s, i + 40)) & M
        z = (rot((z + w[0]) & M, 33) * K1) & M
        v = weak(s, i, (v[1] * K1) & M, (x + w[0]) & M)
        w = weak(s, i + 32, (z + w[1]) & M, (y + f64(s, i + 16)) & M)
        z, x = x, z
        i += 64
        left -= 64
        if left == 0:
            break
    return h16((h16(v[0], w[0]) + smix(y) * K1 + z) & M, (h16(v[1], w[1]) + x) & M)


def morton(x, y):
    return (x & 1) | (y & 1) << 1 | (x & 2) << 1 | (y & 2) << 2 | (x & 4) << 2 | (y & 4) << 3


PLACES = [None] * 64
for _y in range(8):
    for _x in range(8):
        PLACES[morton(_x, _y)] = (_x, _y)


def citra_rows_la8(data, w, h):
    """LA8 laid out as Citra uploaded it: RGBA8 rows from the bottom"""
    out = bytearray(w * h * 4)
    for tile in range(w * h // 64):
        left, top = tile % (w // 8) * 8, tile // (w // 8) * 8
        start = (h - 1 - top) * w + left
        for k, (x, y) in enumerate(PLACES):
            a, i = data[(tile * 64 + k) * 2], data[(tile * 64 + k) * 2 + 1]
            o = (start - y * w + x) * 4
            out[o:o + 4] = bytes((i, i, i, a))
    return bytes(out)


def citra_rows_rgba4(data, w, h):
    """RGBA4 laid out as Citra uploaded it: its two bytes a pixel, rows from the bottom"""
    out = bytearray(w * h * 2)
    for tile in range(w * h // 64):
        left, top = tile % (w // 8) * 8, tile // (w // 8) * 8
        start = (h - 1 - top) * w + left
        for k, (x, y) in enumerate(PLACES):
            o = (start - y * w + x) * 2
            out[o:o + 2] = data[(tile * 64 + k) * 2:(tile * 64 + k) * 2 + 2]
    return bytes(out)


# the formats the button textures come in: how Citra laid them out for the
# hash, and the number it gave the format in a picture's name
FORMATS = {"la8": (citra_rows_la8, 5), "rgba4": (citra_rows_rgba4, 4)}


def picture_name(fmt, data, w, h):
    """what a texture pack's picture of a texture is called"""
    rows, number = FORMATS[fmt]
    return f"tex1_{w}x{h}_{cityhash64(rows(data, w, h)):016X}_{number}_mip0.png"


if __name__ == "__main__":
    # CityHash64 v1.1 reference values
    assert cityhash64(b"") == 0x9AE16A3B2F90404F
    print("ok", hex(cityhash64(b"hello")), hex(cityhash64(bytes(range(256)) * 3)))
