"""[MIKADO] HUD: how much of Shin Megami Tensei IV's 2D drawing the single-screen
layout has seen, from the generated C (code\\*.c), the user's own .3ds (its
ExeFS .code and RomFS tex/sdds4TopDir.dat, the sprite sheets' names) and what
play has seen (config\\hud_seen.txt, config\\hud_modes_log*.txt and any
hud_modes_log*.txt under backup\\). Standard library only.

    python -I tools/hud/coverage.py [--rom <rom.3ds>] [--out <file>] [--sites <file.csv>] [--top <n>]

Prints, per sprite sheet (its id in sdds4TopDir.dat and name) and per root
cluster (the draw sites under one entry the game registers, such as a task
callback): the draw sites, how many were seen, how many weren't, the kinds of
screen they were seen on; then the biggest families never seen. A draw site is
a call of one of the sprite routines, named by its return address (what
mikado_hud_sprite logs as the caller). The .3ds defaults to the one in
record_screens.bat.

It writes nothing but what --out and --sites name: what it reads is the
game's, so keep those files out of the repository.
"""
import argparse
import bisect
import collections
import csv
import re
import struct
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools" / "padicons"))

MEDIA = 0x200
# the sprite routines, all with the sheet in r1 and the sprite in r2;
# f_002BF460 is the one mikado_hud_sprite hooks (tools/build/src/patch.rs)
ROUTINES = {"f_002BF460": "sprite", "f_002BF558": "sprite2", "f_002B0908": "quad", "f_002B06A0": "quad2"}

FUNC_RE = re.compile(r"^void ([ft]_[0-9A-F]{8})\(Context \*ctx\) \{")
INSN_RE = re.compile(r"^    /\* ([0-9A-F]{8}) ([0-9A-F]{4,8}) \*/")
LABEL_RE = re.compile(r"^L_([0-9A-F]{8}):")
CALL_RE = re.compile(r"CALL\(([ft]_[0-9A-F]{8})\)")
RET_RE = re.compile(r"reg14_ = 0x([0-9A-F]{8})u; reg15_ = 0x([0-9A-F]{8})u;")
TARGET_RE = re.compile(r"target = 0x([0-9A-F]{8})u;")
ENTRY_RE = re.compile(r"\{0x([0-9A-F]{8})u, ([ft]_[0-9A-F]{8})\}")


def addr(name):
    return int(name[-8:], 16)


def ror(value, by):
    by &= 31
    return ((value >> by) | (value << (32 - by))) & 0xFFFFFFFF if by else value


def last_write(insns, labels, lo, call, reg):
    """what an ARM function last put in a register before a call: a hex
    constant, r<n>, mem, ?call or ?; ~ when a label (another way in) or a
    condition comes between"""
    at, crossed = call - 4, False
    for _ in range(40):
        if at < lo or at not in insns:
            break
        i = insns[at]
        cond = i >> 28
        if (i & 0x0F000000) == 0x0B000000 or (i & 0x0FFFFFF0) == 0x012FFF30:
            # a call
            return "?call"
        if (i & 0x0F000000) == 0x0A000000:
            pass
        elif (i & 0x0E000090) == 0x00000090 and i & 0x60:
            # a halfword or signed load or store
            if (i >> 20) & 1 and ((i >> 12) & 0xF) == reg:
                return "mem"
        elif (i & 0x0C000000) == 0x00000000 and (i & 0x0FC000F0) != 0x00000090:
            op, rd = (i >> 21) & 0xF, (i >> 12) & 0xF
            if rd == reg and op not in (8, 9, 10, 11):
                mark = "~" if crossed or cond != 0xE else ""
                if op == 13 and i & 0x02000000:
                    return f"{ror(i & 0xFF, ((i >> 8) & 0xF) * 2):X}{mark}"
                if op == 13 and (i & 0xFF0) == 0:
                    return f"r{i & 0xF}{mark}"
                return "?"
        elif (i & 0x0C000000) == 0x04000000:
            if (i >> 20) & 1 and ((i >> 12) & 0xF) == reg:
                return "mem"
        elif (i & 0x0E000000) == 0x08000000:
            if (i >> 20) & 1 and (i >> reg) & 1:
                return "mem"
        if at in labels:
            crossed = True
        at -= 4
    return "?"


def parse_code(code_dir):
    """the functions of the generated C: their direct calls and jumps, and
    every call of a sprite routine with its sheet"""
    callees = collections.defaultdict(set)
    jumps = collections.defaultdict(set)
    sites = []
    starts = {}
    hooked = set()
    for path in sorted(code_dir.glob("code*.c")):
        name = None
        insns, labels, lo, ret = {}, set(), None, None
        with open(path, encoding="latin-1") as file:
            for line in file:
                head = line[:5]
                if line[0] == "v":
                    match = FUNC_RE.match(line)
                    if match:
                        name = match.group(1)
                        insns, labels, lo, ret = {}, set(), None, None
                        starts[addr(name) | (name[0] == "t")] = name
                    continue
                if name is None:
                    continue
                if line[0] == "}":
                    name = None
                    continue
                if head == "    /":
                    match = INSN_RE.match(line)
                    if match:
                        at = int(match.group(1), 16)
                        insns[at] = int(match.group(2), 16)
                        if lo is None:
                            lo = at
                    continue
                if head[:2] == "L_":
                    match = LABEL_RE.match(line)
                    if match:
                        labels.add(int(match.group(1), 16))
                    continue
                if "mikado_hud_sprite(" in line:
                    hooked.add(name)
                if "reg14_ = 0x" in line:
                    match = RET_RE.search(line)
                    ret = int(match.group(1), 16) if match else None
                if "CALL(" in line:
                    match = CALL_RE.search(line)
                    if match:
                        callee = match.group(1)
                        callees[name].add(callee)
                        if callee in ROUTINES and ret and name[0] == "f":
                            sheet = last_write(insns, labels, lo or 0, ret - 4, 1)
                            sites.append((ret, name, callee, sheet))
                    ret = None
                    continue
                if "target = 0x" in line:
                    match = TARGET_RE.search(line)
                    if match:
                        target = int(match.group(1), 16)
                        if target not in labels and target not in insns:
                            jumps[name].add(target)
    entries = {}
    entries_c = code_dir / "entries.c"
    if entries_c.exists():
        with open(entries_c, encoding="latin-1") as file:
            for line in file:
                match = ENTRY_RE.search(line)
                if match:
                    entries[int(match.group(1), 16)] = match.group(2)
    callers = collections.defaultdict(set)
    for name, called in callees.items():
        for callee in called:
            callers[callee].add(name)
    for name, targets in jumps.items():
        for target in targets:
            callee = entries.get(target) or entries.get(target | 1)
            if callee and callee != name:
                callers[callee].add(name)
    return starts, callers, sites, hooked


def read_rom(rom):
    """the decompressed ExeFS .code, where its text ends, and the sheets'
    names by id (tex/sdds4TopDir.dat: a 0x100 header, a count, then 0x60
    bytes each, the name first)"""
    import smt4_romfs

    with open(rom, "rb") as file:
        def read(at, size):
            file.seek(at)
            return file.read(size)

        header = read(0, 0x200)
        ncch = struct.unpack_from("<I", header, 0x120)[0] * MEDIA if header[0x100:0x104] == b"NCSD" else 0
        ncch_header = read(ncch, 0x200)
        assert ncch_header[0x100:0x104] == b"NCCH", "no NCCH partition"
        exheader = read(ncch + 0x200, 0x400)
        text_addr, _, text_size = struct.unpack_from("<III", exheader, 0x10)
        exefs = ncch + struct.unpack_from("<I", ncch_header, 0x1A0)[0] * MEDIA
        files = read(exefs, 0x200)
        code = None
        for index in range(10):
            name, offset, size = struct.unpack_from("<8sII", files, index * 16)
            if name.rstrip(b"\0") == b".code":
                code = read(exefs + 0x200 + offset, size)
        assert code, "no .code in the ExeFS"
        if exheader[0xD] & 1:
            code = blz(code)
    fs = smt4_romfs.RomFs(rom)
    sheets = {}
    for path, at, size in fs.walk():
        if path.lower() == "tex/sdds4topdir.dat":
            table = fs.read(at, size)
            count = struct.unpack_from("<I", table, 0x100)[0]
            for index in range(count):
                entry = table[0x104 + index * 0x60:0x104 + index * 0x60 + 16]
                sheets[index] = entry.split(b"\0")[0].decode("ascii", "replace")
    return code, text_addr, text_addr + text_size, sheets


def blz(data):
    """the bottom-up LZ the ExeFS .code is compressed with"""
    top, extra = struct.unpack("<II", data[-8:])
    out = bytearray(len(data) + extra)
    out[:len(data)] = data
    index, stop, at = len(data) - (top >> 24), len(data) - (top & 0xFFFFFF), len(out)
    while index > stop:
        index -= 1
        control = data[index]
        for _ in range(8):
            if index <= stop or index <= 0 or at <= 0:
                break
            if control & 0x80:
                index -= 2
                pair = data[index] | (data[index + 1] << 8)
                for _ in range((pair >> 12) + 3):
                    at -= 1
                    out[at] = out[at + (pair & 0xFFF) + 3]
            else:
                index -= 1
                at -= 1
                out[at] = data[index]
            control = (control << 1) & 0xFF
    return bytes(out)


def references(code, base, text_end, starts):
    """the functions whose address is a word of the code binary: from the
    code (a literal pool, so a function registers it) or only from data"""
    los = sorted(addr(name) for name in starts.values())
    names = {addr(name): name for name in starts.values()}
    refs = collections.defaultdict(set)
    for index, (word,) in enumerate(struct.iter_unpack("<I", code[:len(code) // 4 * 4])):
        name = starts.get(word)
        if name is None:
            continue
        at = base + index * 4
        if at < text_end:
            owner = bisect.bisect_right(los, at) - 1
            refs[name].add(names[los[owner]] if owner >= 0 else "DATA")
        else:
            refs[name].add("DATA")
    return refs


def read_seen(config, backup):
    """what play has seen: draw callbacks, sheets and callers, with the kinds
    hud_seen.txt says they were first seen on"""
    seen = {"task": {}, "sheet": {}, "caller": {}}
    logs = [config / "hud_modes_log.prev.txt", config / "hud_modes_log.txt"]
    if backup.is_dir():
        logs += sorted(backup.rglob("hud_modes_log*.txt"))
    for log in logs:
        if not log.is_file():
            continue
        for line in open(log, encoding="utf-8", errors="replace"):
            for word in line.split()[1:]:
                what, _, values = word.partition("=")
                what = {"tasks": "task", "groups": "sheet", "callers": "caller"}.get(what)
                # sheets and callers drawn for the top screen are after top:
                for value in filter(None, values.split(",")) if what else ():
                    value = value.removeprefix("top:")
                    if value:
                        seen[what].setdefault(int(value, 16), "-")
    path = config / "hud_seen.txt"
    if path.is_file():
        for line in open(path, encoding="utf-8", errors="replace"):
            words = line.split("#")[0].split()
            if len(words) >= 3 and words[0] in seen:
                value = int(words[1], 16)
                if seen[words[0]].get(value, "-") == "-":
                    seen[words[0]][value] = words[2]
    return seen


def read_marks(config):
    """config\\hud_modes.txt's marks: (task|sheet|caller, value) -> kinds"""
    marks = collections.defaultdict(set)
    path = config / "hud_modes.txt"
    if path.is_file():
        for line in open(path, encoding="utf-8", errors="replace"):
            words = line.split("#")[0].split()
            # a fourth word, top, says a sheet or caller draws on the top screen
            if len(words) == 3 or len(words) == 4 and words[3] == "top":
                marks[(words[1], int(words[2], 16))].add(words[0])
    return marks


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--rom", help="the decrypted .3ds (default: the one in record_screens.bat)")
    parser.add_argument("--code", default=str(ROOT / "code"), help="the generated C")
    parser.add_argument("--config", default=str(ROOT / "config"))
    parser.add_argument("--out", help="write the report here rather than to the screen")
    parser.add_argument("--sites", help="write every draw site, as CSV, here")
    parser.add_argument("--top", type=int, default=25, help="how many clusters and families to list")
    args = parser.parse_args()

    rom = args.rom
    if rom is None:
        bat = ROOT / "record_screens.bat"
        match = re.search(r'"([^"]+\.3ds)"', bat.read_text(errors="replace")) if bat.exists() else None
        rom = match.group(1) if match else None
    starts, callers, sites, hooked = parse_code(Path(args.code))
    sheets, refs, warn = {}, {}, []
    if rom and Path(rom).is_file():
        code, base, text_end, sheets = read_rom(rom)
        refs = references(code, base, text_end, starts)
    else:
        warn.append(f"no .3ds ({rom}): no sheet names, and roots are only the functions nothing calls")
    seen = read_seen(Path(args.config), ROOT / "backup")
    marks = read_marks(Path(args.config))

    def task_seen(name):
        return addr(name) in seen["task"] or (addr(name) | 1) in seen["task"]

    # a routine is observable when hooked, or when a log has one of its sites
    observable = set(hooked) | {"f_002BF460"}
    for ret, _, routine, _ in sites:
        if ret in seen["caller"]:
            observable.add(routine)

    # roots: up the direct calls to a function the code registers (its
    # address in a literal pool: task callbacks and the like) or nothing calls
    boundary = {name for name, owners in refs.items() if owners - {"DATA"}}
    memo = {}

    def roots_of(name):
        if name not in memo:
            roots, done, todo = set(), {name}, [name]
            while todo:
                at = todo.pop()
                if at not in callers or at in boundary:
                    roots.add(at)
                    continue
                for caller in callers[at]:
                    if caller not in done:
                        done.add(caller)
                        todo.append(caller)
            memo[name] = roots
        return memo[name]

    def family(root):
        """the nearest marked or seen task above a root, following who
        registers it"""
        kinds = marks.get(("task", addr(root)))
        if kinds:
            return "/".join(sorted(kinds)) + " (its own task mark)"
        level, done = {root}, {root}
        for depth in range(1, 6):
            up = set()
            for name in level:
                for owner in refs.get(name, ()):
                    if owner != "DATA":
                        up |= roots_of(owner) - done
            if not up:
                break
            done |= up
            kinds = sorted({kind for name in up for kind in marks.get(("task", addr(name)), ())})
            if kinds:
                return "/".join(kinds) + f" (registered {depth} below)"
            ran = sorted(name for name in up if task_seen(name))
            if ran:
                return f"under seen task {ran[0][2:]} ({depth} below)"
            level = up
        return "-"

    def sheet_name(sheet):
        bare = sheet.rstrip("~")
        if re.fullmatch(r"[0-9A-F]+", bare) and int(bare, 16) in sheets:
            return f"{sheet}({sheets[int(bare, 16)]})"
        return sheet

    rows = []
    for ret, function, routine, sheet in sorted(sites):
        roots = sorted(roots_of(function))
        kind = seen["caller"].get(ret)
        rows.append(dict(site=f"{ret:06X}", routine=ROUTINES[routine], function=function, sheet=sheet,
                         observable=routine in observable, seen=kind is not None, kind=kind or "",
                         roots=roots, marked=sorted(marks.get(("caller", ret), ()))))

    out = open(args.out, "w", encoding="utf-8") if args.out else sys.stdout

    def say(text=""):
        print(text, file=out)

    def kinds_of(group, extra=()):
        # seen on, or marked in config\hud_modes.txt
        kinds = collections.Counter(row["kind"] for row in group if row["kind"] and row["kind"] != "-")
        kinds.update(kind for row in group for kind in row["marked"])
        kinds.update(kind for kind in extra if kind and kind != "-")
        return " ".join(kind for kind, _ in kinds.most_common()) or "-"

    total = [row for row in rows if row["observable"]]
    say("# HUD coverage: draw sites of the sprite routines, and what play has seen of them")
    for line in warn:
        say(f"! {line}")
    say(f"routines: " + ", ".join(f"{name} {kind}{' (observable)' if name in observable else ''}" for name, kind in ROUTINES.items()))
    say(f"seen in play: {len(seen['task'])} draw callbacks, {len(seen['sheet'])} sheets, {len(seen['caller'])} callers "
        f"({sum(1 for kind in seen['caller'].values() if kind != '-')} with a kind)")
    say(f"draw sites: {len(rows)}, observable {len(total)}, seen {sum(row['seen'] for row in total)}, "
        f"unseen {sum(not row['seen'] for row in total)}")
    stray = sorted(set(seen["caller"]) - {int(row["site"], 16) for row in rows})
    if stray:
        say(f"callers seen that are no draw site found: {' '.join(f'{value:X}' for value in stray[:20])}{' ...' if len(stray) > 20 else ''}")

    say()
    say("## per sheet (id, name): sites, observable, seen, unseen, sheet seen, kinds (seen on or marked)")
    by_sheet = collections.defaultdict(list)
    for row in rows:
        bare = row["sheet"].rstrip("~")
        by_sheet[int(bare, 16) if re.fullmatch(r"[0-9A-F]+", bare) else bare].append(row)
    for sheet in sorted(set(by_sheet) | {value for value in seen["sheet"]}, key=lambda key: (isinstance(key, str), key)):
        group = by_sheet.get(sheet, [])
        observed = [row for row in group if row["observable"]]
        name = sheets.get(sheet, "") if isinstance(sheet, int) else ""
        label = f"{sheet:X}" if isinstance(sheet, int) else sheet
        sheet_kind = seen["sheet"].get(sheet) if isinstance(sheet, int) else None
        marked = sorted(marks.get(("sheet", sheet), ())) if isinstance(sheet, int) else []
        say(f"{label:>5} {name:<16} {len(group):4} {len(observed):4} {sum(row['seen'] for row in observed):4} "
            f"{sum(not row['seen'] for row in observed):4}  {'yes' if sheet_kind else 'no ':3}  {kinds_of(group, [sheet_kind] + marked)}")

    # clusters: the functions under one root; those under several are helpers
    by_function = collections.defaultdict(list)
    for row in rows:
        by_function[row["function"]].append(row)
    clusters, helpers = collections.defaultdict(list), []
    for function, group in by_function.items():
        roots = group[0]["roots"]
        if len(roots) == 1:
            clusters[roots[0]].extend(group)
        else:
            helpers.append((function, group))
    summary = []
    for root, group in clusters.items():
        observed = [row for row in group if row["observable"]]
        count = sum(row["seen"] for row in observed)
        status = "unobservable" if not observed else "seen" if count == len(observed) else "partly" if count else "unseen"
        main = collections.Counter(sheet_name(row["sheet"]) for row in group).most_common(3)
        summary.append(dict(root=root, status=status, sites=len(group), observed=len(observed), seen=count,
                            kinds=kinds_of(group, [kind for kind in marks.get(("task", addr(root)), ())]),
                            sheets=" ".join(f"{name}:{n}" for name, n in main), task=task_seen(root)))
    order = {"unseen": 0, "unobservable": 1, "partly": 2, "seen": 3}
    summary.sort(key=lambda cluster: (order[cluster["status"]], -cluster["sites"]))
    say()
    counts = collections.Counter(cluster["status"] for cluster in summary)
    say(f"## root clusters: {len(summary)} ("
        + ", ".join(f"{counts[status]} {status} with {sum(c['sites'] for c in summary if c['status'] == status)} sites" for status in order)
        + f"), {len(helpers)} shared helpers with {sum(len(group) for _, group in helpers)} sites")
    say("root      status        sites obs seen unseen task  kinds | sheets | family")
    for cluster in summary[:args.top] + [c for c in summary[args.top:] if c["status"] == "partly"][:args.top]:
        say(f"{cluster['root'][2:]}  {cluster['status']:<12} {cluster['sites']:5} {cluster['observed']:3} {cluster['seen']:4} "
            f"{cluster['observed'] - cluster['seen']:6} {'yes' if cluster['task'] else 'no ':4}  {cluster['kinds']} | {cluster['sheets']} | {family(cluster['root'])}")
    if len(summary) > args.top:
        say(f"... {len(summary) - args.top} more (--top)")
    say()
    say("## shared helpers (under several roots): sites, observable, seen, roots, kinds")
    for function, group in sorted(helpers, key=lambda item: -len(item[1]))[:args.top]:
        observed = [row for row in group if row["observable"]]
        say(f"{function[2:]}  {len(group):4} {len(observed):4} {sum(row['seen'] for row in observed):4} {len(group[0]['roots']):4}  {kinds_of(group)}")

    # the biggest families never seen: unseen clusters by family and sheet
    families = collections.defaultdict(lambda: [0, 0, set()])
    for cluster in summary:
        if cluster["status"] in ("unseen", "unobservable"):
            key = (family(cluster["root"]), cluster["sheets"].split(" ")[0].rsplit(":", 1)[0])
            families[key][0] += cluster["sites"]
            families[key][1] += 1
            families[key][2].add(cluster["root"][2:])
    say()
    say("## biggest families never seen: sites, clusters, family, main sheet, roots")
    for (name, sheet), (count, number, roots) in sorted(families.items(), key=lambda item: -item[1][0])[:args.top]:
        say(f"{count:5} {number:3}  {name} | {sheet} | {' '.join(sorted(roots)[:6])}{' ...' if len(roots) > 6 else ''}")

    if args.sites:
        with open(args.sites, "w", newline="", encoding="utf-8") as file:
            writer = csv.writer(file)
            writer.writerow(["site", "routine", "function", "sheet", "observable", "seen", "kind", "marked", "roots"])
            for row in rows:
                writer.writerow([row["site"], row["routine"], row["function"][2:], sheet_name(row["sheet"]),
                                 "yes" if row["observable"] else "no", "yes" if row["seen"] else "no", row["kind"],
                                 " ".join(row["marked"]), " ".join(name[2:] for name in row["roots"])])
    if out is not sys.stdout:
        out.close()


if __name__ == "__main__":
    main()
