# Credits

Mikado Single Screen is a fan project, not affiliated with ATLUS, SEGA, Nintendo or NVIDIA. Other people's work belongs
to them; the files included here keep their licences and credits. If something listed here is yours and you want a
different credit, or want it removed, please open an *issue*.

## The game

- ***Shin Megami Tensei IV*** © ATLUS / SEGA. *Shin Megami Tensei* is a trademark of ATLUS. Nothing of the game is in this
  project: each player builds the port from their own copy.

## The port

- **[Mikado](https://github.com/StarHelel/Shin-Megami-Tensei-IV-PC-Recompiled)** by StarHelel, MIT, commit `dec5bfc`: the
  PC port this project is a version of. The installer and launcher, the resolutions, frame rates, DLSS, button icons,
  translations, Exit Game and the two-screen layouts are its work. By its author's own account "made almost entirely with
  AI (Claude, through Claude Code), directed and tested by StarHelel".
- **[Zakuro](https://github.com/fearkov/zakuro)** by fearkov, MIT: the runtime that stands in for the 3DS (kernel,
  services, graphics, sound, input). In `third_party/zakuro/`, with changes.
- **[3dsrecomp](https://github.com/fearkov/3dsrecomp)** by fearkov: the static recompiler that turns the game's ARM code
  into C. Fetched from its own page when you build, and never redistributed.
- **[smt4-recomp](https://github.com/Invictus-potens/smt4-recomp)** by felip (Invictus-potens), MIT: the project Mikado
  started from (builder, overrides, asset tools, enhancements).
- **The single screen**, and what else this version changes: made almost entirely with AI (Claude, through Claude Code),
  directed and play-tested by a person. MIT.

## NVIDIA DLSS

This program uses the **NVIDIA DLSS SDK** and the **NVIDIA Streamline SDK 2.14.16** © NVIDIA Corporation. NVIDIA, RTX
and DLSS are trademarks of NVIDIA Corporation.

- DLLs included unmodified in `third_party/streamline/bin/x64/` (`sl.interposer.dll`, `sl.common.dll`, `sl.dlss.dll`,
  `nvngx_dlss.dll`, `NvLowLatencyVk.dll`), headers in `third_party/streamline/include/`.
- Licences: `third_party/streamline/license.txt` (Streamline, MIT), `third_party/streamline/3rd-party-licenses.md`,
  `third_party/streamline/bin/x64/nvngx_dlss.license.txt` and `reflex.license.txt` (NVIDIA RTX SDKs).

## PT-BR translation v1.0, by Equipe Amala

Released on 2023-12-30. Not in this project: the installer downloads it from the original Mikado when you pick an option
with the translation. The team's credits, from its `Leia isso.txt`:

- **Project lead:** Zeros7
- **Translation:** AceDefective, alliekya, Castaway, flancatto, Guin, Haikiryu, Silver, Syn, Tequila Sunset, Vic,
  xtremegat
- **Review:** deuce, ElevenWAV Violeta, Hyan, JackieDesgrace, Nicki Wazolski, Nova, Verhalt, zix65
- **Image and video editing:** ElevenWAV Violeta, Zeros7
- **Beta testers:** Jorge padarias, Madruga, clovesasd, Erick, Felipow, Jeffil, Marsh Touchdown, NinjaX, PHSticks,
  Siquie, smokejiro o entregador de gás, Torrente
- **Collaborators:** Monochrom, Megaflan, Fan Translations International, Hareon, Elite dos Quatro Traduções,
  Linkmadao, Brazil Alliance, Larie, Velvet Association, matheusito, Magall, Shin Megami Tensei Brasil, Grindingcast
- **The team's Discord:** https://discord.gg/xNBtcHgN4S

## Textures and icons

Neither is in this project: the installer downloads them when you pick an option that uses them.

- **"SMT IV HD" 1.3 HD textures** (Citra / Azahar format), by their authors.
- **Xbox / PlayStation icons**: the "Xbox UI" (`Xbox_UI.pak`) and "PS4 UI" (`PS4_UI.pak`) packs, GameBanana mods made for
  *Shin Megami Tensei III: Nocturne HD Remaster*, by their authors (CC BY-NC-ND). The port takes the button symbols from
  them, on the player's PC.

## Others

- **[Vulkan-Headers](https://github.com/KhronosGroup/Vulkan-Headers)** © The Khronos Group, Apache-2.0 OR MIT, in
  `third_party/vulkan/`.
- **Rust crates** (`Cargo.lock`): each under its own licence, mostly MIT / Apache-2.0, among them
  [egui / eframe](https://github.com/emilk/egui) and [gilrs](https://gitlab.com/gilrs-project/gilrs) in the launcher.
- **The launcher's icon** (`launcher/assets/`): the letters "IV" in Ubuntu Light (Ubuntu Font Licence). The window's own
  icon, once you have chosen your game file, is the one in that file.
- **MinGW-w64 GCC** (MSYS2), used for the build: GPL with the runtime exception.
- References (no code copied): Monado (the Xenoblade Chronicles DE recompilation), Citra / Azahar (texture pack format
  and hashing), melonDS (screen layouts), zeldaret's Ocarina of Time 3D decompilation, TriAevum, MM3D-PC and the
  Recompendium list.

Licence and origin details in [`NOTICE.md`](NOTICE.md); changes to other people's files in
[`docs/UPSTREAM.md`](docs/UPSTREAM.md).
