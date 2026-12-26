# Setting up Mikado Single Screen

You build the game on your own PC, from your own copy. Nothing of the game is in this project, and without a copy of
your own it does nothing. The installer does the work: you choose your game file and press a button.

## What you need

- Windows 10 or 11 (64-bit), a graphics card with Vulkan, 8 GB of memory, about 12 GB of free space, and internet the
  first time.
- Your own decrypted copy of *Shin Megami Tensei IV*, the **US** version, as a `.3ds` or `.cci` file. The installer says
  so if a file is the wrong game or still encrypted.
- No programming tools. The installer gets the ones that are missing (Rust, GCC, Git, Python).

## Install

1. Download [Mikado-Single-Screen.zip](https://github.com/jim7687/Mikado-Single-Screen/releases/latest) and unzip it
   into a normal folder, such as `C:\Games\Mikado`. Not OneDrive, not Program Files.
2. Put the game file in a folder of its own. **Leave the v1.2.0 update out**: the single screen only knows the game as it
   was released. With the update in the folder the game runs too, but shows both screens.
3. Close your browser, games and other big programs. With little free memory the build can take well over an hour.
4. Open `SMTIV_PC.exe`. Windows may say it doesn't know the program: **More info**, then **Run anyway**. If you'd rather
   not run a program from the internet, `Build Mikado.bat` makes the same one from the source, once
   [Rust](https://rustup.rs) and [MSYS2](https://www.msys2.org)'s GCC are installed.
5. It opens on the install page, with "Game + HD textures + new features" already picked. Press **Choose the ROM...**, then
   **Install**. It takes 20 to 40 minutes. The PC check marks what will be downloaded, and says it if something is
   missing. The DLC is optional.
6. Press **PLAY**.

### The install options

| Option | HD textures | PT-BR translation | NVIDIA DLSS | Xbox / PlayStation icons and Exit Game |
|---|:-:|:-:|:-:|:-:|
| 1. Just the game | | | | |
| 2. Game + HD textures | ✔ | | | |
| 3. Game + translation | | ✔ | | |
| 4. Game + HD textures + translation | ✔ | ✔ | | |
| 5. Game + DLSS | | | ✔ | |
| 6. Game + HD textures + DLSS | ✔ | | ✔ | |
| 7. Game + new features | | | | ✔ |
| **8. Game + HD textures + new features** (picked at first) | ✔ | | | ✔ |
| 9. Everything | ✔ | ✔ | ✔ | ✔ |

You can come back later and install another option: only what is missing is done. DLSS needs an NVIDIA RTX card.

If a download fails, install again. The icon packs can also be put in place by hand: `Xbox_UI.pak` and `PS4_UI.pak` go in
`tools\padicons\packs`, and a translation's folder goes in `translations`. The
[original Mikado](https://github.com/StarHelel/Shin-Megami-Tensei-IV-PC-Recompiled) has them.

## New versions

When `SMTIV_PC.exe` opens, it asks GitHub in the background whether there is a newer version. Without internet, or with
nothing new, you won't notice. When there is one, a box says what changed: **Update** does everything, **Later** leaves it
for the next time you open the launcher, and PLAY works as always.

- Update downloads about 40 MB, checks it, puts the new files in and rebuilds the game. Most updates take a few minutes.
  The box says so when one takes as long as the first install.
- `save`, `mods` and your settings are not touched. If you changed the two layout files in `config`, your copies are kept in
  `config\old`.
- If the download or the build fails, the version you had comes back.
- By hand: close the game, unzip the new version over the old folder, open `SMTIV_PC.exe` and press **Finish**.
- The end of the **Install** tab has the version you have, **Check now**, and a switch to turn the check off. The check only
  reads a small file from this project's releases. Nothing about you or your game is sent.
- A folder made with `git clone` isn't checked: use `git pull`, then press **Finish** in the launcher.

## Settings and controls

The launcher's tabs have every setting. It starts at 1080p, 16:9 and 30 frames a second. If the game runs slowly, pick
**More FPS** in the **Graphics** tab. If your card is strong, **More quality** is 4K.

Xbox, PlayStation and other controllers work. The buttons go by their place: the 3DS's A is the one on the right.

| Key | |
|---|---|
| X, Z, S, A | the 3DS's A, B, X, Y |
| Q, W | L, R |
| Enter, Backspace | Start, Select |
| Arrows; I, J, K, L | D-pad; Circle Pad |
| F7, or pressing the left stick | the whole bottom screen; while exploring, the big map |
| F5, F8 | save and load a state |
| F9 | another screen layout |
| F11 | full screen |
| Tab | fast forward |
| Esc | the menu over the game |

## Where things are kept

Everything stays in the project's folder. `save` has your saves, so copy that folder to back them up. `config` has the
settings, `mods` the textures and icons, `cache` the compiled shaders.

## Working on it

With Git, `git clone` this project instead of downloading the zip, then install as above in that folder. Change things on a
branch of your own and open a pull request, so nobody's work gets overwritten.

| To change | Look in |
|---|---|
| Where things sit on the screen | `config\hud_layouts.txt` (explained at its top; restart the game to see a change) |
| Which screen is recognised as what | `config\hud_modes.txt` (the same) |
| How it is drawn | `third_party\zakuro\crates\zakuro-gpu` and `third_party\zakuro\crates\zakuro` |
| The launcher and installer | `launcher` |
| The game's own code | `overrides`, and the patches in `tools\build\src\patch.rs` |

- [docs/dev/HANDOFF.md](docs/dev/HANDOFF.md) explains how everything works, newest first. Read it before changing code,
  and point your AI assistant to it if you use one. The `backup\` and `docs\dev\single-screen\` folders it mentions are
  not shared: they hold game pictures and old builds.
- After changing code, close the game and run `Build Mikado.bat`. It skips the long part once that is done, and makes
  `SMTIV_PC.exe` anew.
- F12 in the game saves both screens and a save state to `config\hud_captures`, to look into a problem later. Those files
  hold parts of the game, so don't post them.

## Never share

`code`, `target`, `.build`, `build`, `mods`, `cache`, `save`, `backup`, and everything in `config` except the two layout
files. They hold the game's code, its pictures or your own saves. Git leaves them all out by itself (`.gitignore`), so
send your changes through Git and never zip up the whole folder.
