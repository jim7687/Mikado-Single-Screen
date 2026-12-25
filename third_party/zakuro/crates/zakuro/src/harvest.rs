//! [MIKADO] HUD: a picture of each screen the game shows that was not seen
//! before, kept in config\hud_harvest, so the layouts can be checked on
//! every screen without playing to it again.
//!
//! A screen is told by its signature: the kind it sorts into, and a hash of
//! the draw callbacks (less the ones running nearly always), sprite sheets
//! and places drawing sprites that ran within the last pictures of the
//! bottom screen (a window, so a sprite blinking on and off doesn't make two
//! screens of one). Once a signature not seen before has stayed for a
//! second, both screens are read, made twice the console's size, and saved
//! with what the HUD went by in config\hud_harvest\<signature>: bottom.png,
//! top.png and meta.txt, the signature's line added to index.txt with when
//! it was first seen. Later visits add a few more (bottom-2.png and on), a
//! while apart. At most one every two seconds; the pictures are made and
//! written off the game's thread. No saved state: one is a few megabytes,
//! F12's report keeps one. Off with the setting, or MIKADO_HARVEST=0.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// the draw callbacks that run on nearly every screen (the game's engine,
/// over 95 % of the time in each recording of the title, the field, menus,
/// battles and level ups): they tell no screen apart. Listed rather than
/// counted while playing, so a screen has the same signature in every run.
pub const AMBIENT: [u32; 60] = [
    0x102634, 0x102678, 0x1026C4, 0x102724, 0x102760, 0x1027C0, 0x102810, 0x102CC8, 0x102CDC, 0x1035E0, 0x103654, 0x103670, 0x103B58, 0x103D10, 0x103D5C,
    0x103D9C, 0x103DB8, 0x106130, 0x106160, 0x106190, 0x107CCC, 0x108064, 0x1080D0, 0x108154, 0x1081C0, 0x108254, 0x108300, 0x1084F0, 0x1086F8, 0x108798,
    0x108840, 0x1092EC, 0x10938C, 0x109440, 0x1094C4, 0x109ED8, 0x109F4C, 0x109FD4, 0x10A0A8, 0x10A33C, 0x10A3E8, 0x10A954, 0x10AED4, 0x10B1B4, 0x10B260,
    0x10B7D4, 0x10B7E4, 0x10E508, 0x110F10, 0x114374, 0x116954, 0x1181F4, 0x118838, 0x11A354, 0x11A9B4, 0x11AE10, 0x11B094, 0x11B128, 0x11B1BC, 0x121D7C,
];

/// the pictures of the bottom screen a signature takes what ran from: about
/// a second's worth, longer than a blink.
const WINDOW: usize = 30;
/// how long a signature stays before its screen is kept, over at least
/// WINDOW pictures of it, so a stall (a load, the menus open) with no
/// pictures doesn't keep a screen half faded in.
const STEADY: Duration = Duration::from_secs(1);
/// at most one screen kept this often.
const EVERY: Duration = Duration::from_secs(2);
/// at most this many pictures of one signature, across runs.
pub const MOST: u32 = 3;
/// a signature already kept gets another picture only on a visit this long
/// after the last one (or in a later run).
const AGAIN: Duration = Duration::from_secs(120);
/// the pictures are kept at this many times the console's size.
pub const SAVED_SCALE: u32 = 2;

/// whether the harvest runs, unless MIKADO_HARVEST is 0, off, false or no.
pub fn allowed() -> bool {
    static ALLOWED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ALLOWED.get_or_init(|| !std::env::var("MIKADO_HARVEST").is_ok_and(|value| matches!(value.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no")))
}

/// what ran within the last pictures of the bottom screen: how many of them
/// ran each draw callback (0), sprite sheet (1) and place drawing sprites (2).
#[derive(Default)]
pub struct Signer {
    window: VecDeque<Vec<u64>>,
    counts: BTreeMap<u64, u32>,
}

impl Signer {
    /// a picture's draw callbacks, sheets and callers; whether what ran
    /// within the window changed with it.
    pub fn push(&mut self, tasks: &[u32], groups: &[u32], callers: &[u32]) -> bool {
        let mut changed = false;
        let items: Vec<u64> = [tasks, groups, callers]
            .iter()
            .enumerate()
            .flat_map(|(what, list)| list.iter().map(move |&value| ((what as u64) << 32) | u64::from(value)))
            .collect();
        for &item in &items {
            let count = self.counts.entry(item).or_insert(0);
            changed |= *count == 0;
            *count += 1;
        }
        self.window.push_back(items);
        if self.window.len() > WINDOW {
            for item in self.window.pop_front().unwrap_or_default() {
                if let Some(count) = self.counts.get_mut(&item) {
                    *count -= 1;
                    if *count == 0 {
                        self.counts.remove(&item);
                        changed = true;
                    }
                }
            }
        }
        changed
    }

    /// the draw callbacks, sheets and callers within the window.
    pub fn lists(&self) -> [Vec<u32>; 3] {
        let mut lists: [Vec<u32>; 3] = Default::default();
        for &item in self.counts.keys() {
            lists[(item >> 32) as usize].push(item as u32);
        }
        lists
    }

    /// a hash of what ran within the window, the ambient draw callbacks left
    /// out: FNV-1a, the same in every run and build.
    pub fn hash(&self) -> u64 {
        let mut hash = 0xCBF2_9CE4_8422_2325u64;
        for &item in self.counts.keys().filter(|&&item| item >> 32 != 0 || !AMBIENT.contains(&(item as u32))) {
            for byte in item.to_le_bytes() {
                hash = (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01B3);
            }
        }
        hash
    }
}

/// a screen to keep: where, which of its pictures, both screens at the
/// internal resolution (scale times the console's), its meta.txt, and the
/// line for index.txt with the first one.
pub struct Snapshot {
    pub dir: PathBuf,
    pub number: u32,
    pub bottom: zakuro_core::Screen,
    pub top: zakuro_core::Screen,
    pub scale: u32,
    pub meta: String,
    pub index: Option<String>,
}

/// the harvest's state: what ran, the signature showing and since when, the
/// signatures kept, and the thread writing them.
#[derive(Default)]
pub struct Harvest {
    /// the signals' count looked at last.
    pub seen: u64,
    pub signer: Signer,
    /// the kind what ran within the window sorts into, and its signature,
    /// worked out again only when that changes.
    pub signature: Option<(zakuro_gpu::hud::Shows, String)>,
    /// the signature showing, since when, over how many pictures, and
    /// whether its visit is done.
    showing: Option<(String, Instant, usize, bool)>,
    /// each signature met this run: its pictures, and when the last one was
    /// taken this run.
    kept: HashMap<String, (u32, Option<Instant>)>,
    /// when the last screen was kept.
    last: Option<Instant>,
    writer: Option<std::sync::mpsc::SyncSender<Snapshot>>,
}

/// a signature as its folder is named: the kind, then the hash.
pub fn signature(kind: zakuro_gpu::hud::Shows, hash: u64) -> String {
    format!("{}-{hash:016X}", kind.name())
}

/// config\hud_harvest.
pub fn root() -> Option<PathBuf> {
    zakuro_common::portable::config().map(|config| config.join("hud_harvest"))
}

/// the pictures of a signature kept in its folder in earlier runs.
pub fn kept_in(dir: &Path) -> u32 {
    (1..=MOST).take_while(|&number| dir.join(file_name("meta", number, "txt")).exists()).count() as u32
}

/// a picture's file: meta.txt for the first, meta-2.txt for the second.
fn file_name(name: &str, number: u32, extension: &str) -> String {
    if number <= 1 {
        format!("{name}.{extension}")
    } else {
        format!("{name}-{number}.{extension}")
    }
}

impl Harvest {
    /// the signature showing now; the number of the picture to take of it
    /// if it is due: steady for a second, not kept within two seconds of
    /// another, and new, or a later visit of one with fewer than MOST.
    /// kept says how many an earlier run kept of a signature not met yet.
    /// called once a new picture of the bottom screen.
    pub fn due(&mut self, now: Instant, signature: &str, kept: impl FnOnce() -> u32) -> Option<u32> {
        match &self.showing {
            Some((showing, ..)) if showing == signature => {}
            _ => {
                self.showing = Some((signature.to_owned(), now, 1, false));
                return None;
            }
        }
        let (_, since, pictures, done) = self.showing.as_mut()?;
        *pictures += 1;
        if *done || *pictures < WINDOW || now.duration_since(*since) < STEADY || self.last.is_some_and(|last| now.duration_since(last) < EVERY) {
            return None;
        }
        // one try a visit
        *done = true;
        let (count, last) = self.kept.entry(signature.to_owned()).or_insert_with(|| (kept(), None));
        if *count >= MOST || last.is_some_and(|last| now.duration_since(last) < AGAIN) {
            return None;
        }
        *count += 1;
        *last = Some(now);
        self.last = Some(now);
        Some(*count)
    }

    /// hands a screen to the thread writing them, dropped if it is still
    /// busy (never waited for); a screen dropped is not counted, so its
    /// next visit takes the same picture again.
    pub fn keep(&mut self, snapshot: Snapshot) {
        let signature = snapshot.dir.file_name().map(|name| name.to_string_lossy().into_owned());
        if !self.send(snapshot) {
            if let Some((count, last)) = signature.and_then(|signature| self.kept.get_mut(&signature)) {
                *count = count.saturating_sub(1);
                *last = None;
            }
        }
    }

    /// a screen handed to the writing thread, started if need be: whether
    /// it took it.
    fn send(&mut self, snapshot: Snapshot) -> bool {
        if self.writer.is_none() {
            let (send, receive) = std::sync::mpsc::sync_channel::<Snapshot>(2);
            let spawned = std::thread::Builder::new().name("hud harvest".into()).spawn(move || {
                for snapshot in receive {
                    if let Err(error) = write_snapshot(&snapshot) {
                        log::warn!("HUD harvest: {}: {error}", snapshot.dir.display());
                    }
                }
            });
            if spawned.is_err() {
                return false;
            }
            self.writer = Some(send);
        }
        let Some(writer) = &self.writer else { return false };
        let sent = writer.try_send(snapshot).is_ok();
        if !sent {
            log::warn!("HUD harvest: busy, a screen left out");
        }
        sent
    }
}

/// a screen's picture at twice the console's size, from scale times it.
pub fn shrunk(screen: &zakuro_core::Screen, scale: u32) -> Result<image::RgbaImage, String> {
    let (pixels, width, height) = screen;
    let image = image::RgbaImage::from_raw(*width, *height, pixels.to_vec()).ok_or("the picture's size doesn't match")?;
    if scale <= SAVED_SCALE {
        return Ok(image);
    }
    let (to_width, to_height) = ((width * SAVED_SCALE / scale).max(1), (height * SAVED_SCALE / scale).max(1));
    Ok(image::imageops::resize(&image, to_width, to_height, image::imageops::FilterType::Triangle))
}

/// writes a screen's pictures and meta.txt into its folder, and its line
/// into index.txt next to it with the first one.
pub fn write_snapshot(snapshot: &Snapshot) -> Result<(), String> {
    let number = snapshot.number;
    std::fs::create_dir_all(&snapshot.dir).map_err(|error| error.to_string())?;
    for (name, screen) in [("bottom", &snapshot.bottom), ("top", &snapshot.top)] {
        let file = file_name(name, number, "png");
        shrunk(screen, snapshot.scale)?.save(snapshot.dir.join(&file)).map_err(|error| format!("{file}: {error}"))?;
    }
    // meta.txt last: a picture counts once it is there
    std::fs::write(snapshot.dir.join(file_name("meta", number, "txt")), &snapshot.meta).map_err(|error| error.to_string())?;
    if let (Some(line), Some(root)) = (&snapshot.index, snapshot.dir.parent()) {
        use std::io::Write as _;
        let path = root.join("index.txt");
        let new = !path.exists();
        let mut file = std::fs::OpenOptions::new().create(true).append(true).open(&path).map_err(|error| error.to_string())?;
        if new {
            let _ = file.write_all(b"# [MIKADO] HUD: each screen kept in this folder, a line each: <signature> <first seen, unix seconds> <kind>\n");
        }
        file.write_all(format!("{line}\n").as_bytes()).map_err(|error| error.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sprite_blinking_within_the_window_keeps_one_signature() {
        let mut signer = Signer::default();
        signer.push(&[0x1E9414], &[0x11], &[0x10A9F4]);
        let steady = {
            let mut signer = Signer::default();
            signer.push(&[0x1E9414], &[0x11, 0xE], &[0x10A9F4]);
            signer.hash()
        };
        for picture in 0..100 {
            let groups: &[u32] = if picture % 7 < 3 { &[0x11, 0xE] } else { &[0x11] };
            signer.push(&[0x1E9414], groups, &[0x10A9F4]);
            assert_eq!(signer.hash(), steady, "picture {picture}");
        }
        // gone for longer than the window, it is another screen
        for _ in 0..WINDOW {
            signer.push(&[0x1E9414], &[0x11], &[0x10A9F4]);
        }
        assert_ne!(signer.hash(), steady);
        assert_eq!(signer.lists(), [vec![0x1E9414], vec![0x11], vec![0x10A9F4]]);
    }

    #[test]
    fn the_engine_s_draw_callbacks_tell_no_screen_apart() {
        let hash = |tasks: &[u32]| {
            let mut signer = Signer::default();
            signer.push(tasks, &[0x11], &[0x10A9F4]);
            signer.hash()
        };
        assert_eq!(hash(&[0x1E9414]), hash(&[0x102634, 0x1E9414, 0x121D7C]));
        assert_ne!(hash(&[0x1E9414]), hash(&[0x1E9414, 0x1D9198]));
        // a sheet is not a draw callback, whatever its number
        let mut signer = Signer::default();
        signer.push(&[], &[0x102634], &[]);
        assert_ne!(signer.hash(), Signer::default().hash());
        assert_eq!(Signer::default().hash(), 0xCBF2_9CE4_8422_2325, "the same in every run");
    }

    #[test]
    fn a_new_screen_is_kept_once_it_stayed_a_second() {
        let start = Instant::now();
        let at = |seconds: f32| start + Duration::from_secs_f32(seconds);
        let mut harvest = Harvest::default();
        // a picture every 1/30 s: a second's worth of them before it is kept
        let pictures = |harvest: &mut Harvest, from: f32, signature: &str| (0..WINDOW).map(|picture| harvest.due(at(from + picture as f32 / 30.0), signature, || 0)).collect::<Vec<_>>();
        assert!(pictures(&mut harvest, 0.0, "map-1").iter().all(Option::is_none), "not steady yet");
        assert_eq!(harvest.due(at(1.1), "map-1", || 0), Some(1));
        assert_eq!(harvest.due(at(5.0), "map-1", || 0), None, "once a visit");
        // another screen within two seconds of the last one kept waits
        pictures(&mut harvest, 1.2, "menu-2");
        assert_eq!(harvest.due(at(2.5), "menu-2", || 0), None);
        assert_eq!(harvest.due(at(3.2), "menu-2", || 0), Some(1));
        // a stall with no pictures in between is not a steady screen
        assert_eq!(harvest.due(at(10.0), "talk-5", || 0), None);
        assert_eq!(harvest.due(at(20.0), "talk-5", || 0), None, "two pictures ten seconds apart");
        // back to the field soon: not again; a visit a while later: again
        pictures(&mut harvest, 30.0, "map-1");
        assert_eq!(harvest.due(at(32.0), "map-1", || 0), None);
        pictures(&mut harvest, 100.0, "battle-4");
        assert_eq!(harvest.due(at(102.0), "battle-4", || MOST), None);
        pictures(&mut harvest, 200.0, "map-1");
        assert_eq!(harvest.due(at(202.0), "map-1", || 0), Some(2));
        // kept enough in an earlier run
        pictures(&mut harvest, 300.0, "title-3");
        assert_eq!(harvest.due(at(302.0), "title-3", || MOST), None);
    }

    #[test]
    fn a_screen_the_writer_had_no_room_for_is_taken_again_on_its_next_visit() {
        let start = Instant::now();
        let at = |seconds: f32| start + Duration::from_secs_f32(seconds);
        let mut harvest = Harvest::default();
        let visit = |harvest: &mut Harvest, from: f32| (0..=WINDOW).find_map(|picture| harvest.due(at(from + picture as f32 / 30.0 + 0.1), "map-1", || 0));
        assert_eq!(visit(&mut harvest, 0.0), Some(1));
        // the writer's queue full: dropped, not counted
        let (send, _receive) = std::sync::mpsc::sync_channel(0);
        harvest.writer = Some(send);
        let screen = (std::sync::Arc::new(vec![0u8; 4]), 1, 1);
        harvest.keep(Snapshot { dir: PathBuf::from("hud_harvest").join("map-1"), number: 1, bottom: screen.clone(), top: screen, scale: 1, meta: String::new(), index: None });
        harvest.due(at(5.0), "menu-2", || 0);
        assert_eq!(visit(&mut harvest, 6.0), Some(1), "the same picture again, well before two minutes");
    }

    #[test]
    fn a_screen_is_kept_at_twice_the_console_s_size_with_its_index_line() {
        let root = std::env::temp_dir().join(format!("zakuro-hud-harvest-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let screen = |width: u32, height: u32| (std::sync::Arc::new(vec![200u8; (width * height * 4) as usize]), width, height);
        let dir = root.join("menu-0123456789ABCDEF");
        let snapshot = |number, index: Option<&str>| Snapshot {
            dir: dir.clone(),
            number,
            bottom: screen(320 * 9, 240 * 9),
            top: screen(400 * 9, 240 * 9),
            scale: 9,
            meta: "kind=menu\n".into(),
            index: index.map(str::to_owned),
        };
        assert_eq!(kept_in(&dir), 0);
        write_snapshot(&snapshot(1, Some("menu-0123456789ABCDEF 7 menu"))).unwrap();
        assert_eq!(image::image_dimensions(dir.join("bottom.png")).unwrap(), (640, 480));
        assert_eq!(image::image_dimensions(dir.join("top.png")).unwrap(), (800, 480));
        assert_eq!(std::fs::read_to_string(dir.join("meta.txt")).unwrap(), "kind=menu\n");
        write_snapshot(&snapshot(2, None)).unwrap();
        assert!(dir.join("bottom-2.png").exists() && dir.join("meta-2.txt").exists());
        assert_eq!(kept_in(&dir), 2);
        let index = std::fs::read_to_string(root.join("index.txt")).unwrap();
        assert_eq!(index.lines().filter(|line| !line.starts_with('#')).collect::<Vec<_>>(), ["menu-0123456789ABCDEF 7 menu"]);
        let _ = std::fs::remove_dir_all(&root);
    }
}
