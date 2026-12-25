//! mods, kept in the data directory's mods folder under the title's id, laid
//! out the way Luma3DS and Citra take them.

use std::path::{Path, PathBuf};

use zakuro_common::memory_map::PAGE_SIZE;
use zakuro_fs::ncch::ExHeader;
use zakuro_fs::{lz77, patch, FsError, Title};

/// the folder a title's mods go in.
pub fn dir(data_dir: &Path, program_id: u64) -> PathBuf {
    // [MIKADO] T070: the portable install's mods folder, beside its save
    // folder, when that is the data folder
    let portable = zakuro_common::portable::save().is_some_and(|save| save == data_dir);
    let mods = match zakuro_common::portable::mods() {
        Some(mods) if portable => mods,
        _ => data_dir.join("mods"),
    };
    let upper = mods.join(format!("{program_id:016X}"));
    let lower = mods.join(format!("{program_id:016x}"));
    if !upper.exists() && lower.exists() { lower } else { upper }
}

/// [MIKADO] T130: the translation the game runs with, a folder of the
/// portable install's translations folder, set before the game loads.
static TRANSLATION: std::sync::RwLock<Option<PathBuf>> = std::sync::RwLock::new(None);

/// [MIKADO] T130: sets the translation the game runs with, or none.
pub fn set_translation(folder: Option<PathBuf>) {
    *TRANSLATION.write().unwrap_or_else(|e| e.into_inner()) = folder;
}

/// [MIKADO] T152: whether the port's "Exit Game" items are in the game's menus
/// (the launcher's installer leaves them out with the game alone).
static EXIT_GAME: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// [MIKADO] T152: puts the port's "Exit Game" items in the game's menus, or not.
pub fn set_exit_game(on: bool) {
    EXIT_GAME.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// [MIKADO] T152: whether the port's "Exit Game" items are in the game's menus.
pub fn exit_game() -> bool {
    EXIT_GAME.load(std::sync::atomic::Ordering::Relaxed)
}

/// [MIKADO] T130: the translation the game runs with.
pub fn translation() -> Option<PathBuf> {
    TRANSLATION.read().unwrap_or_else(|e| e.into_inner()).clone()
}

/// [MIKADO] T130: the folder of a translation laid out for the title as a
/// Luma3DS mod, with its romfs/ and code.ips: the translation's own folder,
/// or one named by the title's id inside it (luma/titles/<id>), however deep.
pub fn translation_title(translation: &Path, program_id: u64) -> Option<PathBuf> {
    if translation.join("romfs").is_dir() {
        return Some(translation.to_owned());
    }
    let id = format!("{program_id:016X}");
    let mut stack = vec![(translation.to_owned(), 0)];
    while let Some((dir, depth)) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            if path.file_name().is_some_and(|name| name.to_string_lossy().eq_ignore_ascii_case(&id)) {
                return Some(path);
            }
            if depth < 6 && path.file_name().is_some_and(|name| name != "port") {
                stack.push((path, depth + 1));
            }
        }
    }
    None
}

/// [MIKADO] T140: Shin Megami Tensei IV (USA), the game the port's own menu
/// items are for.
const SMT4: u64 = 0x0004_0000_000E_5C00;

/// [MIKADO] T141: what tools/padicons/make_exit.py made for the game, or
/// for the translation it runs with: cache/port_assets/en or
/// cache/port_assets/<translation>, with romfs/ and textures/.
pub fn port_assets(program_id: u64) -> Option<PathBuf> {
    if program_id != SMT4 {
        return None;
    }
    let name = translation().and_then(|t| t.file_name().map(|n| n.to_string_lossy().into_owned())).unwrap_or_else(|| "en".to_owned());
    Some(zakuro_common::portable::cache()?.join("port_assets").join(name))
}

/// [MIKADO] T140: a file of the game as the layers would leave it: the
/// translation's, the player's mods', or the game's (the update's first).
fn layered_file(title: &Title, translated: Option<&Path>, mods: &Path, path: &str) -> Option<Vec<u8>> {
    for dir in translated.into_iter().chain(std::iter::once(mods)) {
        if let Ok(bytes) = std::fs::read(dir.join("romfs").join(path)) {
            return Some(bytes);
        }
    }
    let sources = title.update().map(|u| &u.title).into_iter().chain(std::iter::once(title));
    for source in sources {
        let Some(romfs) = &source.romfs else { continue };
        if let Ok(entry) = romfs.lookup(path) {
            return source.read_romfs(&entry, 0, entry.data_size as usize).map(<[u8]>::to_vec);
        }
    }
    None
}

/// [MIKADO] T140: a TBCR table file (the game's .tbb) with an entry added to
/// its first table: "TBCR", its header's size, how many tables, then where
/// each table after the first starts (from 0x20); each table "TBL1", the
/// size of its entries, 0, 0x10, the entries, padded to 16 bytes.
pub fn tbb_with_entry(file: &[u8], entry: &[u8]) -> Option<Vec<u8>> {
    let word = |at: usize| Some(u32::from_le_bytes(file.get(at..at + 4)?.try_into().ok()?) as usize);
    if file.get(..4) != Some(b"TBCR") {
        return None;
    }
    let count = word(8)?;
    if !(1..=4).contains(&count) {
        return None;
    }
    let mut tables = Vec::new();
    for i in 0..count {
        let start = 0x20 + if i == 0 { 0 } else { word(0x10 + 4 * (i - 1))? };
        if file.get(start..start + 4)? != b"TBL1" {
            return None;
        }
        let size = word(start + 4)?;
        tables.push((file.get(start..start + 16)?.to_vec(), file.get(start + 16..start + 16 + size)?.to_vec()));
    }
    tables[0].1.extend_from_slice(entry);
    let size = tables[0].1.len() as u32;
    tables[0].0[4..8].copy_from_slice(&size.to_le_bytes());
    let mut header = file.get(..0x20)?.to_vec();
    let mut body = Vec::new();
    for (i, (head, entries)) in tables.iter().enumerate() {
        if i > 0 {
            header[0x10 + 4 * (i - 1)..0x14 + 4 * (i - 1)].copy_from_slice(&(body.len() as u32).to_le_bytes());
        }
        body.extend_from_slice(head);
        body.extend_from_slice(entries);
        while body.len() % 16 != 0 {
            body.push(0);
        }
    }
    header.extend_from_slice(&body);
    Some(header)
}

/// [MIKADO] T140: a fixed-size text field, zero-padded.
fn field(text: &str, len: usize) -> Vec<u8> {
    let mut bytes: Vec<u8> = text.bytes().take(len - 1).collect();
    bytes.resize(len, 0);
    bytes
}

/// [MIKADO] T140: the files the port changes for its own menu items, in the
/// cache: title/TitleTable.tbb with "Exit Game" (overrides/exit.c), in the
/// language of the table it's added to. The folder to lay over the rest, none
/// for another game or when there's nothing to change.
fn port_files(title: &Title, translated: Option<&Path>, mods: &Path) -> Option<PathBuf> {
    if title.program_id() != SMT4 || !exit_game() {
        return None;
    }
    let dir = zakuro_common::portable::cache()?.join("port_romfs");
    let path = "title/TitleTable.tbb";
    let table = layered_file(title, translated, mods, path)?;
    // the title menu's four entries, 86 bytes each: a 22-byte name, a 64-byte help line
    let first = table.get(0x30..0x30 + 22)?;
    let name = String::from_utf8_lossy(first.split(|&b| b == 0).next().unwrap_or_default()).into_owned();
    let (exit, help) = match name.as_str() {
        "Novo Jogo" => ("Sair do Jogo", "Fechar o jogo."),
        _ => ("Exit Game", "Close the game."),
    };
    let entry: Vec<u8> = [field(exit, 22), field(help, 64)].concat();
    let made = tbb_with_entry(&table, &entry).filter(|_| table.get(0x24..0x28) == Some(&(4u32 * 86).to_le_bytes()[..]))?;
    let file = dir.join("romfs").join(path);
    std::fs::create_dir_all(file.parent()?).ok()?;
    std::fs::write(&file, made).ok()?;
    log::info!("port: {path} with \"{exit}\"");
    Some(dir)
}

/// [MIKADO] T130: what the port made of a translation for itself (its
/// code.ips moved onto the update's code, its textures over the HD pack),
/// in the translation's port folder.
pub fn translation_port(translation: &Path) -> PathBuf {
    translation.join("port")
}

/// [MIKADO] T155: the translation's textures by what the single screen's
/// layouts know a texture by, each with the game's own it is in place of, as
/// the launcher's tool wrote them down: none without a translation, or with
/// one prepared before there was such a list.
pub fn stand_ins() -> std::collections::HashMap<u64, u64> {
    let list = translation().and_then(|t| std::fs::read_to_string(translation_port(&t).join("stand_ins.txt")).ok());
    let number = |word: Option<&str>| word.and_then(|word| u64::from_str_radix(word, 16).ok());
    list.iter()
        .flat_map(|list| list.lines())
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            Some((number(words.next())?, number(words.next())?))
        })
        .collect()
}

/// the folder of a title's texture pack, in its mods folder, laid out as in
/// Citra's load/textures/<title id>.
pub fn textures(data_dir: &Path, program_id: u64) -> PathBuf {
    dir(data_dir, program_id).join("textures")
}

/// [MIKADO] T041: a button icon pack of a title, drawn over its texture
/// pack, icons/<style> in its mods folder.
pub fn icons(data_dir: &Path, program_id: u64, style: &str) -> PathBuf {
    dir(data_dir, program_id).join("icons").join(style)
}

/// the files that change a title's code, each in the mod's folder or in its
/// exefs folder.
const CODE: [&str; 3] = ["code.bin", "code.ips", "code.bps"];

/// the extended header a mod gives in place of the title's, in its folder,
/// which a mod that makes the code longer needs.
const EXHEADER: &str = "exheader.bin";

/// whether the title's mods folder holds a mod.
pub fn present(data_dir: &Path, program_id: u64) -> bool {
    // [MIKADO] T130: a translation is a mod too
    if translation().is_some_and(|t| translation_title(&t, program_id).is_some()) {
        return true;
    }
    let dir = dir(data_dir, program_id);
    let files = ["romfs", "romfs_ext"].iter().any(|part| std::fs::read_dir(dir.join(part)).is_ok_and(|mut entries| entries.next().is_some()));
    files || CODE.iter().any(|name| find(&dir, name).is_some()) || dir.join(EXHEADER).is_file()
}

/// the exheader.bin of the title's mods, the 0x400 bytes that describe the
/// program and what they say, when it looks like the title's, its code
/// starting where the title's does, as an exheader still encrypted would
/// not. the code in the ExeFS is the game's own, so whether it is
/// compressed stays as the game's exheader says.
pub fn exheader(title: &Title, data_dir: &Path) -> Option<(Vec<u8>, ExHeader)> {
    let path = dir(data_dir, title.program_id()).join(EXHEADER);
    let mut bytes = std::fs::read(&path).ok()?;
    let Some(described) = bytes.get(..ExHeader::HASHED_SIZE) else {
        log::warn!("mods: {} is {} bytes, an exheader has {}", path.display(), bytes.len(), ExHeader::HASHED_SIZE);
        return None;
    };
    match ExHeader::parse(described) {
        Ok(mut exheader) if exheader.text.address == title.exheader.text.address => {
            exheader.compress_code = title.exheader.compress_code;
            bytes.truncate(ExHeader::HASHED_SIZE);
            bytes[0x0D] = bytes[0x0D] & !1 | title.exheader.compress_code as u8;
            Some((bytes, exheader))
        }
        Ok(_) => {
            log::warn!("mods: {} is not this game's exheader, or is still encrypted, it is left out", path.display());
            None
        }
        Err(error) => {
            log::warn!("mods: {}: {error}", path.display());
            None
        }
    }
}

fn find(dir: &Path, name: &str) -> Option<PathBuf> {
    [dir.join("exefs").join(name), dir.join(name)].into_iter().find(|path| path.is_file())
}

/// a patch format, applying a patch to data.
type Patch = fn(&[u8], &[u8]) -> Result<Vec<u8>, FsError>;

/// the title's code with its mods' changes to it, a code.bin in its place,
/// then a code.ips or code.bps patch over it, and whether there were any.
pub fn code(title: &Title, data_dir: Option<&Path>) -> Result<(Vec<u8>, bool), FsError> {
    let original = title.code()?;
    let Some(data_dir) = data_dir else {
        return Ok((original, false));
    };
    let mut code = original.clone();
    // [MIKADO] T130: the translation's code.ips first: the one made for the
    // game's own code, or with the update the one the port moved onto the
    // update's
    if let Some(translation) = translation() {
        let patch = match title.update() {
            Some(_) => Some(translation_port(&translation).join("code.ips")).filter(|p| p.is_file()),
            None => translation_title(&translation, title.program_id()).map(|t| t.join("code.ips")).filter(|p| p.is_file()),
        };
        let made_for_own = translation_title(&translation, title.program_id()).is_some_and(|t| t.join("code.ips").is_file());
        match patch {
            Some(path) => match std::fs::read(&path).map_err(FsError::from).and_then(|p| patch::ips(&p, &code)) {
                Ok(patched) => {
                    code = patched;
                    log::info!("translation: {} patched the game's code", path.display());
                }
                Err(error) => log::warn!("translation: {}: {error}", path.display()),
            },
            None if made_for_own => log::warn!(
                "translation: its code.ips is made for the game without the update and hasn't been moved onto the update's code, prepare it in the launcher; the text in the code stays in English"
            ),
            None => {}
        }
    }
    let dir = dir(data_dir, title.program_id());
    if let Some(path) = find(&dir, "code.bin") {
        match std::fs::read(&path) {
            Ok(bytes) => {
                code = decompressed(bytes, title);
                log::info!("mods: the game's code is {}", path.display());
            }
            Err(error) => log::warn!("mods: {}: {error}", path.display()),
        }
    }
    let patches: [(&str, Patch); 2] = [("code.ips", patch::ips), ("code.bps", patch::bps)];
    for (name, apply) in patches {
        let Some(path) = find(&dir, name) else { continue };
        match std::fs::read(&path).map_err(FsError::from).and_then(|patch| apply(&patch, &code)) {
            Ok(patched) => {
                code = patched;
                log::info!("mods: {} patched the game's code", path.display());
            }
            Err(error) => log::warn!("mods: {}: {error}", path.display()),
        }
    }
    let modded = code != original;
    Ok((code, modded))
}

/// a code.bin as the game runs it. most are kept decompressed, one that is
/// too short for the segments the exheader describes is still compressed.
fn decompressed(bytes: Vec<u8>, title: &Title) -> Vec<u8> {
    let exheader = &title.exheader;
    let needed = (exheader.text.num_pages + exheader.rodata.num_pages) * PAGE_SIZE + exheader.data.size;
    if bytes.len() >= needed as usize {
        return bytes;
    }
    lz77::decompress(&bytes).unwrap_or(bytes)
}

/// lays the title's mods over it, saying in the log what they changed.
pub fn lay(title: &mut Title, data_dir: Option<&Path>) {
    let Some(data_dir) = data_dir else {
        return;
    };
    let dir = dir(data_dir, title.program_id());
    // [MIKADO] T130: the translation under the player's own mods
    let translated = translation().and_then(|t| translation_title(&t, title.program_id()));
    if let Some(translated) = &translated {
        log::info!("translation: {}", translated.display());
    }
    if !dir.is_dir() && translated.is_none() {
        return;
    }
    if let Some((_, exheader)) = exheader(title, data_dir) {
        log::info!("mods: the game's exheader is {}", dir.join(EXHEADER).display());
        title.exheader = exheader;
    }
    // [MIKADO] T140: over everything, the files the port changes for its own
    // menu items, made from the ones the layers below leave
    let port = port_files(title, translated.as_deref(), &dir);
    // [MIKADO] T141: and the Burroughs menu's Exit Game button, which
    // tools/padicons/make_exit.py makes for the game or the translation
    let assets = port_assets(title.program_id()).filter(|a| exit_game() && a.join("romfs").is_dir());
    if let Some(assets) = &assets {
        log::info!("port: {}", assets.display());
    }
    let layers: Vec<&Path> = translated
        .as_deref()
        .into_iter()
        .chain(std::iter::once(dir.as_path()))
        .chain(assets.as_deref())
        .chain(port.as_deref())
        .collect();
    match title.lay_mods_layers(&layers) {
        Ok(Some(changes)) => log::info!(
            "mods from {}: {} files replaced, {} added, {} patched, {} removed",
            dir.display(),
            changes.replaced,
            changes.added,
            changes.patched,
            changes.removed
        ),
        Ok(None) => log::info!("mods: {} changes nothing in the game's files", dir.display()),
        Err(error) => log::warn!("mods: {} can't be laid over the game: {error}", dir.display()),
    }
    // and over the update's files, which a game reads besides its own
    if let Some(update) = title.update_mut() {
        match update.title.lay_mods_layers(&layers) {
            Ok(Some(changes)) => log::info!(
                "mods over the update's files: {} replaced, {} added, {} patched, {} removed",
                changes.replaced,
                changes.added,
                changes.patched,
                changes.removed
            ),
            Ok(None) => {}
            Err(error) => log::warn!("mods: {} can't be laid over the update: {error}", dir.display()),
        }
    }
}

#[cfg(test)]
mod port_tests {
    use super::*;

    #[test]
    fn an_entry_goes_into_the_first_table_and_the_second_moves() {
        // two tables: 2 entries of 4 bytes, then one of 3
        let mut file = b"TBCR".to_vec();
        file.extend_from_slice(&0x20u32.to_le_bytes());
        file.extend_from_slice(&2u32.to_le_bytes());
        file.extend_from_slice(&0u32.to_le_bytes());
        file.extend_from_slice(&0x20u32.to_le_bytes());
        file.resize(0x20, 0);
        file.extend_from_slice(b"TBL1");
        file.extend_from_slice(&8u32.to_le_bytes());
        file.extend_from_slice(&0u32.to_le_bytes());
        file.extend_from_slice(&0x10u32.to_le_bytes());
        file.extend_from_slice(b"aaaabbbb");
        file.resize(0x40, 0);
        file.extend_from_slice(b"TBL1");
        file.extend_from_slice(&3u32.to_le_bytes());
        file.extend_from_slice(&0u32.to_le_bytes());
        file.extend_from_slice(&0x10u32.to_le_bytes());
        file.extend_from_slice(b"xyz");
        let made = tbb_with_entry(&file, b"cccc").unwrap();
        // the first table holds 12 bytes now, the second starts 16 bytes on
        assert_eq!(&made[0x24..0x28], &12u32.to_le_bytes());
        assert_eq!(&made[0x30..0x3C], b"aaaabbbbcccc");
        assert_eq!(&made[0x10..0x14], &0x20u32.to_le_bytes());
        assert_eq!(&made[0x40..0x44], b"TBL1");
        assert_eq!(&made[0x50..0x53], b"xyz");
    }

    #[test]
    fn a_field_is_cut_and_padded() {
        assert_eq!(field("Exit Game", 12), b"Exit Game\0\0\0".to_vec());
        assert_eq!(field("abcdef", 4), b"abc\0".to_vec());
    }
}
