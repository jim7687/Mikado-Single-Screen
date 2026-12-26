# Mikado Single Screen

*Shin Megami Tensei IV* (Nintendo 3DS) as a native Windows game, with its two screens laid out as one.

This is a version of **[Mikado](https://github.com/StarHelel/Shin-Megami-Tensei-IV-PC-Recompiled) by StarHelel**, which
is the PC port itself. It runs on **[Zakuro](https://github.com/fearkov/zakuro)** and is built with
**[3dsrecomp](https://github.com/fearkov/3dsrecomp)**, both by **fearkov**, and it goes back to
**[smt4-recomp](https://github.com/Invictus-potens/smt4-recomp) by felip**. Without their work there would be nothing
here. This version adds the single screen, and everything the original Mikado has is still in it.

The single screen is made from the menus the game itself draws, rearranged rather than rebuilt.

For Linux, Steam Deck, or a version played through to an ending, have a look at
**[Masakado](https://github.com/K1ngst0m/Masakado) by K1ngst0m**, a separate single-screen port of the same game.

> [!IMPORTANT]
> **No game files.** This project contains nothing of *Shin Megami Tensei IV* and nothing else that belongs to ATLUS,
> SEGA or Nintendo: no game code, pictures, sound or text. **On its own it does nothing.** You need your own dump of the
> game (USA version, decrypted), and your PC builds the program from it. There is no ready-made game to download here,
> because that would contain the game, and no help with getting or decrypting a copy.

> [!IMPORTANT]
> **Made with AI.** Nearly all of this project's code was written by AI (Claude, through Claude Code), directed and
> play-tested by a person. AI was used to build the program, not to make anything in the game: **no art, menus, text,
> music or voices were generated or redrawn with AI.** What you see is the game's own, read from your copy, and the
> optional HD textures, which other people made. [AI use](#ai-use) says exactly what that covers. If you would rather not
> use AI-assisted software, for ethical or any other reasons, that is a good reason to skip this project.

*Português: a [página do Mikado original](docs/upstream/README.mikado.pt-BR.md). O instalador também está em português.*

## Install

### [⬇ Download Mikado Single Screen](https://github.com/jim7687/Mikado-Single-Screen/releases/latest/download/Mikado-Single-Screen.zip)

1. **Unzip it** into a normal folder, such as `C:\Games\Mikado`. Not OneDrive, not Program Files.
2. **Open `SMTIV_PC.exe`.** If Windows says it doesn't know the program: **More info**, then **Run anyway**.
3. **Press Choose the ROM...** and pick your own game file. Keep it in a folder without the v1.2.0 update.
4. **Press Install** and leave it to work. It gets the tools it needs and builds the game on your PC. That takes 20 to 40
   minutes, only the first time, and longer if the PC is short of memory.
5. **Press PLAY.** From then on, open `SMTIV_PC.exe` and press PLAY.

You need Windows 10 or 11 (64-bit), a graphics card with Vulkan, 8 GB of memory, about 12 GB of free space, internet the
first time, and **your own decrypted copy of *Shin Megami Tensei IV* (USA)**, as a `.3ds` or `.cci` file.

**New versions**: when `SMTIV_PC.exe` opens it asks GitHub whether there is a newer version, and shows what changed with an
**Update** button. That downloads it and rebuilds the game, which usually takes a few minutes. Your saves and settings
stay. Nothing about you is sent, and the check can be turned off at the end of the **Install** tab.

Stuck, or curious about the options and controls? [SETUP.md](SETUP.md) goes through it step by step.

## What the single screen does

- **One page instead of two screens.** Exploring, dialogue, battles, shops, quests, the Cathedral of Shadows, skills,
  equipment, level ups, saves and the title menu each have a layout of their own.
- **Made of the game's own pieces.** The lists, cards, icons and portraits are the ones the game draws. The program
  places them on one screen, over the game's own scenes.
- **No touch screen needed.** It plays with a controller or the keyboard. The one place so far where the story asks for
  a touch works with the A button, and the right stick turns the camera.
- **The map** sits in a corner while you explore. F7, or pressing the left stick, makes it big. On any other screen the
  same button shows the whole bottom screen.
- **PlayStation or Xbox buttons** in the game's prompts, following your controller.
- It starts in **16:9 at the game's own 30 frames a second**. The launcher has the other settings.

> [!NOTE]
> **The single screen works best in 16:9**, which is how it starts and what its menus were laid out for. The 3DS's own
> screen shape works too, with less room. **Top screen shape** in the launcher's **Graphics** tab switches between them.

> [!NOTE]
> The single screen is made for the game as it was released, **without the v1.2.0 update**. If the update is in your
> game's folder, the game still runs, but shows both screens the way the original Mikado does.

## Everything Mikado already had

| | |
|---|---|
| **Resolution** | 1 to 9 times the 3DS's, up to 4K |
| **HD textures** | the SMT IV HD 1.3 pack, downloaded and installed for you |
| **Button icons** | Xbox, PlayStation or 3DS, following your button settings too |
| **Frame rate** | 30, 60 or 120 a second, the game's speed unchanged |
| **Widescreen** | 16:9 and 21:9 |
| **NVIDIA DLSS 4 / 4.5** | on RTX cards |
| **Exit Game** | in the title menu and in the Burroughs menu |
| **Translations** | Brazilian Portuguese by Equipe Amala, or others in Luma3DS's format |
| **Two-screen layouts** | the bottom screen in a corner, side by side, stacked and more (F9) |
| **Update v1.2.0 and DLC** | read from your game's folder |
| **Enhancements** | Macca, EXP and App Point multipliers, Easy Recruit, alignment and others, all off at first |

The [original's page](docs/upstream/README.mikado.md) explains each of these in detail.

## What is in here, and what isn't

| Where it comes from | What |
|---|---|
| **In this project** | The source code, the launcher `SMTIV_PC.exe` (built from [`launcher`](launcher)) and NVIDIA's DLSS files |
| **You bring it** | The game |
| **The installer downloads it, always** | 3dsrecomp, from its author's page, and the build tools that are missing (Rust, GCC, Git, Python) |
| **The installer downloads it, if you pick an option that uses it** | HD textures (652 MB), the Xbox and PlayStation icons (2 MB) and the Portuguese translation (114 MB) |
| **Made on your PC, never to be shared** | The game's program and everything else the build makes |

The icon packs and the translation come with the original Mikado. They are partly made of ATLUS's games, so this project
doesn't carry them: the installer gets them from the original's page when they are needed.

## AI use

In short: AI wrote the code. It made nothing that you see, read or hear in the game.

**Written by AI**

- Nearly all of this version's code, its tests and its documents, this page included, by Claude (Anthropic) through Claude
  Code. That includes the launcher and the short messages the port shows over the game. A person decided what to make,
  judged the results and played the game with them. The code has not been reviewed line by line by a programmer.
- The original Mikado, which its author describes as "made almost entirely with AI" in the same way.

**Not made by AI**

- The game's pictures, portraits, menus, icons, text, music, voices and videos. They come from your copy, and nothing in
  this project generates, redraws, translates or rewrites them with AI.
- The look of the single screen. The program moves, resizes, trims or leaves out pieces that the game itself draws. It
  darkens, blurs or mirrors the game's own scene behind them, puts plain shading behind text, and turns dark text light
  where it would be hard to read. So the arrangement differs from the 3DS, and the artwork doesn't.
- The Exit Game button in the Burroughs menu, which is put together on your PC from the game's own letters and its Save
  icon.

**Optional parts you may want to know about**

- **HD textures**: a pack by other people. They don't say how they made it, so AI upscaling can't be ruled out. The
  install options without HD textures leave it out.
- **NVIDIA DLSS**: NVIDIA's AI upscaler. It is off, unless you pick an install option with DLSS or turn it on yourself.
- **[docs/UPSCALE.md](docs/UPSCALE.md)**: an older guide to enlarging the portraits yourself with an AI upscaler. Nothing
  here does that for you.
- **60 and 120 FPS** are not AI frame generation. The pictures in between are worked out from where the game places
  things.

The copy of Zakuro in here has AI-written changes, marked `[MIKADO]` in the code. fearkov has not reviewed or endorsed
them, and Zakuro's own rules ask for a human review of any AI-assisted code. Please don't take this project's problems to
Zakuro, 3dsrecomp, smt4-recomp or the original Mikado. [Report them here](../../issues) instead.

## What has been checked

- **Played** from the start of the game to the first quests, and every screen met on the way checked on saved states.
- **With the Portuguese translation**: the title menu, the menus, the town and a conversation.
- **The installer**: every step has been run, on a PC that already had the build tools.
- **Not seen yet**: everything from Tokyo on. Those screens follow the same rules, and some may still look wrong. F7
  always brings back the whole bottom screen.
- **Not tried with the single screen**: the DLC, DLSS and 120 FPS. 60 FPS was only checked in a few scenes.
- **Not tried at all**: installing on a PC that has none of the build tools yet, and the v1.2.0 update.

When you report a problem, a picture of the screen and the launcher's **Make report** file help most. The F12 reports in
`config\hud_captures` hold parts of the game: don't post those.

## Rules

- Use only your own copy of the game.
- Never publish or share the game in any form, or anything the build makes from it: the program, the `code` folder,
  extracted files, icon and texture packs, saves.
- This is a fan project, not affiliated with or endorsed by ATLUS, SEGA, Nintendo or NVIDIA.

[CONTRIBUTING.md](CONTRIBUTING.md) has the full rules.

## Credits and licence

- ***Shin Megami Tensei IV*** © ATLUS / SEGA.
- **[Mikado](https://github.com/StarHelel/Shin-Megami-Tensei-IV-PC-Recompiled)**: StarHelel.
- **[Zakuro](https://github.com/fearkov/zakuro)** and **[3dsrecomp](https://github.com/fearkov/3dsrecomp)**: fearkov.
- **[smt4-recomp](https://github.com/Invictus-potens/smt4-recomp)**: felip (Invictus-potens).
- **PT-BR translation**: Equipe Amala, led by Zeros7.
- **HD textures**: the authors of SMT IV HD 1.3. **Button icons**: the authors of the "Xbox UI" and "PS4 UI" packs on
  GameBanana.
- **NVIDIA DLSS**: this program uses the NVIDIA DLSS SDK and the NVIDIA Streamline SDK 2.14.16 © NVIDIA Corporation.
  NVIDIA, RTX and DLSS are trademarks of NVIDIA Corporation.

[CREDITS.md](CREDITS.md) has everyone's names, [NOTICE.md](NOTICE.md) the sources and licences, and
[docs/UPSTREAM.md](docs/UPSTREAM.md) what was changed in other people's code. This project's own code is under the
[MIT licence](LICENSE), like Mikado, Zakuro and smt4-recomp. That covers the code, not the game.
