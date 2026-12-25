"""[MIKADO] T042: makes the Xbox and PlayStation button icon packs for Shin
Megami Tensei IV from the user's own files: the game's two button textures
(read from the .3ds), the HD pack's version of them when it has one, and
the icons in the Xbox / PlayStation .pak packs (third-party, GameBanana).

The game draws a prompt as a shape (circle, rounded square...) with a small
white letter over it, both tinted. Only the letters change: A, B, X, Y, L, R
become what the controller's button in the same place shows (Nintendo's
positional layout, the way Zakuro maps a controller: 3DS A is the right
button, Xbox B, PlayStation Circle). The pictures are named by the hash
Citra used (rows from the bottom), like the HD pack, so they go over it.

    python -I make_icons.py <rom.3ds> <hd pack folder or -> <Xbox_UI.pak> <PS4_UI.pak> <mods/<tid>/icons folder>
                            [--map a=East,b=South,x=North,y=West,l=LeftTrigger,r=RightTrigger]

--map draws, for each 3DS button, the controller button the player put it
on (the settings file's [pad] names): with x=South the prompts' X shows
Xbox A / PlayStation Cross.

--translation <translation folder> [T130] does the same for the textures a
translation redraws (its romfs/), over the HD pictures the port made of them
(its port/textures/), named by the translated textures' hash.

Writes <out>/xbox and <out>/playstation. Everything it writes is derived
from the game and the packs: never put it in the repository.
"""
import struct
import sys
import zlib
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
import cityhash  # noqa: E402
import smt4_romfs  # noqa: E402
import ue_pak  # noqa: E402

# the letters in the game's textures, (x0, y0, x1, y1) inclusive, measured on
# the v1.0.0 / v1.2.0 RomFS (the update doesn't change them)
TEXTURES = {
    "tex/stex/icon/button_icon.stex": {
        "A": (71, 3, 76, 8), "B": (84, 3, 88, 8), "X": (95, 2, 100, 9), "Y": (107, 2, 113, 9),
        "R": (119, 3, 123, 8), "L": (72, 15, 75, 20),
    },
    "tex/stex/buttonhelp/button_help.stex": {
        "A": (207, 87, 212, 92), "B": (220, 87, 224, 92), "L": (244, 87, 247, 92),
        "X": (207, 98, 212, 105), "Y": (219, 98, 225, 105), "R": (243, 99, 247, 104),
    },
    # what goes on in the corner of a message
    "tex/stex/messagewindow/m_window001.stex": {"A": (452, 2, 459, 9)},
}
# the ones whose letters are painted on their button, not cut out of it: the
# button's own colour goes where the letter was
PAINTED = {"tex/stex/messagewindow/m_window001.stex": (0, 0, 0, 255)}
# [MIKADO] T110: the pack's icons by the controller button they show, as
# gilrs (and the settings file) name the buttons: (row, cell) in the 50 pixel
# grid of icon_button_s48. The first row is in Nintendo's order: the right,
# bottom, top and left face buttons, LB, RB, LT, RT, Menu, View; the second:
# the left and right sticks, their clicks, the d-pad.
GLYPHS = {
    "East": (0, 0), "South": (0, 1), "North": (0, 2), "West": (0, 3),
    "LeftTrigger": (0, 4), "RightTrigger": (0, 5), "LeftTrigger2": (0, 6), "RightTrigger2": (0, 7),
    "Start": (0, 8), "Select": (0, 9),
    "LeftThumb": (1, 2), "RightThumb": (1, 3),
    "DPadUp": (1, 4), "DPadDown": (1, 4), "DPadLeft": (1, 4), "DPadRight": (1, 4),
}
# the controller button each 3DS button is on unless the player changed it:
# Zakuro's defaults, by position (zakuro/src/settings.rs PadButtons)
DEFAULT_MAP = {"A": "East", "B": "South", "X": "North", "Y": "West", "L": "LeftTrigger", "R": "RightTrigger"}
SCALE = 4


def read_png(path):
    data = Path(path).read_bytes()
    w, h, depth, ctype = struct.unpack(">IIBB", data[16:26])
    assert depth == 8 and ctype in (0, 2, 4, 6), f"{path}: unsupported PNG"
    i, idat = 8, b""
    while i < len(data):
        n = struct.unpack(">I", data[i:i + 4])[0]
        if data[i + 4:i + 8] == b"IDAT":
            idat += data[i + 8:i + 8 + n]
        i += 12 + n
    raw = zlib.decompress(idat)
    ch = {0: 1, 2: 3, 4: 2, 6: 4}[ctype]
    stride = w * ch
    out, prev = bytearray(), bytearray(stride)
    for y in range(h):
        f, line = raw[y * (stride + 1)], bytearray(raw[y * (stride + 1) + 1:(y + 1) * (stride + 1)])
        for x in range(stride):
            a = line[x - ch] if x >= ch else 0
            b, c = prev[x], prev[x - ch] if x >= ch else 0
            if f == 1:
                line[x] = (line[x] + a) & 255
            elif f == 2:
                line[x] = (line[x] + b) & 255
            elif f == 3:
                line[x] = (line[x] + (a + b) // 2) & 255
            elif f == 4:
                p = a + b - c
                pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
                line[x] = (line[x] + (a if pa <= pb and pa <= pc else b if pb <= pc else c)) & 255
        prev = line
        for x in range(w):
            px = line[x * ch:(x + 1) * ch]
            out += {1: lambda p: bytes((p[0], p[0], p[0], 255)), 3: lambda p: bytes(p) + b"\xff",
                    2: lambda p: bytes((p[0], p[0], p[0], p[1])), 4: bytes}[ch](px)
    return w, h, out


def icons(pak_path):
    """the masks of the symbols of icon_button_s48 by (row, cell): the dark
    pixels inside each icon, 0-255, or the icon's whole shape when nothing
    dark is inside it (the d-pad)"""
    pak = Path(pak_path).read_bytes()
    assets = {name: ue_pak.read_entry(pak, *entry) for name, *entry in ue_pak.entries(pak)}
    blob = next(v for k, v in assets.items() if k.endswith("icon_button_s48.uexp"))
    w, h, rgba = next(ue_pak.pictures(blob))
    # a 50 pixel grid, 48 pixel icons, two rows of them
    cell = 50
    masks = {}
    for row, k in [(row, k) for row in (0, 1) for k in range(w // cell)]:
        x0, y0 = k * cell, row * cell
        dark = {}
        for y in range(y0, y0 + cell):
            for x in range(x0, x0 + cell):
                r, g, b, a = rgba[(y * w + x) * 4:(y * w + x) * 4 + 4]
                lum = (r * 3 + g * 6 + b) // 10
                dark[(x, y)] = (a < 128 or lum < 160, min(255, max(0, 160 - lum) * 255 // 120) * a // 255)
        # the outside and the icon's outline: what dark or clear pixels
        # reach from the cell's edge; the symbol is the dark rest
        outside, todo = set(), [(x, y) for x in range(x0, x0 + cell) for y in (y0, y0 + cell - 1)]
        todo += [(x, y) for y in range(y0, y0 + cell) for x in (x0, x0 + cell - 1)]
        while todo:
            p = todo.pop()
            if p in outside or p not in dark or not dark[p][0]:
                continue
            outside.add(p)
            x, y = p
            todo += [(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)]
        m = {p: v for p, (is_dark, v) in dark.items() if is_dark and p not in outside and v > 0}
        if not m:
            # nothing written inside: the shape itself, the d-pad
            m = {(x, y): rgba[(y * w + x) * 4 + 3] for (x, y) in dark if rgba[(y * w + x) * 4 + 3] > 0}
        if not m:
            masks[(row, k)] = None
            continue
        xs = [p[0] for p in m]
        ys = [p[1] for p in m]
        bx0, by0, bx1, by1 = min(xs), min(ys), max(xs), max(ys)
        mw, mh = bx1 - bx0 + 1, by1 - by0 + 1
        masks[(row, k)] = (mw, mh, [[m.get((bx0 + i, by0 + j), 0) for i in range(mw)] for j in range(mh)])
    return masks


def resample(mask, tw, th):
    """area average of a mask into tw x th"""
    mw, mh, rows = mask
    out = [[0] * tw for _ in range(th)]
    for j in range(th):
        for i in range(tw):
            sx0, sx1 = i * mw / tw, (i + 1) * mw / tw
            sy0, sy1 = j * mh / th, (j + 1) * mh / th
            total = area = 0.0
            for y in range(int(sy0), min(mh, int(sy1) + 1)):
                for x in range(int(sx0), min(mw, int(sx1) + 1)):
                    cover = max(0, min(sx1, x + 1) - max(sx0, x)) * max(0, min(sy1, y + 1) - max(sy0, y))
                    total += rows[y][x] * cover
                    area += cover
            out[j][i] = int(total / area) if area else 0
    return out


def compose(base, w, h, scale, letters, masks, mapping, button=None):
    """the base with each 3DS letter replaced by the symbol of the controller
    button the player put that 3DS button on, on a button of this colour or,
    without one, on nothing"""
    px = bytearray(base)
    for letter, (x0, y0, x1, y1) in letters.items():
        mask = masks.get(GLYPHS.get(mapping.get(letter, ""), (-1, -1)))
        if mask is None:
            continue
        # the letter's box, centred, wide enough for two letters on L and R
        cx, cy = (x0 + x1 + 1) / 2 * scale, (y0 + y1 + 1) / 2 * scale
        bh = (7 if letter in "ABXY" else 6) * scale  # one size for every face button
        aspect = mask[0] / mask[1]
        th = int(bh)
        tw = max(1, int(round(th * aspect)))
        if tw > (x1 - x0 + 1) * scale * 2.4:
            tw = int((x1 - x0 + 1) * scale * 2.4)
            th = max(1, int(round(tw / aspect)))
        # the old letter goes
        for y in range(y0 * scale, (y1 + 1) * scale):
            for x in range(x0 * scale, (x1 + 1) * scale):
                o = (y * w + x) * 4
                if button:
                    px[o:o + 4] = bytes(button)
                else:
                    px[o + 3] = 0
        glyph = resample(mask, tw, th)
        ox, oy = int(cx - tw / 2), int(cy - th / 2)
        for j in range(th):
            for i in range(tw):
                x, y = ox + i, oy + j
                if 0 <= x < w and 0 <= y < h and glyph[j][i]:
                    o = (y * w + x) * 4
                    if button:
                        light = glyph[j][i]
                        px[o:o + 3] = bytes(c + (255 - c) * light // 255 for c in button[:3])
                        continue
                    a = max(px[o + 3], glyph[j][i])
                    px[o:o + 4] = bytes((255, 255, 255, a))
    return bytes(px)


def parse_map(text):
    """--map a=East,b=South,...: the 3DS buttons' controller buttons, the
    settings file's [pad] names; the ones left out keep their default"""
    mapping = dict(DEFAULT_MAP)
    for item in filter(None, text.split(",")):
        button, _, pad = item.partition("=")
        if button.strip().upper() in mapping and pad.strip() in GLYPHS:
            mapping[button.strip().upper()] = pad.strip()
    return mapping


def translation_title(folder):
    """[MIKADO] T130: a translation's folder laid out as a Luma3DS mod, with its
    romfs/, as the port's runtime finds it"""
    folder = Path(folder)
    if (folder / "romfs").is_dir():
        return folder
    for path in sorted(folder.rglob("*")):
        if path.is_dir() and path.name.upper() == "00040000000E5C00":
            return path
    return None


def letters_kept(english, translated, w, letters):
    """whether the translated texture has the letters where the English one has them"""
    for x0, y0, x1, y1 in letters.values():
        for y in range(y0, y1 + 1):
            for x in range(x0, x1 + 1):
                o = (y * w + x) * 4
                if english[o:o + 4] != translated[o:o + 4]:
                    return False
    return True


def main():
    args = sys.argv[1:]
    translation = None
    if "--translation" in args:
        at = args.index("--translation")
        translation = Path(args[at + 1])
        del args[at:at + 2]
    mapping = dict(DEFAULT_MAP)
    if "--map" in args:
        at = args.index("--map")
        mapping = parse_map(args[at + 1])
        del args[at:at + 2]
    rom, hd, xbox, ps, out = args[:5]
    fs = smt4_romfs.RomFs(rom)
    hd_files = {}
    if hd != "-":
        # by size and hash: some of the pack's pictures go without _mip0
        hd_files = {"_".join(p.name.lower().split("_")[:3]): p for p in Path(hd).rglob("tex1_*.png")}
    styles = {"xbox": icons(xbox), "playstation": icons(ps)}
    english = {}
    for path, at, size in fs.walk():
        letters = TEXTURES.get(path)
        if not letters:
            continue
        fmt, w, h, data = smt4_romfs.parse_stex(fs.read(at, size))
        english[path] = (fmt, w, h, data)
        assert fmt in cityhash.FORMATS, f"{path} is {fmt}, expected {' or '.join(cityhash.FORMATS)}"
        name = cityhash.picture_name(fmt, data, w, h)
        key = "_".join(name.lower().split("_")[:3])
        if key in hd_files:
            bw, bh, base = read_png(hd_files[key])
            scale = bw // w
            source = "the HD pack's"
        else:
            small = smt4_romfs.decode(fmt, w, h, data)
            scale = SCALE
            bw, bh = w * scale, h * scale
            base = bytearray(bw * bh * 4)
            for y in range(bh):
                row = small[(y // scale) * w * 4:(y // scale + 1) * w * 4]
                for x in range(bw):
                    base[(y * bw + x) * 4:(y * bw + x) * 4 + 4] = row[(x // scale) * 4:(x // scale) * 4 + 4]
            source = "the game's, scaled"
        for style, masks in styles.items():
            folder = Path(out) / style
            folder.mkdir(parents=True, exist_ok=True)
            smt4_romfs.png(folder / name, bw, bh, compose(base, bw, bh, scale, letters, masks, mapping, PAINTED.get(path)))
            print(f"{style}: {name} ({path}, over {source} {bw}x{bh})")
    # [MIKADO] T130: the textures the translation redrew
    title = translation_title(translation) if translation else None
    if translation and title is None:
        print(f"translation: {translation} has no romfs/ for 00040000000E5C00")
    if title:
        port = {p.name.lower(): p for p in (translation / "port" / "textures").rglob("tex1_*.png")}
        for path, letters in TEXTURES.items():
            file = title / "romfs" / path
            if not file.is_file() or path not in english:
                continue
            raw = file.read_bytes()
            fmt, w, h, data = smt4_romfs.parse_stex(smt4_romfs.lz11(raw) if raw[:1] == b"\x11" else raw)
            efmt, ew, eh, edata = english[path]
            if (fmt, w, h) != (efmt, ew, eh):
                print(f"translation: {path} is drawn another way, its icons stay the 3DS's")
                continue
            if not letters_kept(smt4_romfs.decode(efmt, ew, eh, edata), smt4_romfs.decode(fmt, w, h, data), w, letters):
                print(f"translation: {path} moved the letters, its icons stay the 3DS's")
                continue
            name = cityhash.picture_name(fmt, data, w, h)
            if name.lower() in port:
                bw, bh, base = read_png(port[name.lower()])
                scale = bw // w
                source = "the port's HD translation"
            else:
                small = smt4_romfs.decode(fmt, w, h, data)
                scale = SCALE
                bw, bh = w * scale, h * scale
                base = bytearray(bw * bh * 4)
                for y in range(bh):
                    row = small[(y // scale) * w * 4:(y // scale + 1) * w * 4]
                    for x in range(bw):
                        base[(y * bw + x) * 4:(y * bw + x) * 4 + 4] = row[(x // scale) * 4:(x // scale) * 4 + 4]
                source = "the translation's, scaled"
            for style, masks in styles.items():
                folder = Path(out) / style
                smt4_romfs.png(folder / name, bw, bh, compose(base, bw, bh, scale, letters, masks, mapping, PAINTED.get(path)))
                print(f"{style}: {name} (translated {path}, over {source} {bw}x{bh})")
    # [MIKADO] T110: what the icons were made for, for the launcher to tell
    # when the player's buttons changed
    line = ",".join(f"{k.lower()}={v}" for k, v in sorted(mapping.items()))
    # [MIKADO] T130: and for which translation
    if title:
        line += f";translation={translation.name}"
    (Path(out) / "mapping.txt").write_text(line + "\n", encoding="utf8")
    print("mapping:", line)


if __name__ == "__main__":
    main()
