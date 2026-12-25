> **This is the original Mikado's own page**, by StarHelel, as of commit `dec5bfc` (2026-12-09), kept for its detailed
> descriptions: <https://github.com/StarHelel/Shin-Megami-Tensei-IV-PC-Recompiled>. This project's own page is
> [here](../../README.md). What differs in this version: the single screen is the default, at 30 FPS; the translation and
> the icon packs are downloaded instead of included; and the launcher's icon isn't ATLUS's art.

# Mikado — Shin Megami Tensei IV for PC

**English** | [Português (Brasil)](README.mikado.pt-BR.md)

> [!IMPORTANT]
> **This project was made almost entirely with AI** (Claude, through Claude Code), directed and tested by a human.
> Shared as is; use it at your own risk.

**Mikado** is a native Windows port of *Shin Megami Tensei IV* (Nintendo 3DS, USA) made by **static recompilation**:
the game's ARM code is translated to C ahead of time ([3dsrecomp](https://github.com/fearkov/3dsrecomp)) and compiled
for your PC, with [Zakuro](https://github.com/fearkov/zakuro) reimplementing the 3DS system (kernel, services, PICA200
GPU → Vulkan, sound). It is not an emulator interpreting the game. It builds on
[smt4-recomp](https://github.com/Invictus-potens/smt4-recomp), the way Monado built on LASRecomp.

> [!NOTE]
> **No game files are included.** You need your own legally obtained, decrypted copy. Instructions on how to obtain or
> decrypt the game will **not** be provided. Everything the build makes (`code/`, the program, the icon packs) holds
> game data: **never publish or share it**.

## Rules of use

- Only your own copy: a decrypted `.3ds`/`.cci` of *Shin Megami Tensei IV* (USA, `00040000000E5C00`), plus the
  update `.cia` (v1.2.0) and the DLC `.cia`, also decrypted.
- **Never publish or share**: the game in any form, keys, extracted files, generated code, saves, texture/icon packs
  made from the game, or the HD pack the installer downloaded.
- A fan project, not affiliated with Atlus, SEGA or Nintendo. The MIT license covers only this code.
- The full rules (the "constitution") are in [`CONTRIBUTING.md`](../../CONTRIBUTING.md).

## What this port adds

| Feature | How |
|---|---|
| **Update v1.2.0 and all DLC** | The **update's** code is the one recompiled (found next to the ROM); the 17 DLCs load from the same folder. The overrides' addresses were remapped v1.0 → v1.2.0 and checked (`tools/build/src/version.rs`). |
| **HD textures** | The installer downloads the "SMT IV HD" pack (Citra format) into the mods folder; `tools/install_hd_pack.ps1` links a pack you already have, without copying. |
| **Xbox / PlayStation icons** | `tools/padicons/make_icons.py` swaps the A/B/X/Y/L/R letters in the prompts for the controller's symbols (Xbox: B/A/Y/X, LB/RB; PS: ○/×/△/□, L1/R1) from the bundled `.pak` packs; picked automatically from the connected controller. |
| **Internal resolution** | 720p, 1080p, 1440p and 4K, or 1x to 9x the 3DS's. The 3DS only scales by whole numbers (400x240 × N): 720p, 1440p and 4K are exact; 1080p renders 2000x1200 and scales down (supersampling). With 16:9 widescreen: 1281x720, 2135x1200, 2562x1440, 3843x2160. |
| **NVIDIA DLSS 4 / 4.5** | RTX GPUs only. DLAA (100%), Quality (67%), Balanced (58%) and Performance (50%) modes; DLSS 4.5 (preset M) or DLSS 4 (preset K) model. The game draws the top screen at a fraction of the screen's resolution, with jitter, and DLSS rebuilds it at native resolution from depth and per-object motion vectors. With DLSS on, the internal resolution is ignored. The Streamline DLLs ship with the port (`third_party\streamline\bin\x64`) and the installer copies them next to the game. |
| **Exit Game** | Part of the "New features" (off in the options without them). The game gets a way out in its own menus: **Exit Game** under Add-On Content in the title menu and an **Exit Game** button right of Play Log in the Burroughs menu (with the PT-BR translation: **Sair do Jogo**), in the same style as the other items (the icon is Save/Load's with the arrow pointing right). See `docs/EXIT.md`. |
| **Translations** | A `translations\` folder with translations in Luma3DS's layout (e.g. the bundled PT-BR). The launcher's **Translations** tab picks and prepares one: its `code.ips`, made for the game without the update, is moved onto the v1.2.0 update's code (the texts kept in the code and the pointer tables), and the translated textures are redrawn over the HD pack (HD art, the translated text upscaled, fonts letter by letter), with the Xbox / PS icons on top. |
| **30 / 60 / 120 FPS + V-Sync** | The game keeps running at 30 and at normal speed; 60 and 120 draw 1 or 3 in-between frames (Zakuro's geometric interpolation, generalized to 3 phases). V-Sync on/off. With V-Sync on, 120 needs a 120 Hz+ monitor (on a 60 Hz one the port shows 60 and says so); with V-Sync off it works on any monitor. |
| **Dual screens fitted to a PC** | A new **Overlay** layout (default): the top screen fills the window and the bottom one sits in a corner, its size (15–100 %) and position adjustable; **F7** or **L3** hide/show it. Also: large + small screen side by side (size/position adjustable), side by side, stacked, one screen only. **F9** switches layouts. |

The research behind the layouts: dual-screen emulators (Citra/Azahar "Large Screen" with an adjustable ratio, melonDS
"Hybrid", quick screen swap) show that on a 16:9 monitor stacking the screens wastes almost half the area. In SMT IV
the bottom screen shows the map and touch menus, so it stays visible in a corner by default, without taking space
from the top one, and hides with one button.

## Install

Needs: Windows 10/11 64-bit, a GPU with Vulkan, ~12 GB free, 8 GB of RAM and internet the first time.

1. **Download `SMTIV_PC-vX.Y.Z.zip`** from [Releases](https://github.com/StarHelel/Shin-Megami-Tensei-IV-PC-Recompiled/releases) and extract it to a folder of yours, e.g.
   `C:\Games\Mikado`. Avoid synced folders (OneDrive) and `Program Files`.
2. **Put the game in a folder**: the decrypted `.3ds` ROM and, in the same folder, the v1.2.0 update `.cia` and the
   DLC `.cia` (also decrypted; the update is recommended, the DLC is optional).
   **Japanese voices:** the *undub*-patched ROM works the same (it's the ROM the port was tested with).
3. **Open `SMTIV_PC.exe`** (double-click). The first time it opens straight on the **Install** tab:
   1. **What to install**: pick one of the 9 options (below).
   2. **The game**: click **Choose ROM...**; it checks that it's the right, decrypted ROM and that the update and
      DLC are in the folder.
   3. **PC check**: it checks what the option needs (Rust, MSYS2's C compiler, Git, Python, Vulkan, `winget`,
      Windows' `curl`/`tar`, an NVIDIA RTX card for DLSS) and marks what's ready and what will be installed.
   4. **Install**: installs what's missing with `winget`, downloads the HD textures, builds the game (20 to 40
      minutes the first time, with a progress bar) and sets up the parts picked. If something goes wrong, it says what
      to do and opens the log. Windows may ask for permission.
4. Done: the **PLAY** button starts the game. Next time, just open `SMTIV_PC.exe` again. In game, **Esc** opens
   Zakuro's menu. To change options later, go back to the **Install** tab and install again (only what's missing is
   done).

The launcher speaks English, Portuguese and Spanish (top right).

| Option | Base game + update + DLC | HD textures | PT-BR translation | NVIDIA DLSS | New icons + Exit Game |
|---|:-:|:-:|:-:|:-:|:-:|
| 1. Just the game | ✔ | | | | |
| 2. Game + HD textures | ✔ | ✔ | | | |
| 3. Game + translation | ✔ | | ✔ | | |
| 4. Game + HD textures + translation | ✔ | ✔ | ✔ | | |
| 5. Game + DLSS | ✔ | | | ✔ | |
| 6. Game + HD textures + DLSS | ✔ | ✔ | | ✔ | |
| 7. Game + new features | ✔ | | | | ✔ |
| 8. Game + HD textures + new features | ✔ | ✔ | | | ✔ |
| 9. Everything | ✔ | ✔ | ✔ | ✔ | ✔ |

What ships with the port and what is downloaded:

- **In the zip**: the PT-BR v1.0 translation by **Equipe Amala** (`translations\Shin Megami Tensei IV PT-BR v1.0`,
  full credits in its `Leia isso.txt`), the **NVIDIA DLSS** DLLs (Streamline SDK 2.14.16, in
  `third_party\streamline\bin\x64`, with NVIDIA's licenses) and the Xbox / PlayStation icon packs
  (`tools\padicons\packs`).
- **Downloaded by the installer**: the **SMT IV HD 1.3** texture pack (652 MB, Google Drive), the build tools (with
  `winget`) and the [3dsrecomp](https://github.com/fearkov/3dsrecomp) recompiler.
- DLSS only works on NVIDIA RTX cards; on other cards the installer says so and the game uses the internal resolution.
- `SMTIV_PC.exe --install <1-9>` installs straight away with that option.

### Manual install (advanced)

What the installer does, for those who prefer the command line: [Rust](https://rustup.rs) with the
`stable-x86_64-pc-windows-gnu` toolchain, MinGW-w64 GCC (MSYS2 `mingw-w64-ucrt-x86_64-gcc`, in
`C:\msys64\ucrt64\bin`), git and Python 3; then, in this folder:

```
cargo build-game "C:\path\Shin Megami Tensei IV.3ds"
cargo build --release --manifest-path launcher\Cargo.toml
```

`Build Mikado.bat` does the same and copies `SMTIV_PC.exe` to this folder. The HD pack can also be linked with
`powershell -ExecutionPolicy Bypass -File tools\install_hd_pack.ps1 -Pack "C:\path\SMT IV HD 1.3"`, and the icons made
with `python -I tools\padicons\make_icons.py "<rom.3ds>" "<HD pack folder or ->" tools\padicons\packs\Xbox_UI.pak
tools\padicons\packs\PS4_UI.pak mods\00040000000E5C00\icons`.

## Launcher

`SMTIV_PC.exe` (code in `launcher\`) is the installer and the launcher, in the same style as Monado's (Xenoblade)
launcher:

| Tab | What it has |
|---|---|
| **Graphics** | quick preset (More FPS = 720p / Balanced = 1080p / More quality = 4K), fullscreen, window size (auto, 720p, 1080p, 1440p, 4K), internal resolution (720p = 3x 1200x720, 1080p = 5x 2000x1200, 1440p = 6x 2400x1440, 4K = 9x 3600x2160, or a 1x to 9x multiplier), filter, top screen shape (5:3 / 16:9 / 21:9, which turns on the widescreen code), **NVIDIA DLSS upscaler** (mode, model, missing DLLs warning with a button to copy them, and whether the GPU is supported), screen layout and the bottom screen's size/position, FPS 30/60/120, V-Sync, FPS in the title bar; advanced: GPU, texture packs, Vulkan/OpenGL and **Precompile shaders** |
| **Controls** | button icons (auto / Xbox / PlayStation / 3DS), connected controller, keys and controller buttons for each 3DS button (click and press), restore defaults. **The prompts' icons follow the bindings**: with the 3DS's X on the bottom button, the X prompt shows A (Xbox) / × (PS); the launcher remakes the icons when saving or playing |
| **Audio and language** | volume, mute, the 3DS system language, the launcher's language |
| **Translations** | the translations in `translations\`, which one to use (or none), install (copy a folder), prepare (also automatic on PLAY), the translation's credits |
| **Mods** | texture packs (on/off), install the HD pack, make the Xbox/PS icons from the `.pak` files, enhancements and cheats (multipliers, Easy Recruit, alignment...) |
| **Install** | the 9 install options, the ROM, the PC check, the install with progress and log, and the credits and licenses |

**PLAY** saves the settings and, when there are new shader variants, precompiles them first (progress bar, with
**Skip**). The game records the variants it meets (PICA200 state, no game data) in
`cache\zakuro\pipelines\00040000000E5C00.seed`; `mikado.exe <rom> --precompile` compiles them into Vulkan's cache.
Also: **Save settings**, **Defaults**, **Make report** (logs + settings in `reports\`, no saves) and **Exit**.

## Where the data lives

Everything stays inside the project folder (a portable install, marked by the `.mikado` file), nothing in `%APPDATA%`:

| Folder | Contents |
|---|---|
| `config\settings.toml` | settings (FPS, V-Sync, resolution, layout, icons, controls) |
| `save\` | game saves (`save\user\savedata`), save states, cheats, logs |
| `mods\00040000000E5C00\` | HD pack (`textures\hd`, downloaded by the installer or a junction to the pack's folder) and icons (`icons\xbox`, `icons\playstation`) |
| `cache\` | compiled shaders |

To back up your saves, copy the `save` folder. None of these folders go into the repository (`.gitignore`).

## Controls

Xbox, PlayStation and other controllers work (positional mapping: the 3DS's A is the right button). Keyboard:
A/B/X/Y = X/Z/S/A, L/R = Q/W, Start/Select = Enter/Backspace, D-pad = arrows, Circle Pad = I/J/K/L, touch = mouse.
F7/L3 bottom screen, F9 layout, F10 swap screens, F11 fullscreen, F5/F8 save/load state, Tab fast-forward.

## Status

See [`docs/dev/HANDOFF.md`](../dev/HANDOFF.md) for what was checked in game and what wasn't.

## Credits and license

- **Shin Megami Tensei IV** © ATLUS / SEGA. *Shin Megami Tensei* is a trademark of Atlus. The `SMTIV_PC.exe` icon is
  official *Shin Megami Tensei IV* art © ATLUS. A fan project, not affiliated with Atlus, SEGA, Nintendo or NVIDIA.
- **Port**: smt4-recomp (felip / Invictus-potens, MIT), Zakuro and 3dsrecomp (fearkov).
- **NVIDIA DLSS**: this program uses the NVIDIA DLSS SDK and the NVIDIA Streamline SDK 2.14.16 © NVIDIA Corporation.
  NVIDIA, RTX and DLSS are trademarks of NVIDIA Corporation. Licenses in `third_party\streamline` (`license.txt`,
  `3rd-party-licenses.md`, `bin\x64\nvngx_dlss.license.txt`).
- **PT-BR translation v1.0**: **Equipe Amala**. Project lead: Zeros7. Translation: AceDefective, alliekya, Castaway,
  flancatto, Guin, Haikiryu, Silver, Syn, Tequila Sunset, Vic, xtremegat. Review: deuce, ElevenWAV Violeta, Hyan,
  JackieDesgrace, Nicki Wazolski, Nova, Verhalt, zix65. Image and video editing: ElevenWAV Violeta, Zeros7. Testers,
  collaborators and the team's Discord: `Leia isso.txt`, in the translation's folder, and [`CREDITS.md`](../../CREDITS.md).
- **HD textures**: the SMT IV HD 1.3 pack (Citra / Azahar format), by its authors.
- **Xbox / PlayStation icons**: the Xbox_UI.pak and PS4_UI.pak packs from GameBanana, by their authors.
- **Vulkan headers**: Khronos (Apache-2.0 / MIT).

Full credits for all third-party content are in [`CREDITS.md`](../../CREDITS.md); sources and licenses in
[`NOTICE.md`](../../NOTICE.md); changes to third-party files in [`docs/UPSTREAM.md`](../UPSTREAM.md). MIT license
([`LICENSE`](../../LICENSE)) for this project's code.
