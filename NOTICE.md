# NOTICE

Mikado Single Screen is an independent fan project, not affiliated with or endorsed by Atlus, SEGA, Nintendo or NVIDIA. *Shin Megami
Tensei* is a trademark of Atlus. This repository contains no game code, assets or keys (see `CONTRIBUTING.md`,
Article I). Players build it from their own decrypted copy.

## Derived work

| Component | Origin | Licence | Where |
|---|---|---|---|
| The PC port this is a version of (installer and launcher, layouts, frame rates, DLSS, icons, translations, Exit Game) | [Mikado](https://github.com/StarHelel/Shin-Megami-Tensei-IV-PC-Recompiled) by StarHelel, commit `dec5bfc` | MIT | the whole repository |
| Builder, overrides, launcher, asset tools | [smt4-recomp](https://github.com/Invictus-potens/smt4-recomp) by felip, commit `349a707` | MIT | repository root, `tools/`, `overrides/`, `launcher/` |
| 3DS runtime (kernel, services, PICA200 → Vulkan, audio, input) | [Zakuro](https://github.com/fearkov/zakuro) by fearkov, commit `4bae63f` | MIT | `third_party/zakuro/` |
| NVIDIA Streamline SDK headers | [NVIDIA Streamline](https://github.com/NVIDIA-RTX/Streamline) | MIT (`third_party/streamline/license.txt`) | `third_party/streamline/include/` |
| NVIDIA Streamline / DLSS DLLs (`sl.interposer.dll`, `sl.common.dll`, `sl.dlss.dll`, `nvngx_dlss.dll`, `NvLowLatencyVk.dll`), SDK v2.14.16 | [NVIDIA Streamline](https://github.com/NVIDIA-RTX/Streamline) © NVIDIA Corporation | MIT (Streamline) and the NVIDIA RTX SDKs license (`bin/x64/nvngx_dlss.license.txt`, `reflex.license.txt`); redistributed unmodified inside this app, attributed in the launcher's credits and the README as the DLSS SDK license asks | `third_party/streamline/bin/x64/` (the installer copies them next to `mikado.exe`) |
| Launcher icon (`launcher/assets/icon.ico`, `icon.png`) | the letters "IV" set in Ubuntu Light | drawn for this project; the font is under the Ubuntu Font Licence | `launcher/assets/` |
| Vulkan headers | [Khronos Vulkan-Headers](https://github.com/KhronosGroup/Vulkan-Headers) | Apache-2.0 OR MIT (`third_party/vulkan/LICENSE`) | `third_party/vulkan/include/` (for the DLSS bridge) |

Every edit to a copied file is marked `[MIKADO]` and listed in `docs/UPSTREAM.md`.

## Fetched at build time (not in this repository)

| Component | Licence | Use |
|---|---|---|
| [3dsrecomp](https://github.com/fearkov/3dsrecomp) by fearkov, commit `df82e6e` | none stated | translates the game's ARM code to C on the user's machine; never redistributed |
| Rust crates (Cargo.lock) | various (MIT / Apache-2.0 mostly) | build |
| MinGW-w64 GCC (MSYS2) | GPL with runtime exception | C compiler |

## The user's own downloads (never redistributed)

The original Mikado carries the PT-BR translation and the button packs. They hold parts of ATLUS's games, so here the
installer downloads them from the original's page instead, checked by their SHA-256.

| Component | Use |
|---|---|
| Shin Megami Tensei IV PT-BR v1.0 translation (Luma3DS layout: `code.ips`, romfs files), by Equipe Amala (project lead Zeros7; full credits in its `Leia isso.txt`) | the game in Brazilian Portuguese, for the options with the translation; into `translations\Shin Megami Tensei IV PT-BR v1.0` |
| "Xbox UI" / "PS4 UI" button packs (UE4 `.pak`, made for SMT III Nocturne HD), GameBanana, by their authors, CC BY-NC-ND | the button symbols, for the options with the new icons; into `tools\padicons\packs` |
| "SMT IV HD" texture pack 1.3 (Citra / Azahar format) | HD textures, downloaded by the installer (Google Drive) into `mods\00040000000E5C00\textures\hd` |
| Other fan translations (Luma3DS layout) | the game in another language; kept in `translations\`, what the port makes of them (`port\`) derives from the game: never committed |

## Reference only (no code copied)

Monado (Xenoblade Chronicles DE recomp: the project rules), Citra / Azahar (texture pack format and hashing), melonDS
and Citra (screen layouts), the zeldaret OoT3D decompilation, TriAevum, MM3D-PC and the Recompendium list of 3DS ports.
