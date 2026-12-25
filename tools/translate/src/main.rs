//! Fits a fan translation of Shin Megami Tensei IV (a Luma3DS LayeredFS mod) to the port.
//!
//!     smt4-translate scan  <rom> <update.cia or -> <translation dir> <hd pack dir>
//!     smt4-translate build <rom> <update.cia or -> <translation dir> <hd pack dir> <out dir>
//!
//! The translation dir holds `romfs/` (and maybe `code.ips`), as in luma/titles/<title id>. The HD pack replaces
//! the game's English textures by their hash, so a texture the translation redrew has another hash and would show at
//! the 3DS's own size. `build` writes a texture pack layer, keyed by the translated textures' hashes: each one the HD
//! pack's picture of the English texture where the translation left it as it was, and the translated texture scaled
//! up where it changed it (its text). Font sheets go glyph by glyph: a glyph the English font has too takes the HD
//! pack's drawing of it.
//!
//! Nothing it writes is meant to be shared: it's all derived from the game and the packs.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use image::{imageops, GrayImage, RgbaImage};
use rayon::prelude::*;
use zakuro_fs::{Title, Update};
use zakuro_gpu::pack::{hash, Hashing};
use zakuro_gpu::raster::identity;
use zakuro_gpu::texture::{sample_texel, TextureFormat};

mod code;
mod formats;
use formats::{font_sheets, lz11, stex, Sheet};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // dump-code <rom> <update.cia> <out dir>: the game's own code and the update's, for looking into (never share them)
    if args.first().map(String::as_str) == Some("dump-code") {
        let (Some(rom), Some(update), Some(out)) = (args.get(1), args.get(2), args.get(3)) else {
            eprintln!("usage: smt4-translate dump-code <rom> <update.cia> <out dir>");
            return ExitCode::FAILURE;
        };
        let game = match Game::open(rom, update) {
            Ok(game) => game,
            Err(error) => {
                eprintln!("{error}");
                return ExitCode::FAILURE;
            }
        };
        let _ = std::fs::create_dir_all(out);
        for (name, code) in game.codes() {
            let file = Path::new(out).join(format!("code-{}.bin", name.split(' ').next().unwrap_or(name)));
            println!("{}: {} bytes", file.display(), code.len());
            let _ = std::fs::write(file, code);
        }
        return ExitCode::SUCCESS;
    }
    // stex-png <file.stex> <out.png>: a texture file as a picture (never share it)
    if args.first().map(String::as_str) == Some("stex-png") {
        let (Some(file), Some(out)) = (args.get(1), args.get(2)) else {
            eprintln!("usage: smt4-translate stex-png <file.stex> <out.png>");
            return ExitCode::FAILURE;
        };
        let bytes = std::fs::read(file).unwrap_or_default();
        let bytes = if bytes.first() == Some(&0x11) { lz11(&bytes).unwrap_or_default() } else { bytes };
        return match stex(&bytes).map(|t| t.rgba().save(out).map_err(|e| e.to_string())) {
            Ok(Ok(())) => ExitCode::SUCCESS,
            Ok(Err(e)) | Err(e) => {
                eprintln!("{file}: {e}");
                ExitCode::FAILURE
            }
        };
    }
    // grep-romfs <rom> <update.cia> <text>: the files of the game (the update's first) that hold the text
    if args.first().map(String::as_str) == Some("grep-romfs") {
        let (Some(rom), Some(update), Some(needle)) = (args.get(1), args.get(2), args.get(3)) else {
            eprintln!("usage: smt4-translate grep-romfs <rom> <update.cia> <text>");
            return ExitCode::FAILURE;
        };
        let Ok(game) = Game::open(rom, update) else { return ExitCode::FAILURE };
        let needle = needle.as_bytes();
        let sources = game.title.update().map(|u| &u.title).into_iter().chain(std::iter::once(&game.title));
        for (which, title) in ["update", "game"].iter().zip(sources) {
            let Some(romfs) = &title.romfs else { continue };
            let Ok(root) = romfs.root() else { continue };
            let mut stack = vec![(root, String::new())];
            while let Some((dir, prefix)) = stack.pop() {
                for (_, file) in romfs.files(&dir) {
                    let path = format!("{prefix}{}", file.name);
                    if let Some(bytes) = title.read_romfs(&file, 0, file.data_size as usize) {
                        if let Some(at) = bytes.windows(needle.len()).position(|w| w == needle) {
                            println!("{which}: {path} at {at:#x} ({} bytes)", bytes.len());
                        }
                    }
                }
                for (_, sub) in romfs.subdirs(&dir) {
                    let path = if sub.name.is_empty() { prefix.clone() } else { format!("{prefix}{}/", sub.name) };
                    stack.push((sub, path));
                }
            }
        }
        return ExitCode::SUCCESS;
    }
    // dump-file <rom> <update.cia> <romfs path> <out file>: a file as the game reads it (never share it)
    if args.first().map(String::as_str) == Some("dump-file") {
        let (Some(rom), Some(update), Some(path), Some(out)) = (args.get(1), args.get(2), args.get(3), args.get(4)) else {
            eprintln!("usage: smt4-translate dump-file <rom> <update.cia> <romfs path> <out file>");
            return ExitCode::FAILURE;
        };
        let bytes = Game::open(rom, update).ok().and_then(|game| game.read(path));
        return match bytes.map(|b| std::fs::write(out, b)) {
            Some(Ok(())) => ExitCode::SUCCESS,
            _ => {
                eprintln!("{path}: not found");
                ExitCode::FAILURE
            }
        };
    }
    let usage = "usage: smt4-translate scan|build <rom> <update.cia or -> <translation dir> <hd pack dir> [<out dir>]";
    let (Some(command), Some(rom), Some(update), Some(translation), Some(hd)) = (args.first(), args.get(1), args.get(2), args.get(3), args.get(4)) else {
        eprintln!("{usage}");
        return ExitCode::FAILURE;
    };
    let game = match Game::open(rom, update) {
        Ok(game) => game,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::FAILURE;
        }
    };
    // the folder laid out for the game as a Luma3DS mod, however deep in the one given
    let translation = match title_folder(Path::new(translation)) {
        Some(folder) => folder,
        None => {
            eprintln!("{translation} has no romfs/ for {TITLE_ID:016X} (luma/titles/{TITLE_ID:016X})");
            return ExitCode::FAILURE;
        }
    };
    println!("translation: {}", translation.display());
    let pack = HdPack::index(Path::new(hd));
    println!("HD pack: {} pictures", pack.pictures.len());
    match command.as_str() {
        "scan" => {
            if let Err(error) = port_code(&game, &translation, None) {
                eprintln!("{error}");
            }
            let pairs = pairs(&game, &translation);
            report(&pairs, &pack);
            ExitCode::SUCCESS
        }
        "build" => {
            let Some(out) = args.get(5) else {
                eprintln!("{usage}");
                return ExitCode::FAILURE;
            };
            if let Err(error) = port_code(&game, &translation, Some(Path::new(out))) {
                eprintln!("{error}");
                return ExitCode::FAILURE;
            }
            let pairs = pairs(&game, &translation);
            report(&pairs, &pack);
            if let Err(error) = std::fs::create_dir_all(out).and_then(|()| std::fs::write(Path::new(out).join("stand_ins.txt"), stand_ins(&pairs))) {
                eprintln!("{out}: {error}");
                return ExitCode::FAILURE;
            }
            match build(&pairs, &pack, &Path::new(out).join("textures")) {
                Ok(made) => {
                    println!("{made} HD pictures written to {out}");
                    // what the launcher reads: what this was made from, and how it went
                    let note = format!(
                        "made by smt4-translate {}
translation = {}
hd pack = {}
textures = {made}
",
                        env!("CARGO_PKG_VERSION"),
                        translation.display(),
                        hd
                    );
                    if let Err(error) = std::fs::write(Path::new(out).join("port.txt"), note) {
                        eprintln!("{out}: {error}");
                        return ExitCode::FAILURE;
                    }
                    ExitCode::SUCCESS
                }
                Err(error) => {
                    eprintln!("{error}");
                    ExitCode::FAILURE
                }
            }
        }
        _ => {
            eprintln!("{usage}");
            ExitCode::FAILURE
        }
    }
}

const TITLE_ID: u64 = 0x0004_0000_000E_5C00;

/// the folder of a translation laid out as a Luma3DS mod: the one given when it has a romfs/, else one named by the
/// title's id inside it (as the port's runtime finds it)
fn title_folder(dir: &Path) -> Option<PathBuf> {
    if dir.join("romfs").is_dir() {
        return Some(dir.to_owned());
    }
    let id = format!("{TITLE_ID:016X}");
    let mut stack = vec![(dir.to_owned(), 0)];
    while let Some((dir, depth)) = stack.pop() {
        for entry in std::fs::read_dir(&dir).ok()?.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            if path.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(&id)) {
                return Some(path);
            }
            if depth < 6 && path.file_name().is_some_and(|n| n != "port") {
                stack.push((path, depth + 1));
            }
        }
    }
    None
}

/// the game, with its update, whose RomFS is the one the game reads
struct Game {
    title: Title,
    /// the game without its update, for its own code
    base: Title,
}

impl Game {
    fn open(rom: &str, update: &str) -> Result<Game, String> {
        let mut title = Title::load(rom).map_err(|e| format!("could not read {rom}: {e}"))?;
        // "-": the game without its update, which runs the translation's code.ips as it is
        if update != "-" {
            let update = Update::load(update).map_err(|e| format!("could not read {update}: {e}"))?;
            title.attach_update(update);
        }
        let base = Title::load(rom).map_err(|e| format!("could not read {rom}: {e}"))?;
        Ok(Game { title, base })
    }

    /// the file at path as the game reads it, the update's when it has it
    fn read(&self, path: &str) -> Option<Vec<u8>> {
        let sources = self.title.update().map(|u| &u.title).into_iter().chain(std::iter::once(&self.title));
        for title in sources {
            let Some(romfs) = &title.romfs else { continue };
            if let Ok(entry) = romfs.lookup(path) {
                return title.read_romfs(&entry, 0, entry.data_size as usize).map(<[u8]>::to_vec);
            }
        }
        None
    }

    /// the code the game runs: the update's, and the game's own
    fn codes(&self) -> Vec<(&'static str, Vec<u8>)> {
        let mut out = Vec::new();
        if let Some(update) = self.title.update() {
            if let Ok(code) = update.title.code() {
                out.push(("v1.2.0 (update)", code));
            }
        }
        if let Ok(code) = self.base.code() {
            out.push(("v1.0.0", code));
        }
        out
    }
}

/// the translation's code.ips, made for the game's own code (v1.0.0), moved onto the update's, in out when given
fn port_code(game: &Game, translation: &Path, out: Option<&Path>) -> Result<(), String> {
    let Ok(patch) = std::fs::read(translation.join("code.ips")).or_else(|_| std::fs::read(translation.join("exefs").join("code.ips"))) else {
        println!("code: the translation doesn't change it");
        return Ok(());
    };
    let own = game.base.code().map_err(|e| format!("the game's code: {e}"))?;
    let Some(update) = game.title.update() else {
        println!("code: without the update the game runs the translation's code.ips as it is");
        return Ok(());
    };
    let update = update.title.code().map_err(|e| format!("the update's code: {e}"))?;
    let ported = code::port(&patch, &own, &update);
    println!(
        "code.ips: {} of its {} runs found in the update's code ({} by the nearest one's move), {} pointers moved",
        ported.moved, ported.runs, ported.by_neighbour, ported.pointers
    );
    let text = |bytes: &[u8]| bytes.iter().map(|&c| if (0x20..0x7F).contains(&c) { c as char } else { '.' }).collect::<String>();
    let records = formats::ips_records(&patch);
    for (offset, len) in ported.lost.iter().take(10) {
        println!("  not found: {offset:#08X}, {len} bytes");
        if std::env::var_os("SMT4_TRANSLATE_DEBUG").is_some() {
            let (from, to) = (offset - 16, offset + len + 16);
            println!("    game's: {:02X?}
            {:?}", &own[from..to], text(&own[from..to]));
            for (o, d) in records.iter().filter(|(o, _)| *o >= *offset && *o < offset + len) {
                println!("    writes at {o:#X}: {:?} {:02X?}", text(d), d);
            }
        }
    }
    // the check: the game's own code patched as the translation was made for, and the update's with the patch
    // moved, say the same where the pointers point
    let own_patched = zakuro_fs::patch::ips(&patch, &own).map_err(|e| e.to_string())?;
    let update_patched = zakuro_fs::patch::ips(&ported.patch, &update).map_err(|e| e.to_string())?;
    let same = ported.targets.iter().filter(|(a, b)| own_patched.get(*a..a + 16) == update_patched.get(*b..b + 16)).count();
    println!("  {same} of the {} pointers it writes point at the same 16 bytes as in the game's own code", ported.targets.len());
    for (a, b) in ported.targets.iter().filter(|(a, b)| own_patched.get(*a..a + 16) != update_patched.get(*b..b + 16)).take(5) {
        println!("    {a:#X}: {:?}  vs  {b:#X}: {:?}", text(&own_patched[*a..a + 16]), text(&update_patched[*b..b + 16]));
    }
    if !ported.lost.is_empty() {
        return Err(format!("{} runs of code.ips weren't found in the update's code", ported.lost.len()));
    }
    if let Some(out) = out {
        std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
        std::fs::write(out.join("code.ips"), &ported.patch).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// a texture of the game, decoded
#[derive(Clone)]
struct Texture {
    width: u32,
    height: u32,
    format: TextureFormat,
    data: Vec<u8>,
}

impl Texture {
    fn hash(&self) -> u64 {
        let mut rows = Vec::new();
        hash(Hashing::Rows, &self.data, self.format, self.width, self.height, &mut rows).unwrap_or(0)
    }

    fn number(&self) -> u32 {
        (0..14).find(|&n| TextureFormat::from_raw(n) == self.format).unwrap_or(0)
    }

    fn pack_name(&self) -> String {
        format!("tex1_{}x{}_{:016X}_{}_mip0.png", self.width, self.height, self.hash(), self.number())
    }

    fn rgba(&self) -> RgbaImage {
        RgbaImage::from_fn(self.width, self.height, |x, y| image::Rgba(sample_texel(&self.data, self.format, self.width, x, y)))
    }
}

/// what a texture is: a whole picture, or a font's sheet with its glyph cells
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Picture,
    Font { cell: (u32, u32), columns: u32, rows: u32 },
}

/// a texture the translation redrew, and the game's own in its place
struct Pair {
    path: String,
    kind: Kind,
    original: Option<Texture>,
    translated: Texture,
    /// the font's other English sheets, for glyphs that moved between sheets
    font: Vec<Texture>,
}

/// every texture the translation's RomFS changes
fn pairs(game: &Game, translation: &Path) -> Vec<Pair> {
    let romfs = translation.join("romfs");
    let mut files = Vec::new();
    walk(&romfs, &mut files);
    let mut out = Vec::new();
    let mut skipped: HashMap<String, usize> = HashMap::new();
    for file in files {
        let path = file.strip_prefix(&romfs).unwrap().to_string_lossy().replace('\\', "/");
        let lower = path.to_ascii_lowercase();
        let Ok(new) = std::fs::read(&file) else { continue };
        let old = game.read(&path);
        if lower.ends_with(".stex") || lower.ends_with(".cmp") {
            let decode = |bytes: &[u8]| -> Option<Texture> {
                let bytes = if bytes.first() == Some(&0x11) { lz11(bytes).ok()? } else { bytes.to_vec() };
                stex(&bytes).ok()
            };
            let Some(translated) = decode(&new) else {
                *skipped.entry("unreadable .stex".into()).or_default() += 1;
                continue;
            };
            let original = old.as_deref().and_then(decode);
            out.push(Pair { path, kind: Kind::Picture, original, translated, font: Vec::new() });
        } else if lower.ends_with(".bcfnt") {
            let new_sheets = font_sheets(&new).unwrap_or_default();
            let old_sheets: Vec<Sheet> = old.as_deref().and_then(|o| font_sheets(o).ok()).unwrap_or_default();
            let english: Vec<Texture> = old_sheets.iter().map(|s| s.texture.clone()).collect();
            for (i, sheet) in new_sheets.into_iter().enumerate() {
                let original = old_sheets.get(i).map(|s| s.texture.clone());
                out.push(Pair {
                    path: format!("{path}#{i}"),
                    kind: Kind::Font { cell: sheet.cell, columns: sheet.columns, rows: sheet.rows },
                    original,
                    translated: sheet.texture,
                    font: english.clone(),
                });
            }
        } else {
            let ext = lower.rsplit_once('.').map_or("", |(_, e)| e).to_owned();
            *skipped.entry(format!(".{ext}")).or_default() += 1;
        }
    }
    let mut skipped: Vec<_> = skipped.into_iter().collect();
    skipped.sort();
    println!("files the textures step leaves as they are: {skipped:?}");
    out
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            walk(&path, out);
        } else {
            out.push(path);
        }
    }
}

/// the HD pack's pictures by the hash of the texture they replace
struct HdPack {
    pictures: HashMap<u64, PathBuf>,
}

impl HdPack {
    fn index(dir: &Path) -> HdPack {
        let mut files = Vec::new();
        walk(dir, &mut files);
        let mut pictures = HashMap::new();
        for file in files {
            let name = file.file_name().unwrap_or_default().to_string_lossy().to_string();
            // tex1_<w>x<h>_<hash>_<format>[_mip0].png
            let parts: Vec<&str> = name.trim_end_matches(".png").split('_').collect();
            if parts.len() >= 4 && parts[0] == "tex1" {
                if let Ok(hash) = u64::from_str_radix(parts[2], 16) {
                    pictures.insert(hash, file);
                }
            }
        }
        HdPack { pictures }
    }
}

fn report(pairs: &[Pair], pack: &HdPack) {
    let (mut same, mut no_original, mut no_hd, mut fits) = (0, 0, 0, 0);
    let mut fonts = 0;
    for pair in pairs {
        match &pair.original {
            None => no_original += 1,
            Some(original) if original.hash() == pair.translated.hash() => same += 1,
            Some(original) if pack.pictures.contains_key(&original.hash()) => {
                fits += 1;
                if matches!(pair.kind, Kind::Font { .. }) {
                    fonts += 1;
                }
            }
            Some(_) => no_hd += 1,
        }
    }
    for pair in pairs.iter().filter(|p| p.original.is_none()).take(8) {
        println!("  new: {}", pair.path);
    }
    println!(
        "textures: {} the translation has; {same} as the game's own, {no_original} new, {no_hd} the HD pack doesn't replace, {fits} to redraw over the HD pack ({fonts} font sheets)",
        pairs.len()
    );
}

/// the HD pictures of the translated textures, in out
fn build(pairs: &[Pair], pack: &HdPack, out: &Path) -> Result<usize, String> {
    std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    let made: Vec<Result<bool, String>> = pairs.par_iter().map(|pair| redraw(pair, pack, out)).collect();
    let mut count = 0;
    for result in made {
        match result {
            Ok(true) => count += 1,
            Ok(false) => {}
            Err(error) => eprintln!("  {error}"),
        }
    }
    Ok(count)
}

/// what the single screen's layouts know the translated textures by, each with the game's own it is in place of: the
/// layouts name the game's
fn stand_ins(pairs: &[Pair]) -> String {
    let known = |texture: &Texture| identity(&texture.data, texture.width, texture.height);
    let mut out = String::new();
    let mut seen = std::collections::HashSet::new();
    for pair in pairs {
        // text goes by its font's first sheet, whichever one its letters are on: translations add letters and move them
        let original = match pair.kind {
            Kind::Font { .. } => pair.font.first(),
            Kind::Picture => pair.original.as_ref(),
        };
        let Some(original) = original else { continue };
        let (translated, original) = (known(&pair.translated), known(original));
        if translated != original && seen.insert(translated) {
            out += &format!("{translated:016X} {original:016X} {}\n", pair.path);
        }
    }
    out
}

fn load_png(path: &Path) -> Result<RgbaImage, String> {
    Ok(image::open(path).map_err(|e| format!("{}: {e}", path.display()))?.to_rgba8())
}

/// one translated texture drawn at the HD pack's size: whether it wrote one
fn redraw(pair: &Pair, pack: &HdPack, out: &Path) -> Result<bool, String> {
    let new = pair.translated.rgba();
    // a font sheet the English font hasn't (the translation's added letters): at the scale the HD pack draws the
    // font's other sheets at
    if let (None, Kind::Font { cell, columns, rows }) = (&pair.original, pair.kind) {
        let sheets = english_sheets(pair, pack);
        let Some(scale) = sheets.iter().find_map(|(english, hd)| hd.as_ref().map(|hd| (hd.width() / english.width().max(1), hd.height() / english.height().max(1)))) else {
            return Ok(false);
        };
        let picture = glyphs_over_hd(&new, scale, &sheets, cell, columns, rows);
        return save(pair, &new, &picture, out);
    }
    let Some(original) = &pair.original else { return Ok(false) };
    let translated_hash = pair.translated.hash();
    if original.hash() == translated_hash {
        return Ok(false);
    }
    let Some(hd_path) = pack.pictures.get(&original.hash()) else { return Ok(false) };
    let hd = load_png(hd_path).map_err(|e| format!("{}: {e}", pair.path))?;
    let picture = match pair.kind {
        Kind::Picture => {
            if (original.width, original.height) != (new.width(), new.height()) {
                // drawn at another size: scaled as a whole
                let (sx, sy) = (hd.width() / original.width.max(1), hd.height() / original.height.max(1));
                upscale(&new, new.width() * sx.max(1), new.height() * sy.max(1))
            } else {
                over_hd(&original.rgba(), &new, &hd)
            }
        }
        Kind::Font { cell, columns, rows } => {
            let scale = (hd.width() / original.width.max(1), hd.height() / original.height.max(1));
            glyphs_over_hd(&new, scale, &english_sheets(pair, pack), cell, columns, rows)
        }
    };
    save(pair, &new, &picture, out)
}

/// the English font's sheets, each with the HD pack's picture of it when it has one
fn english_sheets(pair: &Pair, pack: &HdPack) -> Vec<(RgbaImage, Option<RgbaImage>)> {
    pair.font.iter().map(|t| (t.rgba(), pack.pictures.get(&t.hash()).and_then(|p| load_png(p).ok()))).collect()
}

/// the HD picture under the name the translated texture takes, and a preview when asked for
fn save(pair: &Pair, new: &RgbaImage, picture: &RgbaImage, out: &Path) -> Result<bool, String> {
    let name = pair.translated.pack_name();
    let dir = out.join(pair.path.rsplit_once('/').map_or("", |(dir, _)| dir));
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    picture.save(dir.join(&name)).map_err(|e| format!("{name}: {e}"))?;
    // to look at: the translated texture as the 3DS shows it, and as the port will, over grey
    if let Some(previews) = std::env::var_os("SMT4_TRANSLATE_PREVIEW") {
        let (w, h) = picture.dimensions();
        let mut sheet = RgbaImage::from_pixel(w * 2 + 8, h, image::Rgba([96, 96, 96, 255]));
        let mut over_grey = |picture: &RgbaImage, at: u32| {
            for (x, y, p) in picture.enumerate_pixels() {
                let a = p.0[3] as u32;
                let blend = |c: u8| ((c as u32 * a + 96 * (255 - a)) / 255) as u8;
                sheet.put_pixel(x + at, y, image::Rgba([blend(p.0[0]), blend(p.0[1]), blend(p.0[2]), 255]));
            }
        };
        over_grey(&imageops::resize(new, w, h, imageops::FilterType::Nearest), 0);
        over_grey(picture, w + 8);
        let file = Path::new(&previews).join(format!("{}.png", pair.path.replace(['/', '#'], "_")));
        let _ = std::fs::create_dir_all(Path::new(&previews));
        let _ = sheet.save(file);
    }
    Ok(true)
}

/// the translated texture scaled up smoothly, its alpha with it
fn upscale(picture: &RgbaImage, width: u32, height: u32) -> RgbaImage {
    imageops::resize(picture, width, height, imageops::FilterType::CatmullRom)
}

/// whether two texels differ by more than the formats' rounding
fn differs(a: &image::Rgba<u8>, b: &image::Rgba<u8>) -> bool {
    a.0.iter().zip(b.0.iter()).any(|(x, y)| x.abs_diff(*y) > 3)
}

/// the HD picture where the translated texture is the English one, the translated one scaled up where it changed,
/// blended over a soft edge
fn over_hd(original: &RgbaImage, translated: &RgbaImage, hd: &RgbaImage) -> RgbaImage {
    let (w, h) = translated.dimensions();
    let mut mask = GrayImage::new(w, h);
    for (x, y, texel) in translated.enumerate_pixels() {
        if differs(texel, original.get_pixel(x, y)) {
            // a texel either side too, for the scaling's reach
            for dy in -1i32..=1 {
                for dx in -1i32..=1 {
                    let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                    if nx >= 0 && ny >= 0 && (nx as u32) < w && (ny as u32) < h {
                        mask.put_pixel(nx as u32, ny as u32, image::Luma([255]));
                    }
                }
            }
        }
    }
    let (hw, hh) = hd.dimensions();
    let big = upscale(translated, hw, hh);
    let soft = imageops::resize(&mask, hw, hh, imageops::FilterType::Triangle);
    let mut out = hd.clone();
    for (x, y, pixel) in out.enumerate_pixels_mut() {
        let m = soft.get_pixel(x, y).0[0] as u32;
        if m == 0 {
            continue;
        }
        let new = big.get_pixel(x, y);
        for c in 0..4 {
            pixel.0[c] = ((pixel.0[c] as u32 * (255 - m) + new.0[c] as u32 * m) / 255) as u8;
        }
    }
    out
}

/// a font sheet: each glyph cell the HD pack's drawing of the same glyph in the English font (found by its texels,
/// on any of its sheets), else the translated glyph scaled up
fn glyphs_over_hd(
    translated: &RgbaImage,
    scale: (u32, u32),
    english: &[(RgbaImage, Option<RgbaImage>)],
    cell: (u32, u32),
    columns: u32,
    rows: u32,
) -> RgbaImage {
    let (w, h) = translated.dimensions();
    let (sx, sy) = (scale.0.max(1), scale.1.max(1));
    let mut out = upscale(translated, w * sx, h * sy);
    // the glyphs the English font draws, by their texels, and where the HD pack has them
    let (cw, ch) = (cell.0 + 1, cell.1 + 1);
    let key = |picture: &RgbaImage, cx: u32, cy: u32| -> Option<Vec<u8>> {
        let (x0, y0) = (cx * cw, cy * ch);
        if x0 + cw > picture.width() || y0 + ch > picture.height() {
            return None;
        }
        let mut bytes = Vec::with_capacity((cw * ch) as usize);
        for y in y0..y0 + ch {
            for x in x0..x0 + cw {
                // alpha is the glyph in an A8 / A4 / LA sheet
                bytes.push(picture.get_pixel(x, y).0[3] >> 3);
            }
        }
        Some(bytes)
    };
    let mut known: HashMap<Vec<u8>, (usize, u32, u32)> = HashMap::new();
    for (sheet, (picture, hd_picture)) in english.iter().enumerate() {
        if hd_picture.is_none() {
            continue;
        }
        for cy in 0..rows {
            for cx in 0..columns {
                if let Some(k) = key(picture, cx, cy) {
                    known.entry(k).or_insert((sheet, cx, cy));
                }
            }
        }
    }
    for cy in 0..rows {
        for cx in 0..columns {
            let Some(k) = key(translated, cx, cy) else { continue };
            let Some(&(sheet, ex, ey)) = known.get(&k) else { continue };
            let Some(source) = english[sheet].1.as_ref() else { continue };
            let (ssx, ssy) = (source.width() / english[sheet].0.width().max(1), source.height() / english[sheet].0.height().max(1));
            if (ssx, ssy) != (sx, sy) {
                continue;
            }
            let glyph = imageops::crop_imm(source, ex * cw * sx, ey * ch * sy, cw * sx, ch * sy).to_image();
            imageops::replace(&mut out, &glyph, (cx * cw * sx) as i64, (cy * ch * sy) as i64);
        }
    }
    out
}
