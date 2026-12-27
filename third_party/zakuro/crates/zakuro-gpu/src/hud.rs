//! [MIKADO] HUD: which screen the game shows on the bottom screen, from its
//! own code, so the single-screen layout can lay each one out by itself.
//!
//! Hooks in the generated code (put there by tools/build/src/patch.rs)
//! report what the game runs: the draw callbacks of its task loop
//! (f_00102F18) and the places in its code that draw sprites through
//! f_002BF460, f_002BF558, f_002B0908 or f_002B06A0, with their sprite sheets,
//! and whether each is drawn for the bottom screen, by the priority of the
//! task drawing it. What ran between two pictures of the bottom screen is
//! published with the second one, and the frontend sorts it into a screen by
//! config\hud_modes.txt. Each change is also recorded, in
//! config\hud_modes_log.txt, to find the marks of a screen not known yet; F12
//! writes a line there to find a moment by. Everything that ever ran is kept
//! in config\hud_seen.txt, with the kind of screen it was first seen on, for
//! tools\hud\coverage.py to tell what has never been seen.

use std::collections::{BTreeSet, HashSet};
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

pub mod config; // [MIKADO] HUD: the layouts and rules, shared with hudatlas
pub mod parts; // [MIKADO] HUD: the top screen taken apart

/// [MIKADO] HUD: the time the layouts go by, a headless run's own when it
/// sets one: a frame's worth more at each frame, so what it pictures of a
/// change comes out the same each time.
static CLOCK: Mutex<Option<std::time::Instant>> = Mutex::new(None);

pub fn set_clock(now: Option<std::time::Instant>) {
    *CLOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = now;
}

pub fn now() -> std::time::Instant {
    CLOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).unwrap_or_else(std::time::Instant::now)
}

/// [MIKADO] HUD: the last frame's draw callbacks and sprite sheets, from the
/// game's own code, and a count of frames.
static SIGNALS: Mutex<(u64, Vec<u32>, Vec<u32>, Vec<u32>)> = Mutex::new((0, Vec::new(), Vec::new(), Vec::new()));

/// the draw callbacks, sprite sheets and places drawing sprites since the
/// bottom screen was last shown.
static GATHERING: Mutex<(BTreeSet<u32>, BTreeSet<u32>, BTreeSet<u32>)> = Mutex::new((BTreeSet::new(), BTreeSet::new(), BTreeSet::new()));

/// a draw callback the game's task loop ran.
pub fn note_task(task: u32) {
    GATHERING.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).0.insert(task);
}

/// [MIKADO] HUD: set on a sprite sheet or a place drawing sprites that drew
/// for the top screen (or outside the draw callbacks), not the bottom one:
/// recorded as `top:<hex>`, and marked `top` in config\hud_modes.txt.
pub const TOP: u32 = 1 << 31;

/// the priorities of the tasks drawing on the bottom screen: the task loop
/// runs its draw callbacks by priority, and its own tasks set the screen in
/// between (0xE2 sets the bottom one, 0xE4 begins its 2D, 0x162 ends it;
/// 0x65 to 0x85 and 0xCB to 0xE1 draw the top screen's two eyes).
const BOTTOM_TASKS: std::ops::RangeInclusive<u32> = 0xE4..=0x162;

/// the priority of the task whose draw callback runs, 0 between them.
static DRAWING: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// the priority of the task whose draw callback the task loop runs, or 0
/// once it returned.
pub fn note_drawing(priority: u32) {
    DRAWING.store(priority, std::sync::atomic::Ordering::Relaxed);
}

/// a sprite sheet the game drew from, and where in its code it did, both
/// with TOP set unless the task drawing it draws on the bottom screen.
pub fn note_sprites(group: u32, caller: u32) {
    let top = if BOTTOM_TASKS.contains(&DRAWING.load(std::sync::atomic::Ordering::Relaxed)) { 0 } else { TOP };
    let mut gathering = GATHERING.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    gathering.1.insert(group | top);
    gathering.2.insert(caller | top);
}

/// a sheet or caller as recorded: its hex, after `top:` if drawn for the top.
pub fn tagged_hex(value: u32) -> String {
    if value & TOP != 0 {
        format!("top:{:X}", value & !TOP)
    } else {
        format!("{value:X}")
    }
}

/// a sheet or caller from a recording, TOP set if after `top:`.
pub fn parse_tagged(text: &str) -> Option<u32> {
    match text.strip_prefix("top:") {
        Some(hex) => u32::from_str_radix(hex, 16).ok().filter(|value| value & TOP == 0).map(|value| value | TOP),
        None => u32::from_str_radix(text, 16).ok().filter(|value| value & TOP == 0),
    }
}

/// what was gathered since the bottom screen was last shown, as a frame's.
fn take_gathered() {
    let (tasks, groups, callers) = std::mem::take(&mut *GATHERING.lock().unwrap_or_else(|poisoned| poisoned.into_inner()));
    if !tasks.is_empty() || !groups.is_empty() {
        publish_signals(tasks.into_iter().collect(), groups.into_iter().collect(), callers.into_iter().collect());
    }
}

/// past this many bytes the recording starts over, the full one kept as the
/// one before: the last hour or so of play is always there.
const RECORD_LIMIT: u64 = 4 << 20;

/// the recording: where, the file, and how much went into it.
struct Record {
    path: PathBuf,
    file: Option<File>,
    written: u64,
}

/// a new recording at path, the one there kept as `<name>.prev.txt`.
fn start_record(path: &Path) -> Option<File> {
    let _ = std::fs::rename(path, path.with_extension("prev.txt"));
    File::create(path).ok()
}

/// writes a line with the time into the recording: config\hud_modes_log.txt,
/// or MIKADO_RECORD_MODES=<file>; the run before is kept as
/// hud_modes_log.prev.txt.
fn record(line: &str) {
    static RECORD: OnceLock<Option<Mutex<Record>>> = OnceLock::new();
    let Some(record) = RECORD.get_or_init(|| {
        let path = match std::env::var_os("MIKADO_RECORD_MODES") {
            Some(path) => PathBuf::from(path),
            None => zakuro_common::portable::config()?.join("hud_modes_log.txt"),
        };
        let file = start_record(&path);
        Some(Mutex::new(Record { path, file, written: 0 }))
    }) else {
        return;
    };
    let mut record = record.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if record.written > RECORD_LIMIT {
        // closed before it's renamed
        record.file = None;
        record.file = start_record(&record.path);
        record.written = 0;
    }
    let millis = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |time| time.as_millis());
    let line = format!("{millis} {line}\n");
    if let Some(file) = &mut record.file {
        if std::io::Write::write_all(file, line.as_bytes()).is_ok() {
            record.written += line.len() as u64;
        }
    }
}

/// writes a line into the recording, as F12 does, to find a screen in it.
pub fn record_mark(text: &str) {
    record(&format!("mark {text}"));
}

/// a frame's draw callbacks and sprite sheets, as the game's task loop ran
/// them, recorded on each change (the ones drawn for the top screen too,
/// after `top:`).
fn publish_signals(tasks: Vec<u32>, groups: Vec<u32>, callers: Vec<u32>) {
    let mut signals = SIGNALS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if signals.1 != tasks || signals.2 != groups || signals.3 != callers {
        let hex = |list: &[u32]| list.iter().map(|&value| tagged_hex(value)).collect::<Vec<_>>().join(",");
        record(&format!("tasks={} groups={} callers={}", hex(&tasks), hex(&groups), hex(&callers)));
    }
    *signals = (signals.0 + 1, tasks, groups, callers);
}

/// the last frame's draw callbacks, sprite sheets and the places in the
/// game's code that drew sprites (with TOP set on those drawn for the top
/// screen), and a count of frames.
pub fn signals() -> (u64, Vec<u32>, Vec<u32>, Vec<u32>) {
    SIGNALS.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clone()
}

/// [MIKADO] HUD: every draw callback, sprite sheet and place drawing sprites
/// the game has run, by what it is (0 a draw callback, 1 a sprite sheet, 2 a
/// place in the code drawing sprites, as in config\hud_modes.txt), with the
/// kind of screen it was first seen on, and whether some are new since the
/// last save. Kept across runs in config\hud_seen.txt, see save_seen.
static SEEN: Mutex<(std::collections::BTreeMap<(u8, u32), String>, bool)> = Mutex::new((std::collections::BTreeMap::new(), false));

/// the kind of an entry taken from a recording, not known: the first kind
/// it is seen on later takes its place.
const SEEN_UNKNOWN: &str = "-";

/// how often what was seen is saved, at most, and only when it grew.
const SEEN_EVERY: std::time::Duration = std::time::Duration::from_secs(5);

/// adds a kind to what was seen, unless it is known already: whether it is
/// new (or its kind was not known).
fn merge_seen(into: &mut std::collections::BTreeMap<(u8, u32), String>, key: (u8, u32), kind: &str) -> bool {
    match into.get_mut(&key) {
        None => {
            into.insert(key, kind.to_owned());
            true
        }
        Some(known) if known == SEEN_UNKNOWN && kind != SEEN_UNKNOWN => {
            kind.clone_into(known);
            true
        }
        Some(_) => false,
    }
}

/// what a frame ran, as the screen it was sorted into: what of it is new is
/// saved within a few seconds, off the game's thread. Sheets and callers
/// count whichever screen they drew for.
pub fn note_seen(kind: &str, tasks: &[u32], groups: &[u32], callers: &[u32]) {
    let mut seen = SEEN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut grew = false;
    for (what, list) in [(0, tasks), (1, groups), (2, callers)] {
        for &value in list {
            grew |= merge_seen(&mut seen.0, (what, value & !TOP), kind);
        }
    }
    if grew {
        seen.1 = true;
        drop(seen);
        // [MIKADO] HUD: not from the tests, which would save into the real
        // config\ (the tests run inside the portable install)
        if cfg!(test) {
            return;
        }
        static SAVER: std::sync::Once = std::sync::Once::new();
        SAVER.call_once(|| {
            let _ = std::thread::Builder::new().name("hud-seen".into()).spawn(|| loop {
                std::thread::sleep(SEEN_EVERY);
                save_seen();
            });
        });
    }
}

/// config\hud_seen.txt.
fn seen_path() -> Option<&'static Path> {
    static PATH: OnceLock<Option<PathBuf>> = OnceLock::new();
    PATH.get_or_init(|| Some(zakuro_common::portable::config()?.join("hud_seen.txt"))).as_deref()
}

/// saves what was seen into config\hud_seen.txt if some of it is new, as
/// the game closes too.
pub fn save_seen() {
    if let Some(path) = seen_path() {
        save_seen_at(path);
    }
}

/// the lines of a file of what was seen, or of the recordings
/// (hud_modes_log.txt), with their kinds not known.
fn read_seen(text: &str, into: &mut std::collections::BTreeMap<(u8, u32), String>) {
    for line in text.lines() {
        let mut words = line.split('#').next().unwrap_or("").split_whitespace();
        let what = match words.next() {
            Some("task") => 0,
            Some("sheet") => 1,
            Some("caller") => 2,
            // a recording's line: its time, then what ran
            Some(_) => {
                for word in words {
                    let Some((name, values)) = word.split_once('=') else { continue };
                    let Some(what) = ["tasks", "groups", "callers"].iter().position(|&known| known == name) else { continue };
                    for value in values.split(',').filter_map(parse_tagged) {
                        merge_seen(into, (what as u8, value & !TOP), SEEN_UNKNOWN);
                    }
                }
                continue;
            }
            None => continue,
        };
        let (Some(Ok(value)), Some(kind)) = (words.next().map(|value| u32::from_str_radix(value, 16)), words.next()) else { continue };
        merge_seen(into, (what, value), kind);
    }
}

/// merges what was seen since into the file at path (the recordings next to
/// it the first time), written only when that adds to it.
fn save_seen_at(path: &Path) {
    static SAVING: Mutex<()> = Mutex::new(());
    let _saving = SAVING.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let new = {
        let mut seen = SEEN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if !std::mem::take(&mut seen.1) {
            return;
        }
        seen.0.clone()
    };
    let mut saved = std::collections::BTreeMap::new();
    let mut changed = match std::fs::read_to_string(path) {
        Ok(text) => {
            read_seen(&text, &mut saved);
            false
        }
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            // [MIKADO] HUD: there but not readable (in use, or not text):
            // never written over with less, tried again next time
            SEEN.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).1 = true;
            return;
        }
        Err(_) => {
            // the first time: what the recordings kept, the run before too
            for name in ["hud_modes_log.prev.txt", "hud_modes_log.txt"] {
                if let Ok(text) = std::fs::read_to_string(path.with_file_name(name)) {
                    read_seen(&text, &mut saved);
                }
            }
            true
        }
    };
    for (&key, kind) in &new {
        changed |= merge_seen(&mut saved, key, kind);
    }
    // the file's kinds came first, and what it has is not new again (but a
    // kind found for one it doesn't know stays, to save next time)
    {
        let mut seen = SEEN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        for (&key, kind) in &saved {
            match seen.0.get(&key) {
                Some(known) if kind == SEEN_UNKNOWN && known != SEEN_UNKNOWN => {}
                _ => {
                    seen.0.insert(key, kind.clone());
                }
            }
        }
    }
    if !changed {
        return;
    }
    let mut text = String::from(
        "# [MIKADO] HUD: what the game's code has run, kept across runs, a line each:\n\
         #   <task|sheet|caller> <hex> <the kind of screen it was first seen on; - from a recording>\n\
         # (as in config\\hud_modes.txt); tools\\hud\\coverage.py reports what was never seen\n",
    );
    for (&(what, value), kind) in &saved {
        text.push_str(&format!("{} {value:X} {kind}\n", ["task", "sheet", "caller"][usize::from(what)]));
    }
    let temporary = path.with_extension("txt.tmp");
    if std::fs::write(&temporary, text).and_then(|()| std::fs::rename(&temporary, path)).is_err() {
        // [MIKADO] HUD: not saved (the file in use): tried again next time
        SEEN.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).1 = true;
    }
}

/// the bottom screen's textures from its last copy, and a count of copies.
static BOTTOM: Mutex<(u64, Vec<u64>)> = Mutex::new((0, Vec::new()));

/// the textures the last picture copied to the bottom screen was drawn with.
pub(crate) fn publish_bottom(textures: HashSet<u64>) {
    take_gathered();
    let mut bottom = BOTTOM.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    bottom.0 += 1;
    bottom.1 = textures.into_iter().collect();
}

/// the bottom screen's textures and the copy they came with, to notice a new
/// one.
pub fn bottom_textures() -> (u64, Vec<u64>) {
    BOTTOM.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clone()
}

/// [MIKADO] HUD: the bottom screen's pieces float over the top screen, its
/// backdrops left out, see floating_into.
static FLOAT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// between the copies to the top screen and to the bottom one, which are
/// the bottom screen's draws.
static BOTTOM_PHASE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// the buffer the bottom screen was last copied from.
static BOTTOM_SOURCE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
/// a flat colour of the game's panels left out while the pieces float,
/// 0xRRGGBB with bit 24 set, or 0.
static KEY: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// leaves a flat colour of the game's panels out of the floating pieces,
/// or none.
pub fn set_key(key: Option<u32>) {
    KEY.store(key.map_or(0, |key| key & 0xFF_FFFF | 0x100_0000), std::sync::atomic::Ordering::Relaxed);
}

/// the rows of the bottom screen the key colour is left out in, all of them
/// with none.
static KEY_BAND: Mutex<Option<(u32, u32)>> = Mutex::new(None);

pub fn set_key_band(rows: Option<(u32, u32)>) {
    *KEY_BAND.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = rows;
}

pub(crate) fn key_band() -> Option<(u32, u32)> {
    let band = *KEY_BAND.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    Some(band.unwrap_or((0, 240)))
}

pub(crate) fn key() -> Option<u32> {
    let key = KEY.load(std::sync::atomic::Ordering::Relaxed);
    (key != 0).then_some(key & 0xFF_FFFF)
}

/// splitting the bottom screen while its pieces float: what a menu the game
/// draws over its own pictures starts with, drawn with no texture to know it
/// by. what is drawn from there on goes over what came before, in a picture
/// of its own, see split_at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Split {
    /// a plain bar as wide as the screen, which slides in with the menu, in
    /// these rows, its top and its bottom.
    Bar(u32, u32),
    /// a list's first row, a plain bar from the screen's left edge that ends
    /// short of its right one.
    List,
}

static SPLIT: Mutex<Option<Split>> = Mutex::new(None);
/// a choice to make, drawn over the split on a panel all across the screen
/// whatever is in it, in the console's pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Choice {
    /// what its words take up, x, y, width and height.
    pub words: [f32; 4],
    /// how far down the bar of the chosen one is.
    pub chosen: Option<f32>,
}

/// in the picture being drawn: what its words take up and the chosen one's
/// bar; and the last whole one's.
static CHOICE: Mutex<(Option<[f32; 4]>, Option<f32>, Option<Choice>)> = Mutex::new((None, None, None));
/// whether a layout asks for that, and for the panel to be left out.
static CHOICE_ASKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static CHOICE_BARE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// whether this picture split already.
static SPLIT_DONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// splits the bottom screen at a menu that starts like this, or not.
pub fn set_split(split: Option<Split>) {
    *SPLIT.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = split;
}

/// measures the choice to make over the split, or not, see choice, and leaves
/// out the panel it lies on.
pub fn set_choice(measured: bool, bare: bool) {
    CHOICE_ASKED.store(measured, std::sync::atomic::Ordering::Relaxed);
    CHOICE_BARE.store(measured && bare, std::sync::atomic::Ordering::Relaxed);
}

/// the choice to make over the split in the last whole picture, if there was
/// one.
pub fn choice() -> Option<Choice> {
    CHOICE.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).2
}

/// whether a draw over the split is one of a choice's words, each letter by
/// itself, 15 pixels high (the arrow at the chosen one is 18, and moves), on
/// the panel: what a quest asks for shows in a box of its own above that.
fn is_word(texture: u64, [_, y, width, height]: [f32; 4]) -> bool {
    texture != 0 && width > 0.0 && (1.0..=16.0).contains(&height) && (36.0..218.0).contains(&y)
}

/// whether a draw under the split is a letter of the name on the bar of whom
/// fights along with the party in a battle: the bar comes under the cards, 16
/// high, from 131 on while there are commands and 172 without them, its name
/// 11 high between a portrait and the HP.
fn is_helper(texture: u64, [x, y, width, height]: [f32; 4]) -> bool {
    texture != 0 && width <= 13.0 && (10.5..=11.5).contains(&height) && (88.0..195.0).contains(&x) && (131.0..176.0).contains(&y)
}

/// whether it is one whose white panel is left out, or the name of a battle's
/// helper, see through as its bar is: it turns light. place is as for split_at.
pub(crate) fn lifts_word(texture: u64, place: impl FnOnce() -> Option<[f32; 4]>) -> bool {
    use std::sync::atomic::Ordering::Relaxed;
    if texture != 0 && !SPLIT_DONE.load(Relaxed) && GLOW.load(Relaxed) != 0 {
        return place().is_some_and(|place| is_helper(texture, place));
    }
    texture != 0 && CHOICE_BARE.load(Relaxed) && SPLIT_DONE.load(Relaxed) && place().is_some_and(|place| is_word(texture, place))
}

/// a draw of a choice's over the split: its words, and the bar under the
/// chosen one.
fn measure(texture: u64, [x, y, width, height]: [f32; 4]) {
    let mut choice = CHOICE.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if is_word(texture, [x, y, width, height]) {
        choice.0 = Some(choice.0.map_or([x, y, width, height], |words| round_both(words, [x, y, width, height])));
    } else if texture == 0 && width >= 319.0 && (20.0..=30.0).contains(&height) {
        choice.1 = Some(y);
    }
}

/// whether a draw over the split is the panel a choice lies on, or one of the
/// lines along it, and left out. place is as for split_at.
pub(crate) fn is_panel(texture: u64, place: impl FnOnce() -> Option<[f32; 4]>) -> bool {
    use std::sync::atomic::Ordering::Relaxed;
    texture == 0 && CHOICE_BARE.load(Relaxed) && SPLIT_DONE.load(Relaxed) && place().is_some_and(|[_, _, width, height]| width >= 319.0 && !(3.5..100.0).contains(&height))
}

/// the box round two.
fn round_both([x, y, width, height]: [f32; 4], [left, top, wide, high]: [f32; 4]) -> [f32; 4] {
    let (from_x, from_y) = (x.min(left), y.min(top));
    [from_x, from_y, (x + width).max(left + wide) - from_x, (y + height).max(top + high) - from_y]
}

/// whether what only adds light after the split covers nothing.
static LIGHT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// lets what only adds light after the split shine on what the pieces over it
/// lie on, or has it cover that as everything else does.
pub fn set_light(shines: bool) {
    LIGHT.store(shines, std::sync::atomic::Ordering::Relaxed);
}

/// whether it does so in this picture by now.
pub(crate) fn shines() -> bool {
    use std::sync::atomic::Ordering::Relaxed;
    LIGHT.load(Relaxed) && SPLIT_DONE.load(Relaxed)
}

/// a draw into the bottom screen while its pieces float, with its first
/// texture and where it goes, x, y, width and height in the console's pixels
/// (only asked while it matters): whether the split comes before it.
pub(crate) fn split_at(texture: u64, place: impl FnOnce() -> Option<[f32; 4]>) -> bool {
    use std::sync::atomic::Ordering::Relaxed;
    let Some(split) = *SPLIT.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) else { return false };
    if SPLIT_DONE.load(Relaxed) {
        if CHOICE_ASKED.load(Relaxed) {
            if let Some(place) = place() {
                measure(texture, place);
            }
        }
        return false;
    }
    if texture != 0 {
        return false;
    }
    let starts = place().is_some_and(|[x, y, width, height]| match split {
        Split::Bar(top, bottom) => width >= 319.0 && (y - top as f32).abs() <= 1.0 && (y + height - bottom as f32).abs() <= 1.0,
        // a row is 15 pixels high, the chosen one 22, the lines between 1
        Split::List => x <= 0.5 && x + width <= 300.0 && height >= 10.0,
    });
    SPLIT_DONE.store(starts, Relaxed);
    starts
}

/// the textures whose dark text turns light while the pieces float (the
/// game's menu text, drawn near black for a light grey backdrop that floating
/// leaves out), see tools/hud/lift_spirv.py.
static LIFTS: Mutex<Vec<u64>> = Mutex::new(Vec::new());

/// turns the dark text drawn from these textures light while the pieces float.
pub fn set_lifts(textures: Vec<u64>) {
    *LIFTS.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = textures;
}

pub(crate) fn lifts(texture: u64) -> bool {
    texture != 0 && LIFTS.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).contains(&texture)
}

/// [MIKADO] HUD: the texture the row of buttons along the bottom screen's
/// foot is drawn from, while its pieces show it as plain hints: 0, none.
static HINTS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// they lie where the game's window for its own messages goes.
static HINTS_LOW: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// shows the row of buttons drawn from this texture without its boxes, empty
/// ones and all, its labels light, while the pieces float. low, they lie on
/// the game's window for its own messages while it is there.
pub fn set_hints(texture: Option<u64>, low: bool) {
    HINTS.store(texture.unwrap_or(0), std::sync::atomic::Ordering::Relaxed);
    HINTS_LOW.store(low, std::sync::atomic::Ordering::Relaxed);
}

/// whether the labels stay dark, on the light window of a message in this
/// picture.
pub(crate) fn dark_hints() -> bool {
    HINTS_LOW.load(std::sync::atomic::Ordering::Relaxed) && parts::message()
}

/// the texture the frame that pulses around a battle's chosen card is drawn
/// from, while the pieces cut the cards up: 0, none.
static GLOW: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// leaves the frame around the chosen card drawn from this texture out while
/// the pieces float, or not.
pub fn set_glow(texture: Option<u64>) {
    GLOW.store(texture.unwrap_or(0), std::sync::atomic::Ordering::Relaxed);
}

/// whether a draw is a side of that frame: 89 pixels wide and 16 high, or 7
/// wide and 108 high. the texture holds the rest of a battle's menus too. or a
/// side of the plain line around the card of whoever acts while an ally is
/// chosen, 79 wide and 126 high between its top and foot, 2 thick. the cards
/// are 41 pixels higher while a demon is talked to, and grow to that. or the
/// faint shade over all but the foot of the screen, 222 high, under a choice
/// to make then: the bar of whom fights along would show it with nobody there.
pub(crate) fn is_glow(texture: u64, place: impl FnOnce() -> Option<[f32; 4]>) -> bool {
    let frame = GLOW.load(std::sync::atomic::Ordering::Relaxed);
    if frame == 0 || texture != 0 && texture != frame {
        return false;
    }
    /// how much higher the cards get.
    const GROWS: f32 = 41.0;
    let ([wide, thick], [thin, high], off) = if texture == 0 { ([79.0, 2.0], [2.0, 126.0], 0.5) } else { ([89.0, 16.0], [7.0, 108.0], 1.01) };
    let near = |size: f32, side: f32| (size - side).abs() < off;
    place().is_some_and(|[_, _, width, height]| texture == 0 && width >= 319.0 && near(height, 222.0) || near(width, wide) && near(height, thick) || near(width, thin) && height > high - off && height < high + GROWS + off)
}

/// what a draw is in the row of buttons: a box, left out, or a label, turned
/// light. their boxes are 52 pixels wide and 18 high, their labels 34 wide
/// next to icons of 12; a coloured button over several places, its ends and
/// middle drawn by themselves, stays as it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Hint {
    Box,
    Label,
}

/// place works out where the draw is on the bottom screen, x, y, width and
/// height in its pixels, only asked for one of the texture's.
pub(crate) fn hint(texture: u64, place: impl FnOnce() -> Option<[f32; 4]>) -> Option<Hint> {
    let row = HINTS.load(std::sync::atomic::Ordering::Relaxed);
    if row == 0 || texture != row {
        return None;
    }
    let [_, y, width, height] = place()?;
    let about = |size: f32| (height - size).abs() <= 1.0;
    match width {
        // the row slides up from below, three pixels past its place
        _ if y < 218.0 => None,
        width if (48.0..56.0).contains(&width) && about(18.0) => Some(Hint::Box),
        width if (20.0..48.0).contains(&width) && about(12.0) => Some(Hint::Label),
        _ => None,
    }
}

/// [MIKADO] T155: the textures of a translation by their identity, each with
/// the game's own it is in place of, which the layouts know.
static STAND_INS: std::sync::RwLock<Option<std::collections::HashMap<u64, u64>>> = std::sync::RwLock::new(None);

/// knows these textures by the ones they are in place of.
pub fn set_stand_ins(textures: std::collections::HashMap<u64, u64>) {
    *STAND_INS.write().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(textures).filter(|textures| !textures.is_empty());
}

/// the identity the layouts know a texture by.
pub(crate) fn stands_for(texture: u64) -> u64 {
    let stand_ins = STAND_INS.read().unwrap_or_else(|poisoned| poisoned.into_inner());
    stand_ins.as_ref().and_then(|textures| textures.get(&texture)).copied().unwrap_or(texture)
}

/// the textures of the bottom screen's backdrops, by their identity.
static BACKDROPS: Mutex<Vec<u64>> = Mutex::new(Vec::new());

/// floats the bottom screen's pieces, or stops: their picture goes with it.
pub fn set_float(on: bool) {
    if FLOAT.swap(on, std::sync::atomic::Ordering::Relaxed) == on {
        return;
    }
    if !on {
        crate::backend::set_float_screen(None);
        crate::backend::set_float_cells(None);
    }
}

pub fn floating() -> bool {
    FLOAT.load(std::sync::atomic::Ordering::Relaxed)
}

/// the textures that are backdrops, left out while the pieces float.
pub fn set_backdrops(textures: Vec<u64>) {
    *BACKDROPS.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = textures;
}

/// a draw's first texture, 0 with none (left out only when a kind says `-`).
pub(crate) fn is_backdrop(texture: u64) -> bool {
    BACKDROPS.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).contains(&texture)
}

/// among the backdrops: the plain areas as wide as the screen a picture
/// starts with (a shop's grey), drawn with no texture to know them by.
pub const FILL: u64 = u64::MAX;

/// nothing but backdrops was drawn into this picture yet.
static BARE_GROUND: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// whether a draw that is no backdrop by its texture is one of those plain
/// areas; place is where it goes, x, y, width and height in the console's
/// pixels.
pub(crate) fn is_fill(texture: u64, place: impl FnOnce() -> Option<[f32; 4]>) -> bool {
    use std::sync::atomic::Ordering;
    if !BARE_GROUND.load(Ordering::Relaxed) {
        return false;
    }
    let fill = texture == 0 && is_backdrop(FILL) && place().is_some_and(|[x, _, width, height]| x <= 0.0 && x + width >= 320.0 && height >= 100.0);
    BARE_GROUND.store(fill, Ordering::Relaxed);
    fill
}

/// whether the bottom screen's picture has nothing but backdrops yet.
pub(crate) fn on_bare_ground() -> bool {
    BARE_GROUND.load(std::sync::atomic::Ordering::Relaxed)
}

/// one plain colour the game lays over a whole screen last, a fade to black
/// or a flash, and how strong it is. it goes over what shows of the screen,
/// not into the gaps between its pieces, so it is left out of the pictures
/// they are drawn from, and the presenter lays it over them.
pub(crate) type Veil = [f32; 4];

/// one veil with another over it.
pub(crate) fn veiled(under: Veil, over: Veil) -> Veil {
    let rest = under[3] * (1.0 - over[3]);
    let strong = over[3] + rest;
    if strong <= 0.0 {
        return [0.0; 4];
    }
    let mixed = |channel: usize| (over[channel] * over[3] + under[channel] * rest) / strong;
    [mixed(0), mixed(1), mixed(2), strong]
}

/// the one over the bottom screen's picture.
static VEIL: Mutex<Veil> = Mutex::new([0.0; 4]);

/// a veil drawn over the bottom screen.
pub(crate) fn veil_below(over: Veil) {
    let mut veil = VEIL.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    *veil = veiled(*veil, over);
}

pub(crate) fn veil() -> Veil {
    *VEIL.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// a copy to a screen: after the top screen's come the bottom screen's
/// draws, until it is copied. whether it is the top screen's first copy of a
/// picture, a second one goes to the right eye.
pub(crate) fn copied(top: bool, bottom: bool, from: u32) -> bool {
    if top {
        BOTTOM_PHASE.store(true, std::sync::atomic::Ordering::Relaxed);
        BARE_GROUND.store(true, std::sync::atomic::Ordering::Relaxed);
        *VEIL.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = [0.0; 4];
        SPLIT_DONE.store(false, std::sync::atomic::Ordering::Relaxed);
        let mut choice = CHOICE.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        (choice.0, choice.1) = (None, None);
    }
    if bottom {
        BOTTOM_PHASE.store(false, std::sync::atomic::Ordering::Relaxed);
        BOTTOM_SOURCE.store(from, std::sync::atomic::Ordering::Relaxed);
        let mut choice = CHOICE.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let chosen = choice.1.take();
        choice.2 = choice.0.take().map(|words| Choice { words, chosen });
    }
    parts::copied(top, bottom, from)
}

/// [MIKADO] HUD: headless scripts draw the bottom screen as its pieces float
/// (backdrops left out, text lifted) without the presenter, so a shot of it
/// shows what would float, over black.
static BARE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_bare(bare: bool) {
    BARE.store(bare, std::sync::atomic::Ordering::Relaxed);
}

/// whether a headless script draws into this buffer the bottom screen bare.
pub(crate) fn bare_into(target: u32) -> bool {
    BARE.load(std::sync::atomic::Ordering::Relaxed) && BOTTOM_PHASE.load(std::sync::atomic::Ordering::Relaxed) && target != 0 && target == BOTTOM_SOURCE.load(std::sync::atomic::Ordering::Relaxed)
}

/// whether drawing or filling into this buffer now draws the bottom screen
/// while its pieces float.
pub(crate) fn floating_into(target: u32) -> bool {
    floating() && BOTTOM_PHASE.load(std::sync::atomic::Ordering::Relaxed) && target != 0 && target == BOTTOM_SOURCE.load(std::sync::atomic::Ordering::Relaxed)
}

/// [MIKADO] HUD: F12 records the draws of the next
/// bottom-screen picture and saves their textures, to find its backdrops,
/// into its report's folder (draws.txt, tex-<texture>-<w>x<h>.png).
struct Probe {
    /// 1 asked, 2 recording, 0 off.
    state: u8,
    dir: PathBuf,
    lines: Vec<String>,
    saved: HashSet<u64>,
}

static PROBING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static PROBE: Mutex<Option<Probe>> = Mutex::new(None);

pub fn request_probe(dir: PathBuf) {
    *PROBE.lock().unwrap_or_else(|p| p.into_inner()) = Some(Probe { state: 1, dir, lines: Vec::new(), saved: HashSet::new() });
    PROBING.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// [MIKADO] HUD: records the top screen's next whole frame instead: from a
/// bottom screen's transfer to the top's.
pub fn request_probe_top(dir: PathBuf) {
    *PROBE.lock().unwrap_or_else(|p| p.into_inner()) = Some(Probe { state: 4, dir, lines: Vec::new(), saved: HashSet::new() });
    PROBING.store(true, std::sync::atomic::Ordering::Relaxed);
}

pub(crate) fn probing() -> bool {
    PROBING.load(std::sync::atomic::Ordering::Relaxed)
}

/// a display transfer, to the top screen or the bottom one: the bottom's
/// draws are those between the two.
pub(crate) fn probe_transfer(line: String, top: bool, bottom: bool) {
    let mut probe = PROBE.lock().unwrap_or_else(|p| p.into_inner());
    let Some(p) = probe.as_mut() else { return };
    if p.state == 2 || p.state == 3 {
        p.lines.push(line);
    }
    if bottom && p.state == 4 {
        p.state = 3;
        p.lines.push("== after the bottom transfer".into());
    } else if top && p.state == 3 {
        let _ = std::fs::create_dir_all(&p.dir);
        let _ = std::fs::write(p.dir.join("draws.txt"), p.lines.join("\n"));
        *probe = None;
        PROBING.store(false, std::sync::atomic::Ordering::Relaxed);
    } else if top && p.state == 1 {
        p.state = 2;
        p.lines.push("== after the top transfer".into());
    } else if bottom && p.state == 2 {
        let _ = std::fs::create_dir_all(&p.dir);
        let _ = std::fs::write(p.dir.join("draws.txt"), p.lines.join("\n"));
        *probe = None;
        PROBING.store(false, std::sync::atomic::Ordering::Relaxed);
    }
}

pub(crate) fn probe_line(line: String) {
    let mut probe = PROBE.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(p) = probe.as_mut().filter(|p| p.state == 2 || p.state == 3) {
        p.lines.push(line);
    }
}

pub(crate) fn probe_texture(identity: u64, width: u32, height: u32, texels: &[[u8; 4]]) {
    let mut probe = PROBE.lock().unwrap_or_else(|p| p.into_inner());
    let Some(p) = probe.as_mut().filter(|p| p.state == 2 || p.state == 3) else { return };
    if identity == 0 || !p.saved.insert(identity) || texels.len() < (width * height) as usize {
        return;
    }
    let path = p.dir.join(format!("tex-{identity:016X}-{width}x{height}.png"));
    let _ = std::fs::create_dir_all(&p.dir);
    if let Ok(file) = File::create(path) {
        let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let bytes: Vec<u8> = texels[..(width * height) as usize].iter().flatten().copied().collect();
        let _ = encoder.write_header().and_then(|mut writer| writer.write_image_data(&bytes));
    }
}

/// what the bottom screen shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Shows {
    /// the name entry: its keyboard, the top screen showing the name so far.
    Naming,
    /// the game explaining something in its own window in the middle of the
    /// top screen: nothing of the bottom one over that.
    Explain,
    /// the Gauntlet asking to be touched as the story begins: its icon. no
    /// button does anything there, so A touches it, see the program's
    /// touched_by_button.
    Engage,
    /// the field's map big in the middle, when F7 or the left stick's click
    /// asked for all of the bottom screen: never told apart by itself.
    BigMap,
    /// the field's map: the minimap.
    Map,
    /// the field before its minimap is drawn (for about a second after a
    /// battle or a load): nothing, rather than an empty grey square.
    MapLoading,
    /// a big menu, Burroughs and the like: big in the middle.
    Menu,
    /// a battle's commands: the HP panels, the skill list and commands.
    Battle,
    /// a battle's results: only the reserve demons' EXP.
    Results,
    /// a battle while attacks play and no command is asked: the HP panels.
    Action,
    /// a battle's target choice: the skill's bar on top and its description,
    /// the top screen showing the target.
    Target,
    /// a battle's choice of whom in the party an item or a skill is for: the
    /// party, the chosen one's card lit up.
    Ally,
    /// a battle's commands coming up, nothing said about them yet.
    Opening,
    /// a battle stopped for something said, a demon to be talked over: what
    /// to answer, the top screen showing who speaks.
    Parley,
    /// a battle's table of who is under what effect, all on the top screen.
    Effects,
    /// the title screen's menu: its New Game, Load Game and Exit Game.
    Title,
    /// the title screen's Audio Settings: its volumes, the description and
    /// buttons.
    Sound,
    /// the title screen's Load list: the saves, the description and buttons.
    Load,
    /// a slot with nothing saved in it, there or in the camp menu's saves:
    /// the same list, no hero on the top screen.
    Empty,
    /// a level up: the points left, the HP and MP gained, the stat chosen.
    LevelUp,
    /// a level up asking to proceed with the stats: its message on the top
    /// screen, nothing of the bottom one needed.
    LevelAsk,
    /// a level up's Yes or No to proceed.
    LevelChoice,
    /// a level up done: the App Points it brings.
    Points,
    /// a demon's level up, all on the top screen.
    Raised,
    /// a demon telling of a new skill: its skills, the top screen showing it
    /// and what it says.
    NewSkill,
    /// a demon teaching the hero its skills: both their lists, the top
    /// screen showing it and what it says.
    Whisper,
    /// the Cathedral of Shadows, its keeper on the top screen: its menu or a
    /// list, him, and what he says.
    Cathedral,
    /// the Cathedral's pages about a demon (to be fused, in the compendium,
    /// one's own): a list, the top screen showing its art and stats.
    Demon,
    /// a fusion going on, and the new demon's greeting: only the top screen.
    Fusing,
    /// a shop's list, its keeper on the top screen.
    Shop,
    /// talking on the field: whom to talk to, or what to answer.
    Talk,
    /// the camp menu's skills: the skill list, the top screen showing the
    /// chosen demon's stats and art.
    Skills,
    /// the camp menu's status: the party to choose from, the top screen
    /// showing the chosen one's stats and art.
    Status,
    /// choosing where to go in a town: the places listed, a picture of the
    /// one chosen, the top screen showing the town's art.
    Place,
    /// the camp menu's quests: the list, the top screen showing the chosen
    /// quest's card.
    Quest,
    /// the camp menu's equipment to choose from: the list, the top screen
    /// showing the stats it would change.
    Equip,
    /// the camp menu's Burroughs App list, its grey names read on its own
    /// grey panel.
    Apps,
    /// the title screen's intro, before its menu: nothing of the bottom
    /// screen (black until the menu comes up).
    Intro,
    /// anything not marked: the whole bottom screen in a corner.
    Other,
}

impl Shows {
    /// every kind of screen.
    pub const ALL: [Shows; 39] = [
        Shows::Naming,
        Shows::Explain,
        Shows::Engage,
        Shows::BigMap,
        Shows::Map,
        Shows::MapLoading,
        Shows::Menu,
        Shows::Battle,
        Shows::Results,
        Shows::Action,
        Shows::Target,
        Shows::Ally,
        Shows::Opening,
        Shows::Parley,
        Shows::Effects,
        Shows::Title,
        Shows::Sound,
        Shows::Load,
        Shows::Empty,
        Shows::LevelUp,
        Shows::LevelAsk,
        Shows::LevelChoice,
        Shows::Points,
        Shows::Raised,
        Shows::NewSkill,
        Shows::Whisper,
        Shows::Cathedral,
        Shows::Demon,
        Shows::Fusing,
        Shows::Shop,
        Shows::Talk,
        Shows::Skills,
        Shows::Status,
        Shows::Place,
        Shows::Intro,
        Shows::Quest,
        Shows::Equip,
        Shows::Apps,
        Shows::Other,
    ];

    /// its name in config\hud_layouts.txt and config\hud_modes.txt.
    pub fn name(self) -> &'static str {
        match self {
            Shows::Naming => "naming",
            Shows::Explain => "explain",
            Shows::Engage => "engage",
            Shows::BigMap => "bigmap",
            Shows::Map => "map",
            Shows::MapLoading => "maploading",
            Shows::Menu => "menu",
            Shows::Battle => "battle",
            Shows::Results => "results",
            Shows::Action => "action",
            Shows::Target => "target",
            Shows::Ally => "ally",
            Shows::Opening => "opening",
            Shows::Parley => "parley",
            Shows::Effects => "effects",
            Shows::Title => "title",
            Shows::Sound => "sound",
            Shows::Load => "load",
            Shows::Empty => "empty",
            Shows::LevelUp => "levelup",
            Shows::LevelAsk => "levelask",
            Shows::LevelChoice => "levelchoice",
            Shows::Points => "points",
            Shows::Raised => "raised",
            Shows::NewSkill => "newskill",
            Shows::Whisper => "whisper",
            Shows::Cathedral => "cathedral",
            Shows::Demon => "demon",
            Shows::Fusing => "fusing",
            Shows::Shop => "shop",
            Shows::Talk => "talk",
            Shows::Skills => "skills",
            Shows::Place => "place",
            Shows::Intro => "intro",
            Shows::Quest => "quest",
            Shows::Equip => "equip",
            Shows::Apps => "apps",
            Shows::Status => "status",
            Shows::Other => "other",
        }
    }

    /// the kind a name in the config files stands for.
    pub fn from_name(name: &str) -> Option<Shows> {
        Shows::ALL.into_iter().find(|shows| shows.name() == name)
    }

    /// whether it is a step of a battle, its party on the bottom screen.
    pub fn battles(self) -> bool {
        matches!(self, Shows::Battle | Shows::Action | Shows::Target | Shows::Ally | Shows::Opening | Shows::Parley | Shows::Effects)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_translation_s_texture_goes_by_the_game_s_own() {
        let bytes: Vec<u8> = (0..64u32).map(|i| (i * 7) as u8).collect();
        let (own, translated) = (crate::raster::identity(&bytes, 8, 8), crate::raster::identity(&bytes[1..], 8, 8));
        assert_ne!(own, crate::raster::identity(&bytes, 16, 4), "its size counts");
        assert_eq!(stands_for(translated), translated, "itself without a translation");
        set_stand_ins([(translated, own)].into());
        assert_eq!([stands_for(translated), stands_for(own), stands_for(0)], [own, own, 0]);
        set_stand_ins(Default::default());
        assert_eq!(stands_for(translated), translated, "and without one again");
    }

    #[test]
    fn the_bottom_screen_splits_at_the_menu_s_bar() {
        set_split(Some(Split::Bar(148, 188)));
        copied(true, false, 0);
        // a member's panel, its edge, a sprite in the bar's place, the bar
        // still sliding in, an icon on it, and the same rows once more
        let draws = [(0, [3.0, 2.0, 77.0, 169.0]), (0, [3.0, 170.0, 77.0, 1.0]), (7, [0.0, 148.0, 320.0, 40.0]), (0, [170.0, 148.0, 320.0, 40.0]), (7, [47.0, 152.0, 34.0, 34.0]), (0, [0.0, 148.0, 320.0, 40.0])];
        let split: Vec<bool> = draws.iter().map(|&(texture, place)| split_at(texture, || Some(place))).collect();
        assert_eq!(split, [false, false, false, true, false, false], "once, at the bar");
        copied(true, false, 0);
        assert!(!split_at(0, || None), "a draw that is no plain box");
        assert!(!split_at(0, || Some([0.0, 45.0, 320.0, 118.0])), "another bar");
        assert!(split_at(0, || Some([0.0, 148.0, 320.0, 40.0])), "each picture anew");
        // where to go in a town: the grey, the line under what a place is,
        // the picture's shadow, its frame, the picture, then the first row
        set_split(Some(Split::List));
        copied(true, false, 0);
        let town = [(0, [-22.0, 0.0, 444.0, 120.0]), (0, [4.0, 220.0, 312.0, 1.0]), (0, [155.0, 55.0, 162.0, 98.0]), (0, [151.0, 51.0, 162.0, 98.0]), (7, [152.0, 52.0, 128.0, 96.0]), (0, [0.0, 18.0, 156.0, 15.0]), (0, [0.0, 34.0, 156.0, 15.0])];
        let split: Vec<bool> = town.iter().map(|&(texture, place)| split_at(texture, || Some(place))).collect();
        assert_eq!(split, [false, false, false, false, false, true, false], "once, at the first row");
        copied(true, false, 0);
        assert!(split_at(0, || Some([0.0, 14.0, 166.0, 22.0])), "the only one there is, chosen");
        copied(true, false, 0);
        set_split(None);
        assert!(!split_at(0, || Some([0.0, 148.0, 320.0, 40.0])));
        // a choice of two over a shop, the first one chosen: its panel and the
        // lines along it, the bar, its shadow, the arrow and three letters
        set_split(Some(Split::Bar(45, 163)));
        set_choice(true, true);
        copied(true, false, 0);
        let draws: [(u64, [f32; 4]); 11] = [
            (5, [40.0, 100.0, 9.0, 15.0]),
            (0, [0.0, 45.0, 320.0, 118.0]),
            (0, [0.0, 42.0, 320.0, 3.0]),
            (0, [0.0, 163.0, 320.0, 3.0]),
            (0, [0.0, 77.0, 320.0, 25.0]),
            (0, [0.0, 102.0, 320.0, 2.0]),
            (7, [42.0, 80.0, 10.0, 18.0]),
            (5, [65.0, 83.0, 9.0, 15.0]),
            (5, [140.0, 83.0, 9.0, 15.0]),
            (5, [65.0, 110.0, 9.0, 15.0]),
            (5, [170.0, 5.0, 7.0, 11.0]),
        ];
        let seen: Vec<[bool; 3]> = draws.iter().map(|&(texture, place)| [split_at(texture, || Some(place)), is_panel(texture, || Some(place)), lifts_word(texture, || Some(place))]).collect();
        let (split, panel, word, other) = ([true, true, false], [false, true, false], [false, false, true], [false; 3]);
        assert_eq!(seen, [other, split, panel, panel, other, panel, other, word, word, word, other]);
        copied(false, true, 0);
        assert_eq!(choice(), Some(Choice { words: [65.0, 83.0, 84.0, 42.0], chosen: Some(77.0) }));
        // the next picture has none
        copied(true, false, 0);
        copied(false, true, 0);
        assert_eq!(choice(), None);
        set_choice(false, true);
        set_split(None);
    }

    #[test]
    fn only_the_frame_around_a_card_is_its_glow() {
        // its sides around the second card, then its number, the mark on the
        // enemy aimed at and a button, all from the same texture
        let (sides, others) = ([[76.0, -4.0, 89.0, 16.0], [76.0, 120.0, 89.0, 16.0], [76.0, 12.0, 7.0, 108.0], [158.0, 12.0, 7.0, 108.0]], [[84.0, 42.0, 22.0, 12.0], [118.0, 92.0, 32.0, 16.0], [81.0, 142.0, 46.0, 46.0]]);
        assert!(!is_glow(7, || panic!("not asked for")));
        set_glow(Some(7));
        // Jonathan's first letter, with commands and without, then a card's
        // level and a line of what a skill does
        let words = [[93.0, 133.0, 5.0, 11.0], [93.0, 174.0, 5.0, 11.0], [104.0, 159.0, 7.0, 12.0], [93.0, 191.0, 7.0, 15.0]];
        assert_eq!(words.map(|word| lifts_word(5, || Some(word))), [true, true, false, false]);
        assert!(sides.iter().all(|&side| is_glow(7, || Some(side))));
        assert!(!others.iter().any(|&other| is_glow(7, || Some(other))));
        // the shade under a choice, not the choice's panel
        assert!(is_glow(0, || Some([0.0, 0.0, 320.0, 222.0])) && !is_glow(0, || Some([0.0, 45.0, 320.0, 118.0])));
        assert!(!is_glow(8, || Some(sides[0])) && !is_glow(0, || Some(sides[0])) && !is_glow(7, || None));
        // the sides of a card while a demon is talked to, and on the way there
        assert!([149.0, 130.0].iter().all(|&height| is_glow(7, || Some([-3.0, 12.0, 7.0, height]))) && !is_glow(7, || Some([-3.0, 12.0, 7.0, 170.0])));
        // the plain line around the card of whoever acts, and the green on the
        // card of the ally chosen, a line in a list and the bar
        assert!([[2.0, 1.0, 79.0, 2.0], [2.0, 129.0, 79.0, 2.0], [2.0, 3.0, 2.0, 126.0], [79.0, 3.0, 2.0, 126.0]].iter().all(|&side| is_glow(0, || Some(side))));
        assert!(![[82.0, 2.0, 77.0, 128.0], [80.0, 58.0, 158.0, 1.0], [0.0, 148.0, 320.0, 40.0]].iter().any(|&other| is_glow(0, || Some(other))));
        set_glow(None);
        assert!(!is_glow(7, || Some(sides[0])));
        assert!(!is_glow(0, || Some([2.0, 1.0, 79.0, 2.0])));
    }

    #[test]
    fn each_kind_has_its_own_name() {
        for shows in Shows::ALL {
            assert_eq!(Shows::from_name(shows.name()), Some(shows));
        }
        let names: HashSet<&str> = Shows::ALL.iter().map(|shows| shows.name()).collect();
        assert_eq!(names.len(), Shows::ALL.len(), "two kinds share a name");
        assert_eq!(Shows::from_name("commands"), None);
        assert_eq!(Shows::from_name("Map"), None);
    }

    #[test]
    fn what_was_seen_is_kept_across_runs_with_the_kind_first_seen_on() {
        let dir = std::env::temp_dir().join(format!("mikado-hud-seen-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("hud_seen.txt");
        let _ = std::fs::remove_file(&path);
        // the first time, the recordings' too, their kinds not known
        std::fs::write(dir.join("hud_modes_log.prev.txt"), "1 tasks=1E9414,1D9198 groups=11,top:28 callers=10A9F4,top:116BDC\n2 mark F12 3\n").unwrap();
        note_seen("battle", &[0x1B55F0, 0x1E9414], &[0x1D], &[0x25D65C, 0x2F159C | TOP]);
        save_seen_at(&path);
        let text = std::fs::read_to_string(&path).unwrap();
        let lines: Vec<&str> = text.lines().filter(|line| !line.starts_with('#')).collect();
        assert!(lines.contains(&"task 1B55F0 battle"), "{text}");
        assert!(lines.contains(&"task 1E9414 battle"), "a kind found for one from a recording: {text}");
        assert!(lines.contains(&"task 1D9198 -"), "{text}");
        assert!(lines.contains(&"sheet 1D battle") && lines.contains(&"sheet 11 -") && lines.contains(&"caller 10A9F4 -"), "{text}");
        assert!(lines.contains(&"caller 25D65C battle"), "{text}");
        // whichever screen they drew for
        assert!(lines.contains(&"caller 2F159C battle") && lines.contains(&"caller 116BDC -") && lines.contains(&"sheet 28 -"), "{text}");
        // seen again on another kind: the first stays, and nothing is written
        std::fs::write(&path, format!("{text}task 2CA7A8 title\n")).unwrap();
        note_seen("menu", &[0x1B55F0], &[], &[]);
        save_seen_at(&path);
        let again = std::fs::read_to_string(&path).unwrap();
        assert!(again.ends_with("task 2CA7A8 title\n"), "not written again: {again}");
        note_seen("menu", &[0x18B1A4], &[], &[]);
        save_seen_at(&path);
        let grown = std::fs::read_to_string(&path).unwrap();
        assert!(grown.contains("task 18B1A4 menu\n") && grown.contains("task 2CA7A8 title\n") && grown.contains("task 1B55F0 battle\n"), "{grown}");
        // a file there but not readable is never written over with less
        std::fs::write(&path, b"task 1B55F0 battle\n\xFF\n").unwrap();
        note_seen("menu", &[0x2D0000], &[], &[]);
        save_seen_at(&path);
        assert_eq!(std::fs::read(&path).unwrap(), b"task 1B55F0 battle\n\xFF\n");
        assert!(SEEN.lock().unwrap().1, "tried again next time");
        SEEN.lock().unwrap().1 = false;
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sprites_are_marked_by_the_screen_their_task_draws_on() {
        for (priority, top) in [(0xE6, 0), (0xE4, 0), (0x162, 0), (0x81, TOP), (0xDF, TOP), (0xE2, TOP), (2, TOP), (0, TOP)] {
            note_drawing(priority);
            note_sprites(0x28, 0x3B7460);
            let (_, groups, callers) = std::mem::take(&mut *GATHERING.lock().unwrap());
            assert_eq!((groups.into_iter().collect::<Vec<_>>(), callers.into_iter().collect::<Vec<_>>()), (vec![0x28 | top], vec![0x3B7460 | top]), "priority {priority:X}");
        }
        note_drawing(0);
    }

    #[test]
    fn sprites_for_the_top_screen_are_recorded_after_top() {
        assert_eq!(tagged_hex(0x116BDC | TOP), "top:116BDC");
        assert_eq!(tagged_hex(0x28), "28");
        assert_eq!(parse_tagged("top:116BDC"), Some(0x116BDC | TOP));
        assert_eq!(parse_tagged("28"), Some(0x28));
        assert_eq!(parse_tagged("top:"), None);
        assert_eq!(parse_tagged("80000000"), None, "TOP is not an address");
    }

    #[test]
    fn a_new_recording_keeps_the_one_before() {
        let dir = std::env::temp_dir().join(format!("mikado-hud-record-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("hud_modes_log.txt");
        std::fs::write(&path, "before").unwrap();
        let file = start_record(&path);
        assert!(file.is_some());
        assert_eq!(std::fs::read_to_string(dir.join("hud_modes_log.prev.txt")).unwrap(), "before");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "");
        drop(file);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
