"""[MIKADO] T141: makes the Burroughs menu's "Exit Game" button for Shin Megami
Tensei IV from the user's own files: the game's camp command table, sprite list
and command atlas (read from the .3ds, or the translation's when it has them),
and the HD pack's picture of the atlas. See docs/EXIT.md.

    python -I make_exit.py <rom.3ds> <hd pack folder or -> <translation folder or -> <out folder>

Writes, in <out>:

- romfs/camp/CampComTable.tbb: the command table with an Exit Game command
  (action 0x36, overrides/exit.c) on the Burroughs page, after Play Log, its
  conditions Play Log's, its help line in the table's language;
- romfs/tex/commandmenu.ttd: the sprite list with four sprites after the
  game's 770: the icon and the label, plain and highlighted (the ids
  overrides/exit.c gives for the action);
- romfs/tex/stex/commandmenu/menu_icon001.stex: the atlas with them drawn in
  a corner nothing uses: the icon is Save's with its arrow pointing right, the
  labels are made of letters of the atlas's own labels;
- textures/: the atlas at the HD pack's size, the same drawn over its HD
  picture, named by the new atlas's hash (a texture pack layer);
- made.txt: what it was made from, for the launcher.

The port's runtime lays romfs/ over the game and loads textures/ as a texture
pack (zakuro-core mods.rs, loader.rs). Everything it writes is derived from the
game and the packs: never put it in the repository.
"""
import struct
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
import cityhash  # noqa: E402
import make_icons  # noqa: E402
import smt4_romfs  # noqa: E402

TITLE = "00040000000E5C00"
EXIT_ACTION = 0x36  # overrides/exit.c EXIT_ACTION
BURROUGHS = 9  # the camp page the Burroughs commands are on
PLAY_LOG = 0x29
RECORDS = 0x302  # the game's sprites in commandmenu.ttd; overrides/exit.c's EXIT_ICON is the first after them
RECORDS_AT = 0x22E0
# where the new sprites go in the atlas: a corner no sprite and no translation uses
ICON_AT, SMALL_AT, BIG_AT = (148, 4), (148, 32), (148, 48)
# the game's sprites they're made from: Save's icon (plain, highlighted) and label (small, big)
SAVE_ICON, SAVE_ICON_LIT, SAVE_LABEL, SAVE_LABEL_LIT = 0x49, 0x74, 0x9F, 0xCA

# the label in each language, as pieces of the atlas's own labels: (small sprite, big sprite, the word they show,
# first letter, last letter + 1), " " a space
EDIT, EXPENDABLE, GUN, TALK, ITEM = (0x113, 0x114, "Edit"), (0x7D, 0xA8, "Expendable"), (0x86, 0xB1, "Gun"), \
    (0xA4, 0xCF, "Talk"), (0x7C, 0xA7, "Item")
# the PT-BR translation's labels
MIDO, SALVAR, CARREGAR, REG_JOGO = (0x97, 0xC2, "Mido"), (0x9F, 0xCA, "Salvar"), (0xA0, 0xCB, "Carregar"), \
    (0xA3, 0xCE, "Reg. Jogo")
LANGUAGES = {
    "en": {
        "name": "Exit Game",
        "help": "Close the game.",
        "label": [(*EDIT, 0, 1), (*EXPENDABLE, 1, 2), (*EDIT, 2, 4), " ",
                  (*GUN, 0, 1), (*TALK, 1, 2), (*ITEM, 3, 4), (*ITEM, 2, 3)],
    },
    "pt": {
        "name": "Sair do Jogo",
        "help": "Fechar o jogo.",
        "label": [(*SALVAR, 0, 2), (*MIDO, 1, 2), (*CARREGAR, 2, 3), " ", (*MIDO, 2, 4), " ", (*REG_JOGO, 5, 9)],
    },
}


# ---- the game's files

def translation_title(folder):
    """a translation's folder laid out as a Luma3DS mod, with its romfs/, as the port's runtime finds it"""
    folder = Path(folder)
    if (folder / "romfs").is_dir():
        return folder
    for path in sorted(folder.rglob("*")):
        if path.is_dir() and path.name.upper() == TITLE:
            return path
    return None


def read_files(rom, title, paths):
    """the files, the translation's where it has them, else the game's"""
    out = {}
    if title:
        for path in paths:
            file = title / "romfs" / path
            if file.is_file():
                out[path] = file.read_bytes()
    missing = [p for p in paths if p not in out]
    if missing:
        fs = smt4_romfs.RomFs(rom)
        for path, at, size in fs.walk():
            if path in missing:
                out[path] = fs.read(at, size)
    for path in paths:
        assert path in out, f"{path} isn't in the game"
    return out


def language(table):
    """the command table's language, by its Save command's help line"""
    size = struct.unpack_from("<I", table, 0x14)[0]
    for i in range(size // 100):
        e = table[0x20 + i * 100:0x20 + (i + 1) * 100]
        if e[0] == 0x25 and e[1] == BURROUGHS:
            text = e[4:0x54].split(b"\0")[0]
            return "pt" if text.startswith(b"Salvar") else "en"
    return "en"


def with_command(table, help_line):
    """CampComTable with the Exit Game command, a copy of Play Log's: one table of 100-byte entries (the action, the
    page it's on, the page it opens, flags, the help line at 4, conditions from 0x54)"""
    assert table[:4] == b"TBCR" and table[0x10:0x14] == b"TBL1"
    size = struct.unpack_from("<I", table, 0x14)[0]
    body = bytearray(table[0x20:0x20 + size])
    entries = [body[i * 100:(i + 1) * 100] for i in range(size // 100)]
    if any(e[0] == EXIT_ACTION for e in entries):
        return bytes(table)
    play_log = next(e for e in entries if e[0] == PLAY_LOG and e[1] == BURROUGHS)
    entry = bytearray(play_log)
    entry[0] = EXIT_ACTION
    entry[4:0x54] = help_line.encode("latin-1").ljust(0x50, b"\0")[:0x50]
    body += entry
    out = bytearray(table[:0x20]) + body
    struct.pack_into("<I", out, 0x14, len(body))
    while len(out) % 16:
        out += b"\0"
    return bytes(out)


def record(ttd, i):
    return list(struct.unpack_from("<10h", ttd, RECORDS_AT + i * 20))


def with_sprites(ttd):
    """commandmenu.ttd with the four sprites after the game's: records of 20 bytes (u, v, width, height, offsets and
    the rest as the sprite they're made from), then the texture list and the names, which move down"""
    count, textures, names = (struct.unpack_from("<I", ttd, at)[0] for at in (0x20, 0x24, 0x2C))
    assert count == RECORDS and textures == RECORDS_AT + count * 20, "not the commandmenu.ttd this was made for"
    new = b""
    for source, (x, y) in [(SAVE_ICON, ICON_AT), (SAVE_LABEL, SMALL_AT), (SAVE_ICON_LIT, ICON_AT), (SAVE_LABEL_LIT, BIG_AT)]:
        r = record(ttd, source)
        r[0], r[1] = x, y
        new += struct.pack("<10h", *r)
    out = bytearray(ttd[:textures]) + new + ttd[textures:]
    struct.pack_into("<I", out, 0x20, count + 4)
    struct.pack_into("<I", out, 0x24, textures + len(new))
    struct.pack_into("<I", out, 0x2C, names + len(new))
    return bytes(out)


# ---- pictures: RGBA rows, (w, h, bytearray)

class Picture:
    def __init__(self, w, h, px=None):
        self.w, self.h = w, h
        self.px = bytearray(px) if px is not None else bytearray(w * h * 4)

    def get(self, x, y):
        o = (y * self.w + x) * 4
        return self.px[o:o + 4]

    def put(self, x, y, rgba):
        o = (y * self.w + x) * 4
        self.px[o:o + 4] = bytes(rgba)

    def crop(self, x0, y0, w, h):
        out = Picture(w, h)
        for y in range(h):
            o = ((y0 + y) * self.w + x0) * 4
            out.px[y * w * 4:(y + 1) * w * 4] = self.px[o:o + w * 4]
        return out

    def paste(self, other, x0, y0):
        for y in range(other.h):
            o = ((y0 + y) * self.w + x0) * 4
            self.px[o:o + other.w * 4] = other.px[y * other.w * 4:(y + 1) * other.w * 4]


def scale_x(pic, width):
    """the picture squeezed or stretched to a width, by area (colour weighted by alpha)"""
    out = Picture(width, pic.h)
    ratio = pic.w / width
    for x in range(width):
        a0, a1 = x * ratio, (x + 1) * ratio
        cols = []
        c = int(a0)
        while c < a1 and c < pic.w:
            cover = min(a1, c + 1) - max(a0, c)
            cols.append((c, cover))
            c += 1
        for y in range(pic.h):
            acc = [0.0, 0.0, 0.0, 0.0]
            for c, cover in cols:
                r, g, b, a = pic.get(c, y)
                acc[0] += r * a * cover
                acc[1] += g * a * cover
                acc[2] += b * a * cover
                acc[3] += a * cover
            total = sum(cover for _, cover in cols) or 1
            alpha = acc[3] / total
            rgb = [acc[i] / acc[3] if acc[3] else 0 for i in range(3)]
            out.put(x, y, [int(round(v)) for v in rgb] + [int(round(alpha))])
    return out


# a space between words in a label, in the console's pixels
SPACE = 4
# how wide a letter is, against an average one, for cutting a word into its letters
NARROW, SLIM, WIDE = set("iIl.,:;!|'"), set("tfrjJ1 "), set("mwMW")


def shrink(pic, factor):
    """the picture a factor smaller, each pixel the average of the ones it covers (colour weighted by alpha)"""
    out = Picture(pic.w // factor, pic.h // factor)
    for y in range(out.h):
        for x in range(out.w):
            acc = [0, 0, 0, 0]
            for yy in range(y * factor, (y + 1) * factor):
                for xx in range(x * factor, (x + 1) * factor):
                    r, g, b, a = pic.get(xx, yy)
                    acc[0] += r * a
                    acc[1] += g * a
                    acc[2] += b * a
                    acc[3] += a
            n = factor * factor
            out.put(x, y, [acc[i] // acc[3] if acc[3] else 0 for i in range(3)] + [acc[3] // n])
    return out


def letters(pic, text):
    """the column ranges of a word's letters (text, the word the label shows): the cuts between them where its letters'
    white is least (their dark shadow or outline touches, in squeezed words their white too), the letters about as
    wide as letters of their kind, the first from and the last to the word's ink"""
    def white(x):
        total = 0
        for y in range(pic.h):
            r, g, b, a = pic.get(x, y)
            if r > 150:
                total += a * (r - 150)
        return total
    ink = [x for x in range(pic.w) if any(pic.get(x, y)[3] > 24 for y in range(pic.h))]
    left, right = ink[0], ink[-1] + 1
    mass = [white(x) for x in range(pic.w)]
    top = max(mass) or 1
    weights = [0.45 if c in NARROW else 0.7 if c in SLIM else 1.45 if c in WIDE else 1.0 for c in text]
    unit = (right - left) / sum(weights)
    n = len(text)
    # best[k][x]: the least cost of the first k letters ending at column x
    inf = float("inf")
    best = [[inf] * (right + 1) for _ in range(n + 1)]
    back = [[0] * (right + 1) for _ in range(n + 1)]
    best[0][left] = 0.0
    for k in range(1, n + 1):
        want = weights[k - 1] * unit
        for x in range(left + 1, right + 1):
            if k == n and x != right:
                continue
            cut = 0.0 if x == right else 6.0 * mass[x] / top
            for p in range(left, x):
                if best[k - 1][p] == inf:
                    continue
                cost = best[k - 1][p] + cut + ((x - p - want) / max(unit, 1)) ** 2
                if cost < best[k][x]:
                    best[k][x], back[k][x] = cost, p
    cuts = [right]
    for k in range(n, 0, -1):
        cuts.append(back[k][cuts[-1]])
    cuts.reverse()
    return [(cuts[i], cuts[i + 1]) for i in range(n)]


def whiteness(p):
    """how much a pixel is letter (white), 0..1"""
    r, g, b, a = p
    return a / 255 * max(0.0, min(1.0, (r - 70) / 150))


def baseline(pic):
    """the row the letters stand on: the lowest with much of the white (descenders have little)"""
    rows = [sum(whiteness(pic.get(x, y)) for x in range(pic.w)) for y in range(pic.h)]
    top = max(rows) or 1
    return max((y for y in range(pic.h) if rows[y] > 0.3 * top), default=pic.h - 1)


def shifted(pic, dy):
    out = Picture(pic.w, pic.h)
    for y in range(pic.h):
        if 0 <= y - dy < pic.h:
            o = (y - dy) * pic.w * 4
            out.px[y * pic.w * 4:(y + 1) * pic.w * 4] = pic.px[o:o + pic.w * 4]
    return out


def outlined(pic, radius):
    """the letters (the white) with a black outline drawn again around them, as wide as the big labels', so the
    pieces' outlines meet without seams"""
    w, h = pic.w, pic.h
    white = [[whiteness(pic.get(x, y)) for x in range(w)] for y in range(h)]
    disk = [(dx, dy) for dy in range(-radius, radius + 1) for dx in range(-radius, radius + 1) if dx * dx + dy * dy <= radius * radius + radius]
    out = Picture(w, h)
    for y in range(h):
        for x in range(w):
            edge = 0.0
            for dx, dy in disk:
                xx, yy = x + dx, y + dy
                if 0 <= xx < w and 0 <= yy < h and white[yy][xx] > edge:
                    edge = white[yy][xx]
                    if edge >= 1.0:
                        break
            wv = white[y][x]
            c = int(255 * wv)
            out.put(x, y, (c, c, c, int(255 * max(wv, edge))))
    return out


def label(atlas, hd, scale, ttd, pieces, big):
    """a label made of letters of other labels, at the atlas's size and at the HD picture's, fit to the label's box"""
    box = record(ttd, SAVE_LABEL_LIT if big else SAVE_LABEL)
    tw, th = box[2], box[3]
    strips, hd_strips = [], []
    for piece in pieces:
        if piece == " ":
            strips.append(Picture(SPACE, th))
            hd_strips.append(Picture(SPACE * scale, th * scale))
            continue
        small_id, big_id, text, first, last = piece
        r = record(ttd, big_id if big else small_id)
        # each size cut on its own: the HD pack redrew the letters, a column or so from where they are
        word = atlas.crop(r[0], r[1], r[2], r[3])
        cuts = letters(word, text)
        lo, hi = cuts[first][0], cuts[last - 1][1]
        strips.append(word.crop(lo, 0, hi - lo, th))
        hd_word = hd.crop(r[0] * scale, r[1] * scale, r[2] * scale, r[3] * scale)
        hd_cuts = letters(hd_word, text)
        lo, hi = hd_cuts[first][0], hd_cuts[last - 1][1]
        hd_strips.append(hd_word.crop(lo, 0, hi - lo, th * scale))

    def join(parts, h):
        # the words the pieces come from stand a pixel or so apart: each on the first's baseline
        lines = [baseline(p) for p in parts if p.w > 3 * (h // th)]
        target = lines[0] if lines else h - 1
        out = Picture(sum(p.w for p in parts), h)
        x = 0
        for p in parts:
            out.paste(shifted(p, target - baseline(p)) if p.w > 3 * (h // th) else p, x, 0)
            x += p.w
        return out
    line = join(strips, th)
    hd_line = join(hd_strips, th * scale)
    if big:
        # the outline drawn again round the joined letters: 2 of the console's pixels, as the big labels'
        hd_line = outlined(hd_line, 2 * scale)
    # squeezed to the box when it's wider, as the game squeezes its long labels, and centred
    if line.w > tw:
        line = scale_x(line, tw)
        hd_line = scale_x(hd_line, tw * scale)
    out = Picture(tw, th)
    out.paste(line, (tw - line.w) // 2, 0)
    hd_out = Picture(tw * scale, th * scale)
    hd_out.paste(hd_line, (tw * scale - hd_line.w) // 2, 0)
    return out, hd_out


def icon(atlas, scale, ttd):
    """Save's icon (an arrow down over a platform) with its arrow turned to point right: the arrow, above the
    platform, mirrored about its box's diagonal (its tail, faded, goes to the left), about the box's centre"""
    r = record(ttd, SAVE_ICON)
    pic = atlas.crop(r[0] * scale, r[1] * scale, r[2] * scale, r[3] * scale)
    # the arrow: the ink above the first empty row under it
    rows = [any(pic.get(x, y)[3] > 24 for x in range(pic.w)) for y in range(pic.h)]
    top = rows.index(True)
    gap = next(y for y in range(top, pic.h) if not rows[y])
    cols = [x for x in range(pic.w) if any(pic.get(x, y)[3] > 24 for y in range(top, gap))]
    x0, x1 = cols[0], cols[-1] + 1
    bw, bh = x1 - x0, gap - top
    arrow = pic.crop(x0, top, bw, bh)
    out = Picture(pic.w, pic.h, pic.px)
    for y in range(top, gap):
        for x in range(pic.w):
            out.put(x, y, (0, 0, 0, 0))
    cx2, cy2 = x0 + x1, top + gap  # twice the centre
    nx0, ny0 = (cx2 - bh) // 2, (cy2 - bw) // 2
    for y in range(bh):
        for x in range(bw):
            px, py = nx0 + y, ny0 + x
            if 0 <= px < out.w and 0 <= py < out.h:
                out.put(px, py, arrow.get(x, y))
    return out


# ---- the atlas file

def put_la8(data, w, x0, y0, pic):
    """pic's pixels into LA8 PICA200 tiled texels (alpha, luminance), at x0, y0"""
    for y in range(pic.h):
        for x in range(pic.w):
            X, Y = x0 + x, y0 + y
            tile = (Y // 8 * (w // 8) + X // 8) * 64
            i = tile + smt4_romfs.morton(X % 8, Y % 8)
            r, g, b, a = pic.get(x, y)
            data[i * 2] = a
            data[i * 2 + 1] = max(r, g, b)


def stex_with(stex, data):
    """the STEX file with other texels, header as it was"""
    raw = smt4_romfs.lz11(stex) if stex[:1] == b"\x11" else stex
    offset = struct.unpack_from("<I", raw, 0x20)[0]
    return raw[:offset] + bytes(data) + raw[offset + len(data):]


def hd_picture(hd_dirs, name_hash, w, h):
    """the picture of a texture of this size and hash in the packs, any _mip0 or not"""
    key = f"tex1_{w}x{h}_{name_hash:016X}".lower()
    for folder in hd_dirs:
        for path in Path(folder).rglob("tex1_*.png"):
            if "_".join(path.name.lower().split("_")[:3]) == key:
                return path
    return None


def main():
    rom, hd, translation, out = sys.argv[1:5]
    out = Path(out)
    title = translation_title(translation) if translation != "-" else None
    paths = ["camp/CampComTable.tbb", "tex/commandmenu.ttd", "tex/stex/commandmenu/menu_icon001.stex"]
    files = read_files(rom, title, paths)
    lang = language(files[paths[0]])
    text = LANGUAGES[lang]
    print(f"language: {lang}, the button: {text['name']}")

    ttd = files[paths[1]]
    stex = files[paths[2]]
    fmt, w, h, data = smt4_romfs.parse_stex(stex)
    assert fmt == "la8" and (w, h) == (512, 256), f"menu_icon001 is {fmt} {w}x{h}"
    atlas = Picture(w, h, smt4_romfs.decode(fmt, w, h, data))
    old_hash = cityhash.cityhash64(cityhash.citra_rows_la8(data, w, h))
    # the HD picture: the translation's (the port made it over the HD pack), else the HD pack's
    dirs = ([Path(translation) / "port" / "textures"] if title else []) + ([Path(hd)] if hd != "-" else [])
    path = hd_picture(dirs, old_hash, w, h)
    if path:
        hw, hh, hpx = make_icons.read_png(path)
        hd_atlas = Picture(hw, hh, hpx)
        scale = hw // w
        print(f"HD: {path.name}, {scale}x")
    else:
        scale = 4
        hd_atlas = Picture(w * scale, h * scale)
        for y in range(h * scale):
            for x in range(w * scale):
                hd_atlas.put(x, y, atlas.get(x // scale, y // scale))
        print("HD: none, the atlas scaled")

    # the icon and the labels, at both sizes: the console's the HD ones made smaller, when there's an HD picture
    # (the console's letters are too few pixels wide to cut squeezed words into), else cut from the console's own
    small, hd_small = label(atlas, hd_atlas, scale, ttd, text["label"], False)
    big, hd_big = label(atlas, hd_atlas, scale, ttd, text["label"], True)
    new_icon = icon(atlas, 1, ttd)
    hd_icon = icon(hd_atlas, scale, ttd)
    if path:
        small, big, new_icon = shrink(hd_small, scale), shrink(hd_big, scale), shrink(hd_icon, scale)
    data = bytearray(data)
    for pic, (x, y) in [(new_icon, ICON_AT), (small, SMALL_AT), (big, BIG_AT)]:
        put_la8(data, w, x, y, pic)
        atlas.paste(pic, x, y)
    for pic, (x, y) in [(hd_icon, ICON_AT), (hd_small, SMALL_AT), (hd_big, BIG_AT)]:
        hd_atlas.paste(pic, x * scale, y * scale)

    romfs = out / "romfs"
    for path, content in [(paths[0], with_command(files[paths[0]], text["help"])), (paths[1], with_sprites(ttd)),
                          (paths[2], stex_with(stex, data))]:
        target = romfs / path
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(content)
    new_hash = cityhash.cityhash64(cityhash.citra_rows_la8(bytes(data), w, h))
    textures = out / "textures"
    textures.mkdir(parents=True, exist_ok=True)
    for old in textures.glob("tex1_*.png"):
        old.unlink()
    smt4_romfs.png(textures / f"tex1_{w}x{h}_{new_hash:016X}_5_mip0.png", hd_atlas.w, hd_atlas.h, bytes(hd_atlas.px))
    # previews of what it drew, to look at
    smt4_romfs.png(out / "preview.png", 48, 64, bytes(atlas.crop(144, 0, 48, 64).px))
    smt4_romfs.png(out / "preview_hd.png", 48 * scale, 64 * scale, bytes(hd_atlas.crop(144 * scale, 0, 48 * scale, 64 * scale).px))
    (out / "made.txt").write_text(f"language={lang}\ntranslation={Path(translation).name if title else ''}\n", encoding="utf8")
    print(f"done: {out}")


if __name__ == "__main__":
    main()
