# Exit Game

[MIKADO] T140. Shin Megami Tensei IV has no way to quit on a PC: the 3DS closes a game from its HOME menu. The port
adds an **Exit Game** item to the game's own menus, drawn and handled as the items beside it.

## Title menu (done)

A fifth item, **Exit Game** (with the PT-BR translation: **Sair do Jogo**), under Add-On Content, with its help line
("Close the game." / "Fechar o jogo.").

| What | Where (v1.2.0, v1.0.0) | Change |
|---|---|---|
| The items: name and help line | `title/TitleTable.tbb`, first table, 86-byte entries (22-byte name, 64-byte help) | a fifth entry, added at load time by `zakuro-core/src/mods.rs` (`port_files`) over the table the other layers leave (the game's or the translation's), into `cache/port_romfs` |
| Drawing them | `f_002CA7FC`: `for i in 0..4`, name at `obj + 0x40/0x44 + i*8` | the loop goes to 5 (`0x002CAB64` / `0x002CAAF0`); the fifth's x is the fourth's and its y the fourth's plus the third-to-fourth spacing (`obj + 0x60` holds other fields) |
| The cursor | `f_001E9990`: up/down ±1, then `(c + 4) & 3` | wraps by 5 (`0x001E9EB0` / `0x001E9DBC`) |
| A on an item | `f_001E9990`: `cmp r0, #0..#3`, the fourth falls through to nothing | A on the fifth calls `mikado_exit_game` (`0x001EA2DC` / `0x001EA1E8`) |

The hooks are in `overrides/exit.c`, the patches in `tools/build/src/patch.rs`, their addresses in
`tools/build/src/version.rs`. `mikado_exit_game` (src/main.rs) asks Zakuro's frontend to close the window, as its close
button does (`zakuro::request_exit`). Touch: the four items have touch areas from the screen's layout; the fifth has
none yet (keyboard and controller only).

## Burroughs menu (done)

A seventh button right of Play Log, **Exit Game** / **Sair do Jogo**, its icon Save's with the arrow pointing right,
its help line "Close the game." / "Fechar o jogo.", plain and highlighted like the others; A closes the game.

The camp menu is data-driven: `camp/CampComTable.tbb` holds the commands (100 bytes each: action, page it shows on,
page it opens, flags, help line, conditions); the Burroughs page is 9 (Save 0x25, Load 0x26, Apps 0x1A, StreetPass
0x31, Difficulty 0x27, Play Log 0x29). A button is the base sprite 0x22 of `tex/commandmenu.ttd` (group 0x1D), plus
the icon and label sprites `f_002CCC28(action, &icon, &label, variant)` gives (variant 1: the highlighted label).
Sprite records are 20 bytes at 0x22E0 (u, v, w, h, x and y offsets, ...), the texture `tex/stex/commandmenu/
menu_icon001.stex`. The action chosen is read at `0x003327E4` (`f_00331ECC`). Action 0x35 is a camp state already;
Exit Game takes 0x36.

| What | Where | Change |
|---|---|---|
| The command | `camp/CampComTable.tbb` | a copy of Play Log's entry (its conditions), action 0x36, its help line in the table's language |
| Its sprites | `tex/commandmenu.ttd`, 770 records | 4 more (0x302..0x305): icon and small label, icon and big label (highlighted), the texture list and names moved down |
| Their pixels | `menu_icon001.stex`, LA8 512x256, a corner nothing uses (148,4 / 148,32 / 148,48) | the icon: Save's arrow mirrored about its box's diagonal (pointing right, its faded tail left) over its platform; the labels: letters of the atlas's own labels (EN: Edit, Expendable, Gun, Talk, Item; PT-BR: Salvar, Mido, Carregar, Reg. Jogo), cut where their white is least (a dynamic program knowing the words), on one baseline, the big labels' outline drawn again round them, squeezed to the box like the game's long labels |
| HD | the HD pack's picture of the atlas, or the translation's (`port/textures`) | the same drawn at 4x from the HD letters; the console's size is the HD shrunk 4x |
| Sprites for the action | `f_002CCC28` (v1.0.0 `0x002CCB78`), `cmp r0, #0x35` then a jump table | at its return for actions past it (`0x002CCC30` / `0x002CCB80`): `smt4_camp_sprites` |
| A on it | `0x003327E8` / `0x00332A1C`, the action kept at sp+4 | `smt4_camp_choose` closes the game |

`tools/padicons/make_exit.py` (Python, standard library, like the icons) writes all of it into
`cache/port_assets/en` or `cache/port_assets/<translation>` (romfs/ and textures/); the launcher runs it on PLAY when
it's missing or the translation was prepared again; the runtime lays it over the game (`mods.rs port_assets`) and
loads its textures (`loader.rs`). Without Python the game runs without the button.
