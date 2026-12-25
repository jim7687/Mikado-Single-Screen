//! Patches 3dsrecomp's generated C at sites that aren't function entries, so a
//! RECOMP_OVERRIDE can't reach them. Step 5 of the build runs this after
//! every `3dsrecomp port`; on its own, from the project root:
//!
//!     cargo build-game --patch-only
//!
//! Each patch is anchored on the instruction comment 3dsrecomp writes before
//! the code for each ARM instruction ("/* ADDRESS OPCODE */"), so it fails
//! loudly instead of patching the wrong place if a new port moves things
//! around. Re-running is a no-op.
//!
//! Then the patched files are recompiled with the flags 3dsrecomp uses and put
//! into code/librecomp.a, so `cargo build` picks them up. CC and AR pick the
//! compiler and archiver (default gcc and ar, MinGW-w64's on Windows).
//!
//! [MIKADO] HUD: HUD_PATCHES are the single-screen layout's hooks, which tell
//! it which screen the game shows (zakuro-gpu's hud.rs); v1.0.0 only.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::version::{self, GameVersion};
use crate::{fail, run, sorted_files};

/// the flags 3dsrecomp compiles generated code with (src/compile.rs)
const CFLAGS: [&str; 4] = ["-O2", "-ffp-contract=off", "-fno-math-errno", "-w"];

const DECLS: [&str; 14] = [
    "extern uint32_t smt4_boost_exp(Context *ctx, uint32_t gain);\n",
    "extern uint32_t smt4_boost_demon_exp(Context *ctx, uint32_t address);\n",
    "extern uint32_t smt4_widen_aspect(Context *ctx, uint32_t bits);\n",
    "extern uint32_t smt4_talk_debug(Context *ctx, uint32_t index, uint32_t value);\n",
    "extern uint32_t smt4_title_items(Context *ctx);\n",
    "extern uint32_t smt4_title_item_y(Context *ctx, uint32_t item, uint32_t p);\n",
    "extern uint32_t smt4_title_item_x(Context *ctx, uint32_t item, uint32_t p);\n",
    "extern uint32_t smt4_title_wrap(Context *ctx, uint32_t cursor);\n",
    "extern void smt4_title_choose(Context *ctx, uint32_t cursor);\n",
    "extern void smt4_camp_sprites(Context *ctx, uint32_t action, uint32_t icon, uint32_t label, uint32_t lit);\n",
    "extern void smt4_camp_choose(Context *ctx, uint32_t action);\n",
    "extern void mikado_hud_task(Context *ctx, uint32_t task);\n",
    "extern void mikado_hud_sprite(Context *ctx, uint32_t sheet, uint32_t caller);\n",
    "extern void mikado_hud_drawing(Context *ctx, uint32_t priority);\n",
];

#[derive(Clone, Copy)]
pub struct Patch {
    pub desc: &'static str,
    /// the instruction comment it's anchored on
    pub anchor: &'static str,
    /// the text right after it
    pub old: &'static str,
    pub new: &'static str,
}

pub const PATCHES: [Patch; 16] = [
    Patch {
        desc: "hero EXP from battle results: hero.exp(r1) + gain(r0) at 0x0018CF84",
        anchor: "/* 0018CF84 E0817000 */",
        old: "    uint32_t m = reg0_;",
        new: "    uint32_t m = smt4_boost_exp(ctx, reg0_); /* smt4-recomp: EXP multiplier */",
    },
    // the gain is boosted where it's loaded, and written back, because
    // 0x0018D230 later re-reads it through a pointer to undo the add
    Patch {
        desc: "demon EXP from battle results: load of results[0x35B8 + id*4] at 0x0018D190",
        anchor: "/* 0018D190 E5900000 */",
        old: "    uint32_t v = mem_read32(ctx, oa);",
        new: "    uint32_t v = smt4_boost_demon_exp(ctx, oa); /* smt4-recomp: EXP multiplier */",
    },
    Patch {
        desc: "widescreen: aspect (s1) on entry to the perspective builder at 0x002B761C",
        anchor: "/* 002B761C E92D4010 */",
        old: "    { uint32_t base = reg13_, p = base - 8, fin = base - 8;",
        new: "    vfp1_ = smt4_widen_aspect(ctx, vfp1_); /* smt4-recomp: widescreen */\n    { uint32_t base = reg13_, p = base - 8, fin = base - 8;",
    },
    Patch {
        desc: "widescreen: aspect (s3) on entry to the camera's SetPerspective at 0x002C1FFC",
        anchor: "/* 002C1FFC E92D4070 */",
        old: "    { uint32_t base = reg13_, p = base - 16, fin = base - 16;",
        new: "    vfp3_ = smt4_widen_aspect(ctx, vfp3_); /* smt4-recomp: widescreen */\n    { uint32_t base = reg13_, p = base - 16, fin = base - 16;",
    },
    // r4 is the talk context, oa = r4 + 0x22A8 + index * 4
    Patch {
        desc: "easy recruit: talk debug setting read by script native 0x0259 at 0x002F1298",
        anchor: "/* 002F1298 E59002A8 */",
        old: "    uint32_t v = mem_read32(ctx, oa);",
        new: "    uint32_t v = smt4_talk_debug(ctx, (oa - reg4_ - 0x22A8u) >> 2, mem_read32(ctx, oa)); /* smt4-recomp: easy recruit */",
    },
    // [MIKADO] T140: "Exit Game", a fifth item in the title menu (overrides/exit.c)
    Patch {
        desc: "exit game: the title menu draws 5 items, its loop's cmp r4, #4 at 0x002CAAF0",
        anchor: "/* 002CAAF0 E3540004 */",
        old: "    uint32_t b = 0x00000004u;",
        new: "    uint32_t b = smt4_title_items(ctx); /* mikado: exit game */",
    },
    Patch {
        desc: "exit game: a title menu item's y (r4 the item) at 0x002CA9D8",
        anchor: "/* 002CA9D8 EDD10A11 */",
        old: "    vfp1_ = mem_read32(ctx, p);",
        new: "    vfp1_ = smt4_title_item_y(ctx, reg4_, p); /* mikado: exit game */",
    },
    Patch {
        desc: "exit game: a title menu item's y (r4 the item) at 0x002CAA2C",
        anchor: "/* 002CAA2C ED960A11 */",
        old: "    vfp0_ = mem_read32(ctx, p);",
        new: "    vfp0_ = smt4_title_item_y(ctx, reg4_, p); /* mikado: exit game */",
    },
    Patch {
        desc: "exit game: a title menu item's y (r4 the item) at 0x002CAA6C",
        anchor: "/* 002CAA6C ED960A11 */",
        old: "    vfp0_ = mem_read32(ctx, p);",
        new: "    vfp0_ = smt4_title_item_y(ctx, reg4_, p); /* mikado: exit game */",
    },
    Patch {
        desc: "exit game: a title menu item's y (r4 the item) at 0x002CAAA8",
        anchor: "/* 002CAAA8 ED961A11 */",
        old: "    vfp2_ = mem_read32(ctx, p);",
        new: "    vfp2_ = smt4_title_item_y(ctx, reg4_, p); /* mikado: exit game */",
    },
    Patch {
        desc: "exit game: a title menu item's x (r4 the item) at 0x002CAA44",
        anchor: "/* 002CAA44 ED960A10 */",
        old: "    vfp0_ = mem_read32(ctx, p);",
        new: "    vfp0_ = smt4_title_item_x(ctx, reg4_, p); /* mikado: exit game */",
    },
    Patch {
        desc: "exit game: a title menu item's x (r4 the item) at 0x002CAA88",
        anchor: "/* 002CAA88 ED960A10 */",
        old: "    vfp0_ = mem_read32(ctx, p);",
        new: "    vfp0_ = smt4_title_item_x(ctx, reg4_, p); /* mikado: exit game */",
    },
    // r0 is the cursor plus 4 here, and r1 what & 3 takes off it
    Patch {
        desc: "exit game: the title menu's cursor wraps by 5, not & 3, at 0x001E9DBC",
        anchor: "/* 001E9DBC E0400001 */",
        old: "    uint32_t r = a - b;",
        new: "    uint32_t r = smt4_title_wrap(ctx, a - 4u); /* mikado: exit game */",
    },
    // only the cursors 3 and 4 get here; the game does nothing for 4
    Patch {
        desc: "exit game: A on the title menu's fifth item, at its cmp r0, #3 at 0x001EA1E8",
        anchor: "/* 001EA1E8 E3500003 */",
        old: "    uint32_t a = reg0_;",
        new: "    uint32_t a = reg0_; smt4_title_choose(ctx, a); /* mikado: exit game */",
    },
    // [MIKADO] T141: the Burroughs menu's Exit Game button (overrides/exit.c)
    Patch {
        desc: "exit game: the camp menu's icon and label for an action past 0x34, at f_002CCB78's return at 0x002CCB80",
        anchor: "/* 002CCB80 E12FFF1E */",
        old: "    RETURN_TO_A(reg14_);",
        new: "    smt4_camp_sprites(ctx, reg0_, reg1_, reg2_, reg3_); /* mikado: exit game */\n    RETURN_TO_A(reg14_);",
    },
    Patch {
        desc: "exit game: the camp menu's command chosen, kept at sp+4 at 0x00332A1C",
        anchor: "/* 00332A1C E58D0004 */",
        old: "    mem_write32(ctx, oa, reg0_);",
        new: "    mem_write32(ctx, oa, reg0_); smt4_camp_choose(ctx, reg0_); /* mikado: exit game */",
    },
];

/// [MIKADO] HUD: the single-screen layout's hooks (src/main.rs), which tell
/// it which screen the game shows by what its code runs. Only their v1.0.0
/// places are known, as are config\\hud_modes.txt's marks, so another
/// version is built without them and shows the whole bottom screen.
pub const HUD_PATCHES: [Patch; 7] = [
    Patch {
        desc: "single-screen layout: the task loop (f_00102F18) calling a draw callback, its blx r1 at 0x00103160",
        anchor: "/* 00103160 E12FFF31 */",
        old: "    { uint32_t v = reg1_; reg14_ = 0x00103164u;",
        new: "    mikado_hud_task(ctx, reg1_); /* mikado: single-screen layout */\n    { uint32_t v = reg1_; reg14_ = 0x00103164u;",
    },
    Patch {
        desc: "single-screen layout: the sprite routine's entry, its sheet (r1) and caller (lr), at 0x002BF460",
        anchor: "/* 002BF460 E92D4070 */",
        old: "    { uint32_t base = reg13_, p = base - 16, fin = base - 16;",
        new: "    mikado_hud_sprite(ctx, reg1_, reg14_); /* mikado: single-screen layout */\n    { uint32_t base = reg13_, p = base - 16, fin = base - 16;",
    },
    // [MIKADO] HUD: the game's other sprite routines, which look a sprite up
    // and submit it as f_002BF460 does (f_002B0188, f_002AF8D0) and take its
    // sheet in r1 too; called the same, so their callers are told apart alike
    Patch {
        desc: "single-screen layout: the multi-part sprite routine's entry, its sheet (r1) and caller (lr), at 0x002BF558",
        anchor: "/* 002BF558 E92D4FFF */",
        old: "    { uint32_t base = reg13_, p = base - 52, fin = base - 52;",
        new: "    mikado_hud_sprite(ctx, reg1_, reg14_); /* mikado: single-screen layout */\n    { uint32_t base = reg13_, p = base - 52, fin = base - 52;",
    },
    Patch {
        desc: "single-screen layout: a sprite routine's entry, its sheet (r1) and caller (lr), at 0x002B0908",
        anchor: "/* 002B0908 E92D41F0 */",
        old: "    { uint32_t base = reg13_, p = base - 24, fin = base - 24;",
        new: "    mikado_hud_sprite(ctx, reg1_, reg14_); /* mikado: single-screen layout */\n    { uint32_t base = reg13_, p = base - 24, fin = base - 24;",
    },
    Patch {
        desc: "single-screen layout: a sprite routine's entry, its sheet (r1) and caller (lr), at 0x002B06A0",
        anchor: "/* 002B06A0 E92D40F0 */",
        old: "    { uint32_t base = reg13_, p = base - 20, fin = base - 20;",
        new: "    mikado_hud_sprite(ctx, reg1_, reg14_); /* mikado: single-screen layout */\n    { uint32_t base = reg13_, p = base - 20, fin = base - 20;",
    },
    // [MIKADO] HUD: which screen a sprite is drawn for. The task loop runs the
    // draw callbacks by their task's priority (kept at task+0x20, see
    // f_00118488), and the screen is set by its own tasks in between: 0xE2
    // sets the bottom one, 0xE4 to 0x162 draw on it. So the priority of the
    // task running is reported around its callback, and 0 after it.
    Patch {
        desc: "single-screen layout: the task loop's draw callback about to run, its task's priority (r4+0x20), at 0x0010315C",
        anchor: "/* 0010315C E5940028 */",
        old: "    uint32_t v = mem_read32(ctx, oa);",
        new: "    uint32_t v = mem_read32(ctx, oa); mikado_hud_drawing(ctx, mem_read32(ctx, reg4_ + 0x20u)); /* mikado: single-screen layout */",
    },
    Patch {
        desc: "single-screen layout: the task loop's draw callback returned, at 0x00103164",
        anchor: "/* 00103164 E1A05000 */",
        old: "    uint32_t m = reg0_;",
        new: "    uint32_t m = reg0_; mikado_hud_drawing(ctx, 0u); /* mikado: single-screen layout */",
    },
];

/// the patches for version, each with its anchor moved to the version's
/// place (T010); the single-screen layout's hooks for v1.0.0 only
fn patches_for(version: GameVersion) -> Vec<(Patch, String)> {
    let mut patches: Vec<(Patch, String)> =
        PATCHES.iter().map(|patch| (*patch, version::anchor(patch.anchor, version).unwrap_or_else(|e| fail(&e)))).collect();
    if version == GameVersion::V100 {
        patches.extend(HUD_PATCHES.iter().map(|patch| (*patch, patch.anchor.to_owned())));
    } else {
        println!("not patched: the single-screen layout's hooks, which are v1.0.0's (it shows the whole bottom screen)");
    }
    patches
}

fn find(haystack: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    haystack.get(from..)?.windows(needle.len()).position(|w| w == needle).map(|i| i + from)
}

fn count(haystack: &[u8], needle: &[u8]) -> usize {
    let mut n = 0;
    let mut at = 0;
    while let Some(i) = find(haystack, needle, at) {
        n += 1;
        at = i + needle.len();
    }
    n
}

/// what patching a file's text did
#[derive(Debug, PartialEq)]
pub enum Outcome {
    Patched,
    Already,
}

/// applies one patch to a file's text, anchor and all already checked to be
/// in it
/// [MIKADO] T010: anchor is the patch's, moved to the version's address
pub fn apply(text: &mut Vec<u8>, patch: &Patch, anchor: &str) -> Result<Outcome, String> {
    let shown = anchor;
    let anchor = anchor.as_bytes();
    let at = find(text, anchor, 0).ok_or_else(|| format!("{}: {} is gone", patch.desc, shown))?;
    // up to the next instruction comment
    let window_end = find(text, b"/*", at + anchor.len())
        .ok_or_else(|| format!("{}: nothing after {}", patch.desc, shown))?;
    let marker = patch.new.split("/*").next().unwrap_or("").trim().as_bytes();
    let near = &text[at..(at + anchor.len() + 400).min(text.len())];
    if find(near, marker, 0).is_some() {
        return Ok(Outcome::Already);
    }
    let window = &text[at..window_end];
    if count(window, patch.old.as_bytes()) != 1 {
        return Err(format!("{}: expected exactly one {:?} after {}", patch.desc, patch.old, shown));
    }
    let old_at = at + find(window, patch.old.as_bytes(), 0).unwrap();
    text.splice(old_at..old_at + patch.old.len(), patch.new.bytes());
    let missing: String = DECLS.iter().filter(|d| find(text, d.as_bytes(), 0).is_none()).copied().collect();
    if !missing.is_empty() {
        // before the first generated function
        let first = find(text, b"\nvoid f_", 0).ok_or("no generated function to put the declarations before")? + 1;
        text.splice(first..first, missing.bytes());
    }
    Ok(Outcome::Patched)
}

/// applies every patch; returns the files patched at all
fn patch_all(code: &Path, version: GameVersion) -> Vec<PathBuf> {
    let sources: Vec<PathBuf> = sorted_files(code, |name| name.starts_with("code") && name.ends_with(".c"));
    // [MIKADO] T010: each anchor at its place in the version recompiled
    let patches = patches_for(version);
    // the file each patch goes in, each read once
    let mut hits: Vec<Vec<usize>> = vec![Vec::new(); patches.len()];
    let mut texts: BTreeMap<usize, Vec<u8>> = BTreeMap::new();
    for (index, path) in sources.iter().enumerate() {
        let text = std::fs::read(path).unwrap_or_else(|e| fail(&format!("could not read {}: {e}", path.display())));
        let mut any = false;
        for ((_, anchor), files) in patches.iter().zip(&mut hits) {
            if find(&text, anchor.as_bytes(), 0).is_some() {
                files.push(index);
                any = true;
            }
        }
        if any {
            texts.insert(index, text);
        }
    }
    let mut changed = std::collections::BTreeSet::new();
    for ((patch, anchor), files) in patches.iter().zip(&hits) {
        let [index] = files[..] else {
            fail(&format!("anchor {anchor:?} found in {} files, expected 1", files.len()))
        };
        let name = sources[index].file_name().unwrap().to_string_lossy().into_owned();
        match apply(texts.get_mut(&index).unwrap(), patch, anchor) {
            Ok(Outcome::Already) => println!("already patched: {} ({name})", patch.desc),
            Ok(Outcome::Patched) => {
                println!("patched: {} ({name})", patch.desc);
                changed.insert(index);
            }
            Err(error) => fail(&error),
        }
    }
    for index in &changed {
        let path = &sources[*index];
        std::fs::write(path, &texts[index]).unwrap_or_else(|e| fail(&format!("could not write {}: {e}", path.display())));
    }
    texts.keys().map(|&index| sources[index].clone()).collect()
}

/// recompiles the patched files and the overrides into code/librecomp.a
fn rebuild(root: &Path, code: &Path, files: Vec<PathBuf>, cc: &str, ar: &str) {
    // overrides/*.c are recompiled too, so editing an override's body doesn't
    // need a new port. An override at a *new* address still does: port is
    // what points the callers and the entry table at it.
    let mut sources = files;
    // [MIKADO] T010: the copy moved to the version's addresses
    sources.extend(sorted_files(&code.join("overrides"), |name| name.ends_with(".c")));
    let mut objects = Vec::new();
    for path in &sources {
        let obj = code.join(format!("{}.o", path.file_stem().unwrap().to_string_lossy()));
        println!("compiling {}", path.file_name().unwrap().to_string_lossy());
        let mut args: Vec<std::ffi::OsString> = CFLAGS.iter().map(Into::into).collect();
        args.extend(["-I".into(), code.into(), "-c".into(), path.into(), "-o".into(), obj.clone().into()]);
        run(cc, &args, root);
        objects.push(obj);
    }
    // archive members are named after the file, so this replaces the objects
    // 3dsrecomp put there
    let mut args: Vec<std::ffi::OsString> = vec!["r".into(), code.join("librecomp.a").into()];
    args.extend(objects.iter().map(Into::into));
    run(ar, &args, root);
    for obj in &objects {
        let _ = std::fs::remove_file(obj);
    }
    println!("updated librecomp.a with {} object(s)", objects.len());
}

pub fn patch(root: &Path, cc: &str, ar: &str) {
    let code = root.join("code");
    // [MIKADO] T010: the version step 4 recompiled, and the overrides moved
    // to it again, so an edited override body is picked up
    let version = match std::fs::read_to_string(code.join(".mikado-version")) {
        Ok(text) => GameVersion::parse(&text).unwrap_or_else(|| fail(&format!("code/.mikado-version says {text:?}"))),
        Err(_) => GameVersion::V100,
    };
    println!("patching the {} code", version.name());
    crate::overrides_for(root, &code.join("overrides"), version);
    let files = patch_all(&code, version);
    rebuild(root, &code, files, cc, ar);
}

#[cfg(test)]
mod tests {
    use super::*;

    const GENERATED: &str = "#include \"recomp.h\"\n\nvoid f_0018CF00(Context *ctx) {\n/* 0018CF84 E0817000 */\n    uint32_t m = reg0_;\n    reg7_ = reg1_ + m;\n/* 0018CF88 E5847000 */\n    uint32_t m = reg0_;\n}\n";

    #[test]
    fn patches_once_and_declares() {
        let mut text = GENERATED.as_bytes().to_vec();
        assert_eq!(apply(&mut text, &PATCHES[0], PATCHES[0].anchor), Ok(Outcome::Patched));
        let s = String::from_utf8(text.clone()).unwrap();
        assert!(s.contains("/* 0018CF84 E0817000 */\n    uint32_t m = smt4_boost_exp(ctx, reg0_); /* smt4-recomp"));
        // only the one after the anchor, not the next instruction's
        assert!(s.contains("/* 0018CF88 E5847000 */\n    uint32_t m = reg0_;"));
        // the declarations go before the first function, once
        let decl = s.find("extern uint32_t smt4_boost_exp").unwrap();
        assert!(decl < s.find("void f_").unwrap());
        assert_eq!(s.matches("extern uint32_t smt4_talk_debug").count(), 1);
        // a second run changes nothing
        assert_eq!(apply(&mut text, &PATCHES[0], PATCHES[0].anchor), Ok(Outcome::Already));
        assert_eq!(String::from_utf8(text).unwrap(), s);
    }

    #[test]
    fn patches_the_v120_code_at_its_moved_anchor() {
        let moved = GENERATED.replace("0018CF84", "0018D084");
        let mut text = moved.as_bytes().to_vec();
        let anchor = version::anchor(PATCHES[0].anchor, GameVersion::V120).unwrap();
        assert_eq!(apply(&mut text, &PATCHES[0], &anchor), Ok(Outcome::Patched));
        // the v1.0.0 anchor isn't in the v1.2.0 code
        let mut text = moved.into_bytes();
        assert!(apply(&mut text, &PATCHES[0], PATCHES[0].anchor).unwrap_err().contains("is gone"));
    }

    #[test]
    fn the_single_screen_hooks_go_in_the_v100_code_only() {
        assert_eq!(patches_for(GameVersion::V100).len(), PATCHES.len() + HUD_PATCHES.len());
        assert_eq!(patches_for(GameVersion::V120).len(), PATCHES.len());
        let generated = "#include \"recomp.h\"\n\nvoid f_002BF460(Context *ctx) {\n/* 002BF460 E92D4070 */\n    { uint32_t base = reg13_, p = base - 16, fin = base - 16;\n    reg13_ = fin; }\n/* 002BF464 E1A04000 */\n    { uint32_t base = reg13_, p = base - 16, fin = base - 16;\n}\n";
        let mut text = generated.as_bytes().to_vec();
        let hook = &HUD_PATCHES[1];
        assert_eq!(apply(&mut text, hook, hook.anchor), Ok(Outcome::Patched));
        let s = String::from_utf8(text.clone()).unwrap();
        assert!(s.contains("/* 002BF460 E92D4070 */\n    mikado_hud_sprite(ctx, reg1_, reg14_); /* mikado"));
        // only after its anchor, not the next instruction's
        assert!(s.contains("/* 002BF464 E1A04000 */\n    { uint32_t base"));
        assert!(s.find("extern void mikado_hud_sprite").unwrap() < s.find("void f_").unwrap());
        assert_eq!(apply(&mut text, hook, hook.anchor), Ok(Outcome::Already));
        assert_eq!(String::from_utf8(text).unwrap(), s);
    }

    #[test]
    fn every_sprite_routine_reports_its_sheet_and_caller_alike() {
        let sprites: Vec<&Patch> = HUD_PATCHES.iter().filter(|patch| patch.new.contains("mikado_hud_sprite")).collect();
        let anchors: Vec<&str> = sprites.iter().map(|patch| &patch.anchor[3..11]).collect();
        assert_eq!(anchors, ["002BF460", "002BF558", "002B0908", "002B06A0"]);
        for patch in sprites {
            assert!(patch.new.starts_with("    mikado_hud_sprite(ctx, reg1_, reg14_); /* mikado: single-screen layout */\n"), "{}", patch.desc);
            assert!(patch.new.ends_with(patch.old), "{}", patch.desc);
        }
        let generated = "#include \"recomp.h\"\n\nvoid f_002BF558(Context *ctx) {\n/* 002BF558 E92D4FFF */\n    { uint32_t base = reg13_, p = base - 52, fin = base - 52;\n    reg13_ = fin; }\n/* 002BF55C E1A04000 */\n}\n";
        let mut text = generated.as_bytes().to_vec();
        let hook = &HUD_PATCHES[2];
        assert_eq!(apply(&mut text, hook, hook.anchor), Ok(Outcome::Patched));
        let s = String::from_utf8(text.clone()).unwrap();
        assert!(s.contains("/* 002BF558 E92D4FFF */\n    mikado_hud_sprite(ctx, reg1_, reg14_); /* mikado"));
        assert_eq!(apply(&mut text, hook, hook.anchor), Ok(Outcome::Already));
    }

    #[test]
    fn the_task_loop_reports_the_priority_of_the_task_drawing() {
        let generated = "#include \"recomp.h\"\n\nvoid f_00101308(Context *ctx) {\n/* 0010315C E5940028 */\n    { uint32_t base = reg4_, oa = base + 0x28u;\n    uint32_t v = mem_read32(ctx, oa);\n    reg0_ = v; }\n/* 00103160 E12FFF31 */\n    { uint32_t v = reg1_; reg14_ = 0x00103164u; }\n/* 00103164 E1A05000 */\n    {\n    uint32_t m = reg0_;\n    reg5_ = m;\n    }\n/* 00103168 E5D80010 */\n    uint32_t m = reg0_;\n}\n";
        let mut text = generated.as_bytes().to_vec();
        for hook in &HUD_PATCHES {
            if hook.new.contains("mikado_hud_drawing") || hook.new.contains("mikado_hud_task") {
                assert_eq!(apply(&mut text, hook, hook.anchor), Ok(Outcome::Patched), "{}", hook.desc);
            }
        }
        let s = String::from_utf8(text.clone()).unwrap();
        assert!(s.contains("uint32_t v = mem_read32(ctx, oa); mikado_hud_drawing(ctx, mem_read32(ctx, reg4_ + 0x20u)); /* mikado"));
        assert!(s.contains("/* 00103160 E12FFF31 */\n    mikado_hud_task(ctx, reg1_); /* mikado"));
        assert!(s.contains("    uint32_t m = reg0_; mikado_hud_drawing(ctx, 0u); /* mikado"));
        // only the callback's return, not the next instruction's
        assert!(s.contains("/* 00103168 E5D80010 */\n    uint32_t m = reg0_;\n}"));
        assert_eq!(s.matches("extern void mikado_hud_drawing").count(), 1);
        for hook in &HUD_PATCHES[5..] {
            assert_eq!(apply(&mut text, hook, hook.anchor), Ok(Outcome::Already), "{}", hook.desc);
        }
    }

    #[test]
    fn fails_when_the_code_moved() {
        let mut text = GENERATED.replace("    uint32_t m = reg0_;\n    reg7_", "    uint32_t m = reg2_;\n    reg7_").into_bytes();
        assert!(apply(&mut text, &PATCHES[0], PATCHES[0].anchor).unwrap_err().contains("expected exactly one"));
    }
}
