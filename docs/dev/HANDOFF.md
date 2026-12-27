# Mikado — handoff (newest first)

## New versions: the launcher's update check (2026-12-26)

- **`launcher/src/update.rs`.** The launcher reads `releases/latest/download/update.toml` (curl, in a thread, 10 s at most)
  and compares it with `version.txt`. Update downloads the release's zip, checks its SHA-256, swaps the files that differ,
  starts the new `SMTIV_PC.exe --finish-update`, and that one builds the game. The old files and the old `mikado.exe` wait in
  `cache\update` and go back if anything fails; an update cut short is undone at the next start (`mend`).
- **`target\release\.mikado-version`**, written by tools/build, says which version the game was built from. When it isn't
  `version.txt`'s, the launcher offers to build again. That also covers a zip unpacked by hand: no more deleting `target`.
- **Every release needs**: `version.txt` raised, `SMTIV_PC.exe` built from the source as it is, and **`update.toml` next to the
  zip**, or nobody is told:

  ```toml
  version = "0.1.3"
  size = 39916035          # the zip's bytes
  sha256 = "..."           # the zip's
  changes = ["A few short lines", "of what is new"]   # six at most
  long = false             # true when overrides\ or RECOMP_REV changed: the code is converted again, 20 to 40 minutes
  ```
- To try one: serve a folder with `update.toml` and the zip, set `MIKADO_UPDATE_URL` to its address, and run a copy of the
  port with `SMTIV_PC.exe --update`.

## Ready to publish (2026-12-25)

- **What Git takes is what may be shared** (`.gitignore`): the source, the docs, `config\hud_layouts.txt` and
  `config\hud_modes.txt`. Those two are tracked, since the game reads them over the defaults built into it.
- **Nothing made of a game is in it any more.** The original Mikado carries the PT-BR translation (messages, textures and
  movies of the game), the Xbox / PlayStation button packs (they hold menu textures of Nocturne HD) and ATLUS's key art as
  the launcher's icon. Here the installer downloads the first two from the original, pinned to a commit and a release and
  checked by SHA-256 (`Step::Packs`, `Step::TranslationFiles`, `PACKS`, `ORIGINAL_SUM` in launcher `main.rs`). Files that
  are there already are used as they are. The icon is plain lettering, and the launcher's window takes the icon out of
  the player's own copy (`game_icon`). Zakuro's three game screenshots and the pictures linked in three documents are out.
- **A first start is the single screen**: layout `hud`, 16:9 with its widescreen code, 30 FPS, 1080p, the language of
  Windows, the install choice with HD textures and new features (`fill_defaults`, `preset`, `set_widescreen`,
  `FIRST_CHOICE`; zakuro's `settings.rs` has the same defaults for a program started without the launcher).
- **The v1.2.0 update doesn't go with the single screen**: its hooks and marks are v1.0.0 addresses (`HUD_PATCHES`). A game
  with its update gets the Overlay layout for as long as it runs, and says so (`in_force`, `layout_for` in zakuro
  `lib.rs`); the setting itself stays. There was no update to try it with here: only the choice is tested.
- **A translation's pictures**: the layouts know five of the game's textures by a hash of their bytes (`lift`, `hints`,
  `painted`, `speech`, `backdrop`), and the PT-BR translation has its own version of three of them. Without them the title
  menu showed the chosen row only, and the buttons kept their boxes. `smt4-translate build` now writes
  `<translation>\port\stand_ins.txt` (each translated texture and the game's own it is in place of; a font's sheets all
  go by its first), and `hud::stands_for` gives the layouts the game's own. So the layout files name the English game's
  textures only, for any translation. A translation prepared before there was such a list is prepared anew on PLAY.
- **Narrower than 16:9**: the pieces are sized by the screen's height, so two that only just fit side by side in 16:9 lay
  over each other at the 3DS's 5:3 (the quest log and the tavern's quest board). The word `narrow` in
  `config\hud_layouts.txt` shrinks a piece there by as much as the screen is narrower. 31 screens were looked at in 5:3.
- **60 FPS**: the single screen's pieces are cut from the real pictures and stay for the ones in between. Filmed without
  a window, picture by picture, walking, in a battle, on Mido's page and choosing a place: steady, and the pages change as
  at 30. 120 is untested.
- 3dsrecomp compiles as many files at once as the memory free when it starts allows (`compile.rs`: 600 bytes a byte of
  C, 1 GB kept back). With a game and a browser open that was one at a time.
- **Not checked**: a PC without Rust, GCC, Git and Python.

## Choices, places, level ups, explanations (2026-12-25)

Four things found wrong while playing. Originals of every file touched, and the program before:
`backup/town/` (helper scripts in `backup/town/scripts/`).

- **A choice to make is a bar for each row** (word `rows`; kinds `talk`, `parley`, `levelchoice`): the white panel the
  game draws it on is left out, and each row gets a dark bar from the screen's side that fades out past its words, the
  chosen one's darker and longer. The rows are measured from the letters while they are drawn (`hud.rs` `measure`,
  `Choice`; laid out by `backend/mod.rs` `bars`), so any number of them works. `clear` in place of `plate` keeps the
  game's own white.
- **The scene moves over for it** (`talk scene 56 ...`), the tail of the speech bubble with it (`Wants.tail`). Where a
  painting's picture ends it is mirrored (`parts::edge`, `edge` in `scene.frag`); the last number of a `scene` line says
  how far a scene built in 3D goes on. That took a wrong strip off the left edge of the shop pages too.
- **Places** (`place`): `over list` splits the bottom screen at the first row of the list, so the list, the picture of the
  place and its text are three pieces. The glow at the chosen place goes along with the scene.
- **Level ups** (`levelup`, `levelask`, `levelchoice`, `points`): one page through all the steps, with the bottom screen's
  list in place of the top screen's own stats. Burroughs speaking over it (2B9C6C on the top screen) is `levelask`. In
  a battle with the demon sheet on the top screen and no list yet, the page is opening: that is `raised`, nothing of
  the bottom screen. Its first picture flashed up in the party's places before.
- **Explanations** (`explain`, callers 116AB0, 116C4C and 116C74 on the top screen): nothing over them.
- **Battle's list** shows six rows at most, then scrolls; the sixth ends at row 141, the chosen command's button starts at
  142, so the pieces meet there.
- **A new skill** (`newskill`): 188294 is the cursor in the skills known, 187E3C the cursor on the new one, 1870C4 the list itself, also when a demon changes a skill of its own (Changed Skill).
- **Quests where they are given** (a tavern, no camp menu): the mark `quests` (caller 1A6CFC, the list itself) lays them
  out as `quest`. 290CAC and 290CDC alone are buttons other lists have too.
- **What a quest asks for**, over a choice (`talk`): a box above the answers' panel. Only what lies from row 36 on is an
  answer (`is_word`), the box is a fitted piece of its own above the bubble.
- **Choosing an ally** (`ally`): `glow` also leaves out the plain 79x126 line around whoever acts (`is_glow`, no
  texture). Up and down (d-pad and circle pad) go to the game as left and right there (`Upright` in zakuro's lib.rs), only
  on the single screen, not with the whole bottom screen (F7); a direction held across the change counts for neither.
- **The battle list and the commands** share rows 133 to 142: the sixth row reaches there, the chosen command swells up
  into it. `fitted_beside`/`under_a_list` (backend/mod.rs) give them to the list only when it goes on into them.
- **Some bosses' places are a flat painting, no 3D** (Alraune's): a page with art then takes a texture drawn all over the
  screen before anything else as its scene (`told` in hud/parts.rs), else the level up page isn't taken apart.
- **A boss talking in a battle** (Alraune) is `parley` by the bubble's own caller 1B7494 (top). Not by sheet E: the bar with
  an attack's name is drawn from it too.
- **Who fights along with the party** (Jonathan, Walter) has a bar of their own, 212x16 at x 54 of the bottom screen: row
  172 while attacks play and while a demon is talked to, row 131 (half see-through) with commands up. A piece of each
  battle layout; its near-black name turns light (`is_helper` in hud.rs). Seen with Jonathan at 0 HP only.
- **A battle's party stands in a row along the foot** (since 2026-12-26, the user's choice), under the demons' feet, so it
  covers none of them; commands, description and list lie above it, and `target`'s description goes under the skill's bar on
  top, clear of the enemy's name. `Upright` only turns up/down while a layout has `ally`'s cards one under the other
  (`stacked`). The cards are 41 pixels higher while a demon is talked to, and so are the glow's sides (`is_glow`).
  `parley` keeps its column: the speech bubble has the foot. The column's files: `backup/play5`.
- **Relics found** (callers 2CA248, 2CA480, 2CA524 on the top screen) are `explain` too: no minimap over the list.
- **An empty slot** (`empty`, caller 1ED9E0 on the top screen): load and save with no hero to show, only the list and its bars.
- **Choosing an ally** (`ally`, callers 25CFBC, 25D2D8): the green light on the card is drawn after the commands' bar, so
  the cards are shown twice, `under` and `over`; `over 148 188 light` lets what only adds light shine on the card.
- **The pulsing frame** around the chosen card is left out by `<kind> glow <texture>` (told by its size too: an enemy's
  marker uses the same texture).
- **Pages over a painting** (quest, skills, status in a town, no 3D): `scene ... past <texture>` starts the page after
  the menu grid. Over 3D it changes nothing.
- **Checked** without a window: every step of these screens, the changes between them picture by picture, and 79 other
  saved screens against the program before (the same, but for the shops' left edge). `cmp.sh`/`cmp2.sh` do that.
  **Not seen**, for lack of a state: Burroughs's bubble at the very first level up, a choice beside a big portrait, and
  everything from Tokyo on.

## One screen everywhere (2026-12-24)

Every kind of screen is laid out as one page now; no `split` is left. Pictures: `docs/dev/single-screen/` (game pictures,
never publish). Originals of every file touched: `backup/pages/` (the old program too: `backup/pages/target/mikado.exe`).

- **The top screen taken apart** (zakuro-gpu `src/hud/parts.rs`, `raster/hardware.rs` `part_room`/`keep_scene`,
  `shaders/part.comp`, `scene.frag`, `kept.frag`): the game's own buffer stays exactly as it was; what it draws over its
  scene is drawn once more into one picture per part (`frame`, `art`, `text`, `speech`, `message`), and the presenter puts
  those where the layout says, over the scene. The scene can move over (`shift`, a lens shift with a 0.3 s glide, so a
  character stands clear of a list), be darkened or blurred. Kinds without a `scene` line never enter that code.
- **A bottom screen drawn from no textures is blank** (`hud::config::blank`, 0 to 3 textures): the black under a video.
  It counted as "not known" before and showed as a black square over the opening's video. `follow_bottom_screen` keeps
  it hidden between two screens too, while the last one's pieces are gone and the next one's not there yet. Program
  before this: `backup/boxes/target/mikado.exe`.
- **The bottom screen's fades** (`backend::piece_veil`, `parts::faded`): its pieces darken with the top screen, and fade
  out by what the bottom screen alone is darker, instead of standing there black. In every fade reached from the saves
  the game darkens both screens alike (the pictures are the same as before); only the start of a new game keeps the
  bottom one black alone, with nothing of it on show. Seen with a forced fade.
- **Config**: `config\hud_layouts.txt`'s header explains every word (`scene`, `top|frame|art|text|speech|message`,
  `clear`, `wide`, `band`, `rows`, `hints`, `over <top> <bottom>`, `over list`, `backdrop fill`); `config\hud_modes.txt` the rules and marks.
  The defaults in zakuro `lib.rs` (`HUD_LAYOUTS`, `HUD_MODES`) must stay the same text:
  `backup/pages/scripts/final_config.py` shows how both were written from one source.
- **The game's own message window** (untextured, 440 wide, middle at row 212, `is_message`) goes along the foot of every
  page with a scene, under the page's row of buttons, whose words then turn dark (`hints_low`, `hud::dark_hints`).
- **Page changes**: the last picture is held until the next page's pieces are cut, with a 0.13 s crossfade
  (`hold_page`, `turn_page`); a new piece waits 40 ms before it fades in; the game's full-screen fades (`veil`) are left
  out of the pieces and laid over the whole window instead.
- **The tap in the story's beginning** ("Please touch the icon.", the Gauntlet at the Aquila Statue Plaza, task 2ED5D0,
  kind `engage`): `touched_by_button` in zakuro `lib.rs` turns the A button into a touch there, and only there. Between
  New Game and the name entry nothing asks for a touch.
- **Name entry** (`naming`, caller 39750C) works with D-pad and buttons as the game has it; only its layout is new.
- **Right stick**: also presses the D-pad (gamepad.rs `sticks`), which turns the camera. **F7 / L3** on the field: the
  whole map big in the middle (`bigmap`), any other screen its whole bottom screen as before.
- Window title and icon are the game's, the pointer hides after 2 s of rest. **Not tested** (no window was opened): these
  three, and the right stick with a real controller.
- **Speed**: float.wgsl marked cells once per pixel into memory the CPU reads (2.4 ms a frame at 9x in battle); once per
  console pixel now, 0.4 ms.
- **Button icons**: the message windows' and speech bubbles' own "A" comes from `tex/stex/messagewindow/m_window001.stex`
  (RGBA4); make_icons.py draws it too now (`PAINTED`, `cityhash.FORMATS`).
- **Shaders**: `tools/hud/glsl2spv` (naga) compiles them: `glsl2spv <in.glsl|.wgsl> <out.spv> <vert|frag|comp>`.

Checking without a window (`backup/pages/scripts/`, paths inside are of the machine it was made on):
- More script steps: `final <name> [n]` (the finished 1920x1080 window, n pictures in a row), `state <name>`, `layouts
  <file>`, `probetop <name>`, `window <w> <h>`, `dump <name> <from> <length>`, `f7`. Screens are only followed when the
  script has a `final` line.
- `allboth.sh` renders every saved state (151 of them in 90 s, four side by side) and lists its kinds;
  `backup/pages/states/states.tar.gz` keeps 33 of the states (camp pages, Cathedral, fusion, shops, battle,
  negotiation, level ups, whisper, title pages, name entry, the Gauntlet).
- A state only loads later files rightly with the same replaced files in place (`cache/port_romfs`,
  `cache/port_assets/en`): a sandbox without them shows an empty camp menu after a battle. Not a bug of the port.
- Not seen yet, for lack of a save that far: Tokyo, terminals, the Hunter Association. They get the shop, place, talk or
  `other` page by the same rules.

## Overnight (2026-12-17): what the single-screen layout has seen, kept

- `config\hud_seen.txt`: every draw callback (`task`), sprite sheet (`sheet`) and sprite-drawing place (`caller`) the
  game ever ran, with the kind of screen it was first sorted into (`-` when it came from a recording and has not been
  seen since). Kept by `note_seen`/`save_seen` in zakuro-gpu `src/hud.rs`, fed by `follow_bottom_screen` (HUD layout
  with automatic switching only); saved off the game's thread at most every 5 s and only when something is new, and
  once more when the window closes. The first time, it takes in `hud_modes_log.txt` and `hud_modes_log.prev.txt`.
  `hud_modes_log.txt` still rotates; this file does not.
- `tools\hud\coverage.py` (Python, standard library): from `code\*.c`, the .3ds (ExeFS `.code` for who registers which
  function, RomFS `tex/sdds4TopDir.dat` for the sheets' names; the one in `record_screens.bat` by default) and
  `hud_seen.txt` plus every `hud_modes_log*.txt` in `config\` and `backup\`, it prints per sheet and per root cluster
  the draw sites (calls of the four sprite routines), how many were seen and not, the kinds, and the biggest families
  never seen. `py -3 -I tools\hud\coverage.py [--out report.txt] [--sites sites.csv] [--top 25]`. It only reads; what it
  prints comes from the game, so keep `--out`/`--sites` files out of the repository. Only routines that are hooked (a
  `mikado_hud_sprite` call in their C) or that have a logged site count as observable.
- All four sprite routines are hooked now (HUD_PATCHES in tools/build/src/patch.rs: f_002BF460, f_002BF558,
  f_002B0908, f_002B06A0, the same `mikado_hud_sprite(sheet, lr)` call), so every draw site is observable.
- Top or bottom: the task loop (f_00102F18, second pass) runs draw callbacks bucket by bucket in priority order; a
  task's priority is at task+0x20 (f_00118488, the constructor behind f_002C4C00/f_002C5978, stores r1 there and in
  bits 20+ of the task id at +0x28, which every id lookup uses as the bucket, so it never changes). The game's own
  tasks set the screen: Draw2SetTargetProc 0xE2 sets target 2, DrawDLCD2DBegin 0xE4 .. Draw2Proc 0x162 is the bottom
  screen; 0x65..0x85 and 0xCB..0xE1 the top's two eyes. Two more patches report the running task's priority around
  its callback (0x0010315C, 0 again at 0x00103164; the game's own running-task global `[0x4E3CF4+8]` is set and
  cleared at the same places). hud.rs `note_sprites` sets `TOP` (bit 31) on sheets and callers drawn outside
  0xE4..0x162; recordings write them as `top:<hex>`; a hud_modes.txt rule counts them only with a fourth word `top`.
  The "Load complete" / level-up messages (callers 116BDC, 116BFC, 116E40, 116E90, f_00116954) are the top screen's
  MESS_U task (0x81/0xDF), and sheet 28 is drawn by both Result DrawUp (top) and Result DDRAW (bottom), so those rules
  say `top` (results has both lines); the other callers marked are bottom tasks (btlUI DrawDown, Result DDRAW, MESS_D).
- A screen no rule tells apart (`other`) no longer shows the whole opaque bottom screen as a corner panel: it floats
  in the middle like `menu` (0.8, under the Macca box), its backdrop left out, on a dark plate. A piece line ending in
  `plate` turns on float.frag's feathered backing (HudPiece::plate, carried through `Shown::Piece` to vulkan.rs:
  FLOAT_PLATE 0.6, shadow FLOAT_PLATE_SHADOW 0.75 instead of 0.55); only `other` uses it. Before anything has been
  told apart (or with "Lay out each screen by itself" off from the start) the corner panel still shows; F7 / L3 still
  toggles the whole screen. The draws-*.txt of the F12 captures hold no other full-screen backdrop texture: besides
  6C4E5237A71752C1 (cloud and stripes in one texture) they draw fonts, sprite sheets and portraits; the dim fills and
  plain bands are untextured, so they cannot be filtered by texture. Only 9 captures have draws files (2 of them
  `other`); the remaining `other` PNGs show the same cloud backdrop.
- Pieces fade in one by one: zakuro-gpu `backend/mod.rs` keeps when each piece came (`pieces_since`); a piece the
  new layout has too, exactly the same (part, place, scale, layer, fit, plate), keeps its time, so the party's HP
  panels no longer blink as battle/action/target switch; only new pieces fade (0.18 s, `piece_fade`, carried in
  `Shown::Piece`'s last field). The portraits do still fade between battle and action, since battle shows them
  `under` (layer 1) and action on layer 0. Removed pieces vanish at once: the float picture is already the next
  screen's, so a fade-out would show the wrong picture unless the old one were copied and kept.
- F12 is now a report of the screen, one folder per press: `config\hud_captures\report-<unix seconds>[-n]\` with
  `bottom.png` and `top.png` (both screens at the internal resolution, read as before), `meta.txt` (`key=value`: the
  kind shown, what the current signals sort to, pending/manual/whole/blank/hide/float/split, tasks/groups/callers as
  in the recordings with `top:`, the bottom textures, the pieces in use (`current_hud_pieces`) and where they went in
  the window, window size, internal scale, layout, top_shape (widescreen), integer scale, filter, hud_map, panel and
  small-screen settings, then the game's report with the end of the log), `draws.txt` and `tex-<texture>-WxH.png`
  (the probe, from the next bottom picture, so they come a frame later and not at all while paused) and
  `game.state` (`System::save_state`, the same bytes as a slot's file: copy it to
  `save\states\<program_id>\<slot>.state` to load it with F8; no slot is touched). The screens and the state are
  taken on the game's thread when F12 is pressed; the PNGs and files are written by a thread (`write_hud_report`),
  and the toast says the folder, then "Report saved in ..." once written. The old loose `bottom-*.png` and
  `draws-*.txt` captures stay as they were; nothing in the repository reads them by name.
- Passive harvest (zakuro `src/harvest.rs`, `harvest_tick` after `follow_bottom_screen` in `interface()`): each new
  signals frame is pushed into a window of the last 30 bottom pictures (counts per item, so the union costs nothing);
  the signature is `<kind>-<FNV-1a 64 hex>` of the union's tasks (less `harvest::AMBIENT`, the 60 engine tasks over
  95 % of the time in all three recordings), groups and callers (with `top:`), the kind sorted from that union by
  today's hud_modes rules. Once a signature has stayed 1 s and is new (no `meta.txt` in its folder), both screens are
  read (`read_screen_scaled`, the only work on the game's thread, at most every 2 s) and a "hud harvest" thread
  shrinks them to 2x native (640x480 / 800x480) and writes `config\hud_harvest\<signature>\bottom.png`, `top.png`,
  `meta.txt` (signature, kind, window and last-frame lists, textures, showing/whole/layout, the kind's split/hide/
  solid/key/over and pieces, the pieces shown, scales), and a line `<signature> <first seen unix> <kind>` in
  `config\hud_harvest\index.txt`. Later visits (120 s apart, or a later run) add `bottom-2.png`/`meta-2.txt`... up to
  3 per signature. No save state (megabytes each; F12 keeps one). Off with the setting "Keep a picture of each new
  screen" (`hud_harvest` in settings.toml, under the HUD layout's options) or `MIKADO_HARVEST=0`. It runs in every
  layout, also with automatic switching off; headless never calls it.
- float.frag averages up to 4x4 bilinear taps (no more than 1.5 texels apart, from dFdx/dFdy and textureSize) where a
  piece is drawn smaller than its picture (at 9x internal resolution most are), one tap as before where it is drawn
  as big or bigger; the shadow and the denser panels are as they were.

- Offline layout check, `hudatlas` (zakuro-gpu `src/bin/hudatlas.rs`): lays out every kept picture, harvested ones
  (`config\hud_harvest\<signature>\meta[-n].txt`, `bottom[-n].png`, `top[-n].png`), F12 report folders and the old
  loose `bottom-<stamp>-<kind>[-<n>tex].png` captures, by the *current* `config\hud_modes.txt` and `hud_layouts.txt`
  and the layout settings of `config\settings.toml` (top shape, minimap part, panel size, small screen; only read).
  From `third_party\zakuro`: `cargo +stable-x86_64-pc-windows-gnu run --release -p zakuro-gpu --bin hudatlas --
  [--out <folder>] [--root <Mikado folder>] [--size 1280x720] [--backdrop key|opaque] [--top-shape console|16:9|21:9]
  [--only <text>]`. It writes `<name>.png` per picture (the window, 1280x720 by default), `sheet-NN.png` (up to 16
  tiles, 4 across, each captioned `<number> <kind now> (WAS <kind kept>)`) and `index.txt` (kind kept -> kind now,
  the plan, how the floating picture was made, the source) into `cache\hud_atlas` unless `--out` says where; game
  pictures, so keep them out of the repository. About 20 s for the 33 captures. Its own tests:
  `cargo test --release -p zakuro-gpu --bin hudatlas`.
  - Shared, not copied: the parsing, sorting and plan moved from zakuro `lib.rs` into zakuro-gpu `src/hud/config.rs`
    (`HudLayouts`, `HudModes`, `HudMark`, `HudPlan` with `HudLayouts::plan`, `blank`, `parse_list`); `apply_hud` and
    `follow_bottom_screen` use them, the defaults `HUD_LAYOUTS`/`HUD_MODES` and their tests stay in `lib.rs`. In
    `backend/mod.rs` `layout_with` and `fitted` are pub, the fitting and placing of pieces is the pure `pieces_placed`
    (`hud_pieces_placed` feeds it the globals), and the HUD's side by side split is resolved in `layout()` rather than
    inside `layout_with`. float.frag's constants are `FLOAT_PAD`, `FLOAT_SHADOW`, `FLOAT_DENSE`, `FLOAT_PLATE`,
    `FLOAT_PLATE_SHADOW` there, used by vulkan.rs and the tool.
  - The look is float.frag on the CPU (bounds inset half a texel, layers, up-to-4x4 covering, dense, the 3x3 shadow,
    the plate, fade 1, premultiplied blending) and float.wgsl's key/band on the bottom picture; the top screen and
    whole/solid parts are bilinear like present.frag's smooth filter. Without a kept top screen a dark grid stands in.
  - Limits: kept pictures are the bottom screen *as shown* (backdrop drawn, no alpha), while pieces float from what is
    drawn over the backdrop. A picture with alpha, or `under.png`/`over.png` beside it (premultiplied, as float.wgsl
    cuts them; nothing writes them yet), is used as it is. Otherwise `--backdrop key` guesses: a mostly black picture
    loses its black; the cloudy grey one its clouds (per 10x10 block, the bright end of its plain grey pixels is the
    cloud level; darker pixels become a see-through dark panel, brighter or coloured ones stay). Light panels as light
    as the clouds (the description box, the button bar) turn dark with their dark text, so that text reads badly in
    the atlas though not in the game. Without `over.png`, pieces ending in `over` (the battle's fitted skill list) are
    empty, as float.frag draws them with nothing over the split, and `index.txt` says so; `fit` pieces fit to what
    anything covers. Old loose captures recorded nothing of what ran, so their kind is the one in their name. Harvested
    snapshots sort by their `last_*` lists (the picture kept, as the game sorts a frame) rather than the window's, and
    list their tasks without `harvest::AMBIENT`; no rule uses one of those today, so the kinds match.

## Session 1j (2026-12-09): SMTIV_PC.exe, the installer in the launcher

- The launcher is now `SMTIV_PC.exe` (launcher/Cargo.toml `[[bin]]`), copied to the port's root; its icon is the
  official SMT IV key art (credited to ATLUS). `Instalar Mikado.bat` and `Play Mikado.bat` are gone.
- Install tab (`tab_install`, `Install`, `Step`, `CHOICES` in launcher/src/main.rs): 9 choices, the PC check, the steps
  run one after the other (winget tools, HD download, `cargo build-game`, DLSS DLLs, translation tool, translation,
  icons, Exit button), the progress, the log, credits. `apply_parts` turns off what wasn't picked (`exit_game`,
  `button_icons = "console"`, `upscaler = "off"`, `translation = ""`, the HD pack moved to `disabled`).
- Bundled: `translations/Shin Megami Tensei IV PT-BR v1.0`, `tools/padicons/packs/*.pak`,
  `third_party/streamline/bin/x64/*.dll` (see NOTICE.md).
- Not yet tested: a full install on a clean PC (winget installs, the 20-40 min build from scratch).

## Session 1i (2026-11-10): install for players

- Was installing simple enough for less experienced players? It wasn't (cargo, MSYS2, PowerShell
  and Python commands by hand). Now: `Instalar Mikado.bat` installs the tools with winget and opens the launcher, whose
  first-time setup picks and checks the ROM and builds the game with a progress bar (T150).
- Not verified: the installer on a clean PC (here everything was already installed) and a whole build started from the
  setup screen.

## Session 1h (2026-11-10): DLSS shaking

- The picture shook with DLSS, most in the 2D scenes. Measured on ShadowPlay videos and on short
  gdigrab captures of a 900x500 region (the whole 4K desktop captures at ~12 fps): numpy phase correlation for global
  shifts (none), and a per-pixel frame-to-frame change map: the edges of the 2D pictures flickered, the bottom screen
  (no DLSS) didn't.
- Sweeps through files read at run time (since removed): jitter sign/axes/scale didn't fix it; motion vectors scaled
  to 0 did. Cause: the motion was once per frame, halved for the two pictures shown, though frame interpolation often
  doesn't draw the 2D pictures in between; and the flat pictures under a slowly moving camera did better with none.
  Fix in the velocity pass (T125). The velocity pass also called device_wait_idle every frame; it now stages its
  vertices in the batch's ring.
- Not verified: a long play session in 3D with DLSS after T125 (the field's motion view looks as before).

## Session 1g (2026-11-10): Exit Game

- Title menu: 5 items (patches in the generated C, overrides/exit.c); the table's fifth entry added at load time.
- Burroughs menu: a camp command 0x36 with its own icon and labels (tools/padicons/make_exit.py into
  cache/port_assets/<en or translation>), launcher runs it on PLAY. `mikado_exit_game` (src/main.rs) closes the window.
- Reverse engineering kit (scratch, not committed): Capstone in a venv, `armdis.py` (disassembly with literals),
  `xref.py` (literal and ADR references), `callers.py`, `relocate.py` (v1.2.0 -> v1.0.0 addresses by masked
  instruction match; it reproduces version.rs's known pairs). The generated C in `code/` names every instruction.
- `smt4-translate` got `dump-code`, `dump-file`, `grep-romfs`, `stex-png` for looking into the game (outputs never
  shared).
- Not done: touch for the title menu's fifth item (its four have touch areas from the screen's layout); the "Version
  1.1" text slightly overlaps the fifth item's highlight bar.

## Session 1f (2026-11-10): translations

- `translations/<name>/` holds a Luma3DS-layout translation; the runtime finds `romfs/` and `code.ips` in it (or in a
  folder named by the title id, any depth). `translation = "<name>"` in settings.toml picks it.
- The PT-BR v1.0 code.ips is for **v1.0.0** (it overwrites full-width Shift-JIS text, "None" → "Nenhuma"); the port
  runs v1.2.0, whose code differs in 2.97 MB of 3.6 MB. `smt4-translate build` moves it (`<translation>/port/code.ips`);
  without the update the original applies. Its check: every moved pointer points at the same bytes as in v1.0.0.
- `port/textures`: translated textures over the HD pack. Ordering of texture layers: icons, translation, HD pack.
- The Bash tool's heredocs ate backslashes (`\t`, `\b`, `\r` became control characters) in `Build Mikado.bat` and
  `make_icons.py`: edit through script files (scratchpad) or the Edit tool. Both were repaired.
- Not verified: a long play session in Portuguese (event text, battles, DLC text), the game without the update with a
  translation, the 40 `.bam` models the translation changes (their textures aren't redrawn over the HD pack).

## Session 1e (2026-11-10): DLSS

- Streamline (Vulkan, manual hooking) through `zakuro-gpu/dlss/dlss.cpp`, built with MinGW g++ (static libstdc++)
  when the toolchain is GNU or `VULKAN_SDK` is set. DLLs next to `target/release/mikado.exe`.
- SMT IV draws the top screen at 480x400 and the display transfer halves it (factor 2x1): depth and jitter follow the
  factor. Depth goes through a device-local buffer (host-visible memory gave 9 fps).
- Motion vectors: CPU-shaded positions with the *interpreter* (the shader JIT crashed on SMT IV's shaders). The frame
  before's positions are the same draw's (interpolation's key + place) from the last frame, else re-shaded with the
  frame before's uniforms. The frame boundary is `Gpu::frame_done` with interpolation on, the new own batch without.
- Debug: create `cache/dlss_show_motion` (or `MIKADO_DLSS_SHOW_MOTION`) to see the motion vectors instead of the
  picture (red right, green down, blue left/up); `MIKADO_NO_VELOCITY` skips the velocity pass; `MIKADO_DLSS_LOG`
  makes Streamline verbose.
- Verified: DLAA / Quality at 60 fps (4K output, RTX 4060 Ti, model 4.5); field motion correct, no ghosting seen.
  Battle demons are 2D sprites composed into a 256x256 texture: their quads don't move, which is right.
- Not verified: Balanced / Performance in a long session, 120 FPS with DLSS, a non-RTX GPU (should write
  `unsupported` and fall back to the internal resolution).
- Pitfall: Windows' execution policy blocks `.ps1` scripts; test input scripts ran through `powershell -Command`.

## Session 1d (2026-11-09): resolutions and icons that follow the bindings

- Internal resolution names: 720p 3x, 1080p 5x (2000x1200, no 4.5x), 1440p 6x, 4K 9x (renderer limit raised to 9x;
  seen at 59.8 fps). `window = "WxH"` sets the window in physical pixels.
- `tools/padicons/make_icons.py --map a=South,...` draws each 3DS letter as the glyph of the controller button the
  player bound it to; the launcher remakes the icons on Save / PLAY when `mods/<tid>/icons/mapping.txt` differs from
  the `[pad]` bindings (needs Python and the packs kept in `mods/<tid>/icons/source/`). Keyboard keys are not drawn.

## Session 1c (2026-11-09): launcher and shader precompilation

- `launcher/` is now the Mikado launcher (egui, like Monado's ImGui one): Graphics / Controls / Audio and language /
  Mods tabs, PLAY, save, defaults, report, quit; PT/EN/ES. It edits `config/settings.toml` (keeps keys it doesn't
  know) and `save/cheats/<tid>.txt` (`*citra_enabled` lines); `config/launcher.toml` holds the ROM and its language.
  `--shot <png> <tab>` renders a tab (screenshots were checked for every tab).
- Precompilation: the game adds the pipeline keys it compiles to `cache/zakuro/pipelines/<tid>.seed` (every 16 and at
  exit; translated vertex stages stored as the interpreter's); `mikado.exe <rom> --precompile` compiles the seed into
  the Vulkan cache, writing `cache/precompile_progress.txt`. PLAY precompiles first when `cache/precompile_done.txt`
  doesn't match the exe size + seed count. Verified: 48 variants, 8 compiled in 2 s; PLAY → progress bar → game.
- The game is started without a console; its output goes to `save/stderr.log` (precompile: `save/precompile.log`).
- Zakuro-gpu's renderer tests need `--features vulkan` (187 pass); without it they're left out.

## Session 1b (2026-11-09): portable install

Settings, saves, mods and caches moved into the project folder (`config/`, `save/`, `mods/`, `cache/`), found from the
program upwards by the `.mikado` marker (or `MIKADO_ROOT`). The old `%APPDATA%\zakuro` and `%LOCALAPPDATA%\zakuro`
were renamed `zakuro.moved-to-mikado` after their contents were copied. Verified: the run log reads the mods from
`mods\00040000000E5C00` and writes `save\zakuro.log`; zakuro tests 59 + 150 + 4 pass.

## Session 1 (2026-11-09): built and running

Machine: Windows 11, RTX 4060 Ti, 3840x2160 display at 60 Hz (75 max). Build: `cargo build-game` from the
`.3ds` + v1.2.0 update `.cia` + DLC `.cia`; Rust 1.99 (windows-gnu), MSYS2 GCC 16.

### Verified in the game (logs in `build/run*.log`, not committed)
- **Recompiled update code runs:** "running the recompiled code linked in, 114704 entry points". Needed 3dsrecomp
  df82e6e (ABI 5) and `with_origins` in `src/main.rs`; with c3f21f9 Zakuro interpreted everything.
- **Update v1.2.0** attached, **DLC** 18 of 18 contents loaded.
- **HD pack:** 1576 pictures (8 duplicates left out). **Icons:** Xbox pack layered over it; prompts read B / Y / LB where
  the 3DS has A / X / L.
- **Frame rate:** 120 FPS with V-Sync off: 119.6 pictures shown, 59.8 game frames a second (game speed unchanged).
  120 with V-Sync on a 60 Hz display: holds 60 and warns (it would otherwise run the game at half speed). 60: frame
  interpolation on; 30: off.
- **Overlay layout** (default): top screen fills the window, bottom one at the lower right corner; input works.

### Not verified
- 120 FPS on a real 120 Hz+ display with V-Sync on (the code path is the same as V-Sync off, gated by refresh rate).
- PlayStation icons in game (same code path as Xbox; texture previews checked).
- F7 / L3 hiding the bottom screen (layout math unit-tested), the new menu entries (built, not clicked through).
- Long play sessions on this build (smt4-recomp reports 15 h+ stable on its own build).
- 120 FPS interpolation quality: the three pictures in between are drawn from twin phases swapped in the renderer;
  clears and display transfers go into every phase. A scene with render-to-texture effects could show artifacts:
  compare with 60.

### Pitfalls
- Root `Cargo.toml` must `exclude = ["third_party"]`, or Cargo makes Zakuro's crates members of the root workspace.
- `recomp-abi` in `Cargo.lock` must match Zakuro's (`cargo update -p recomp-abi --precise <Zakuro's lock rev>`).
- 3dsrecomp refuses an update `.cia`; the builder extracts its partition to `.build/update-v1.2.0.cxi`.
- The upstream smt4-recomp launcher clones and builds *upstream* smt4-recomp; it is not used. Use
  `Build Mikado.bat` / `Play Mikado.bat` (T060 open).

### Tests
- `tools/build`: `cargo test` (14, incl. version table, anchors, CIA reader).
- `third_party/zakuro`: `cargo test -p zakuro-gpu --lib` (138 pass, incl. overlay layout, layered packs, three
  interpolation fractions).
- `tools/padicons/cityhash.py` self-test; `make_icons.py` output checked against the HD pack's hash name.

## Lifted text (title menu)

The game draws its menu text near black, for a light grey backdrop. Floating leaves that backdrop out, so the text vanished over the dark title screen. A layout line `<kind> lift <texture>...` marks the draws from those textures, and only while the pieces float: `hardware.lifting` writes `tev[1].y` in the draw's uniform block.

The fragment shaders then turn each dark, unsaturated pixel to `0.94 - value`. Coloured text is unchanged.

The title's menu text is the font `433DBBC0F17E0AF3`; `99895490...` is the other font, and it draws the title's help line.

The shaders are patched SPIR-V. No GLSL compiler here can read raster.frag, so `tools/hud/lift_spirv.py` edits the compiled shader instead. Its inputs are the unpatched originals in `backup/lift/`. If raster.frag is ever recompiled, run it again on the new .spv files.

Only `title` uses lift for now. Kinds with light panels (load, menus) would turn their dark-on-light text white on white.

## Reaching screens without playing (headless scripts)

`MIKADO_SCRIPT=<file>` with `--headless <frames>` presses buttons and saves both screens at given frames. Run it with MIKADO_ROOT set to a sandbox that holds a copy of `config/` and `save/`, and with MIKADO_HARVEST=0. Script lines:

    1520 press a            # buttons held 6 frames, or `hold <n>`
    1650 shot load          # shots/load-top.png and shots/load-bottom.png, at 2x

The game runs at about 90 frames a second headless, and the title menu is up by frame 1500.

To preview a layout, put a shot pair in `<sandbox>/config/hud_harvest/<kind>-X/` with `top.png`, `bottom.png` and a meta.txt holding `kind=<kind>`. Then run `hudatlas --root <sandbox> --only <kind> --top-shape console`. hudatlas approximates `lift`.

More script steps:

    2300 bare skills        # from here on, the bottom screen is drawn as it would float for a kind
    2650 probe skill        # shots/skill-probe/: the next bottom screen's draws.txt and textures

`bare` draws the bottom screen without its backdrops (the global ones and the kind's own `<kind> backdrop` lines), with the kind's text lifted, over black. That is the game's real floating content. Each shot also writes `<name>-meta.txt` with the routines that ran. Copy it into a harvest meta.txt, and hudatlas sorts the screen exactly as the game does.

`<kind> backdrop <texture>... [-]` leaves out more textures for one kind. `-` stands for the draws with no texture (the title's grey panel is one).

The `skills` and `status` kinds are the camp menu's Skill and Status screens. On both, the top screen shows the demon's stats and art.

More kinds:
- `place`: choosing where to go in a town (routines 22AFF0 / 22B024). Laid out anew since, see the top of this file.
- `quest`: the camp menu's quest list (290CAC / 290CDC). Laid out anew since, see "One screen everywhere".
- `intro`: the title before its menu is drawn, marked by `titlemenu caller 2CA860`. It is hidden, because the bottom screen is black until then.

The camp menu (`menu`) is big in the middle. The title rows are centred under the title.

Scripts can walk: `press cup|cdown|cleft|cright hold <n>` pushes the circle pad (the D-pad turns the camera on the field).

- `equip`: the equipment list (1AE4C4 / 1AEA08 / 2DB150). Laid out anew since, see "One screen everywhere".
- The minimap's default part is the whole map, [3, 16, 292, 206], without the zoom buttons.

## Battle effect box (weakness hits) — fixed 2026-12-18
- Symptom: Bufu/Zan/Needle Shot etc. on a weakness drew a white/black box around the enemy.
- Cause: at battle start the game draws each enemy into a small Rgba4 picture (e.g. 1F0E9C00, 64x128): clear (alpha 1),
  model, then an alpha-only pass with blend `alpha = Min, factors Zero/One` and depth test LEQUAL, i.e.
  min(src*0, dst*1) = 0 on the background. The PICA applies blend factors before min/max; Vulkan's MIN ignores them,
  so the background stayed opaque and the effect drawn through the picture's alpha filled the whole rectangle.
- Fix: raster/hardware.rs `blend_equation` turns min/max with a zero factor into the equivalent ADD.
  blend.rs (CPU reference) now weighs min/max sides like the PICA; the GPU-vs-CPU blend test picks min/max factors
  from zero/one only (the cases the GPU is exact for). General min/max with other factors is still approximate.
- Script step `MIKADO_STATE=<game.state>` replays an F12 capture headless; battle captures live in config/hud_captures.

## Apps and Play Log (2026-12-18)
- They run the quest list's code (290CAC/290CDC) and were sorted as quest (split). A `plain` mark (HudMark::Plain)
  keeps a camp-menu screen on the menu layout: plain caller 33171C (Burroughs App), 194A7C/194B20 (Play Log).
- Later: Burroughs App got its own kind `apps` (caller 33171C), laid out like menu but `apps solid` (its grey panel
  kept: the names of apps not bought are grey, unreadable over the field). Play Log stays `plain` -> menu, floating.

## Native Burroughs App list, prototype (2026-12-18)
- `third_party/zakuro/crates/zakuro/src/skin.rs`, off unless `MIKADO_NATIVE_APPS=1`. The game's list task keeps running; each frame after
  run_frame (emulate) it reads [0x0043DC88] (list state), [0x004938E0] (app table TBCR/TBL1, 0x40 each), [0x00493900] (descriptions, 0x60 each),
  renders a panel with ab_glyph (Segoe UI Semibold from Windows) and egui paints it over the top screen; the bottom screen hides meanwhile
  (`Skin::showing` joins blank/hide in set_overlay_hidden). A popup (caller 1A2694) or a closed list gives the game's screen back.
- Headless: with the variable set, each `shot` also writes `<name>-skin.png` (800x480 panel).
- Missing: Bought flags, points left (not found in memory), popup states. Seen working in the window 2026-12-18 (sandbox root, the Apps capture as slot 1, F8): panel placed over the top screen, bottom hidden, Sort popup gives the game screen back, closing returns to the camp menu.
