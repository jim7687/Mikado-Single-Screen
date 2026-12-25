# Contributing to Mikado Single Screen

These are the original Mikado's rules, and this version keeps them. Mikado follows the rules of the Monado project (Xenoblade Chronicles DE), adapted to a 3DS game. Code comments refer
to them as "Constitution art. N". Changing an article needs a changelog entry with the reason.

## Project rules (the "constitution")

### Article I — Zero Nintendo / Atlus content in the repository
1. The repository holds no code, data, assets, keys, firmware or binaries of the game, nor anything generated from
   them: lifted C (`code/`), the program, extracted textures, icon packs made from the game, captures showing assets.
2. Everything derived lives in `code/`, `.build/`, `target/`, `build/` or the user's `%APPDATA%\zakuro`, all ignored
   by git.
3. Third-party downloads the user brings (the HD texture pack, the Xbox / PlayStation button packs) are never committed
   or redistributed: only tools that read them.
4. Allowed: addresses, sizes, hashes, file names and counts (`tools/build/src/version.rs`, `games/smt4/`).

### Article II — Your own dump, no keys
1. Only decrypted dumps of the user's own copy are accepted: the `.3ds`/`.cci` of *Shin Megami Tensei IV* (USA,
   `00040000000E5C00`), its update `.cia` (v1.2.0, `0004000E000E5C00`) and DLC `.cia` (`0004008C000E5C00`).
2. The project neither ships nor downloads keys and never tells how to obtain or decrypt the game.
3. The version is checked (title id, title version) and an unknown one is refused with a clear message.

### Article III — Attribution and licences
1. The base is Mikado (MIT, by StarHelel), itself made from smt4-recomp (MIT, © 2026 felip) and Zakuro (MIT, © 2026
   fearkov). Their notices stay in `LICENSE`, `third_party/zakuro/LICENSE` and `NOTICE.md`.
2. 3dsrecomp has no licence: it is fetched at build time at a pinned commit and run on the user's machine, never copied
   into this repository or redistributed.
3. Every third-party dependency is listed in `NOTICE.md`.

### Article IV — Traceability
1. Work is tracked in `docs/dev/tasks.md` (task id, what it covers, "done when…"), the state in `docs/dev/HANDOFF.md`.
2. Each change to an upstream file is marked `[MIKADO] Txxx` and listed in `docs/UPSTREAM.md`.

### Article V — Tests before trust
1. Each format, layout rule and address table has a unit test without game data.
2. No bug fix without a test (or a recorded reproduction) that shows it first.

### Article VI — Fail loudly
1. An unknown game version, an address missing from the table, a patch anchor that moved: the build stops and says so.
   Silently guessing is not allowed.

### Article VII — Measure, don't promise
1. Performance figures state the machine, build and method. A feature counts as done only when it was seen working in
   the game; until then the docs say "not verified".

### Article VIII — Upstream first, simplicity
1. Adapt smt4-recomp / Zakuro rather than rewrite; the simplest change that meets the requirement wins.
2. Generic Zakuro fixes are worth offering upstream.

---

Changed on 2026-12-25: Article III names Mikado as the base, since this is a version of it.
