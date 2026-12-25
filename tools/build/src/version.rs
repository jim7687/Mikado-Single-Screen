//! [MIKADO] T010: which version of the game's code is recompiled.
//!
//! Shin Megami Tensei IV (USA) had one update, v1.2.0 (title version 1056,
//! update title 0004000E000E5C00), and it replaces the whole `.code`: every
//! function from about 0x18C000 on moves by up to a few hundred bytes. The
//! game's data, BSS and heap keep their places (same sizes in the exheader,
//! the same literal pool references), so only code addresses change.
//!
//! The overrides and patches were written against v1.0.0. Each code address
//! they use is listed in ADDRESSES with where it went in v1.2.0, found by
//! `tools/relocate.py` (a unique match of the function's instructions with
//! branch and PC-relative offsets masked out) and checked to hold the same
//! opcode. A version of the code the table doesn't know is refused, loudly
//! (Constitution art. VI).

use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// the update's title id: the game's, with the update's category
pub const UPDATE_TITLE_ID: u64 = 0x0004_000E_000E_5C00;
/// the DLC's title id
pub const DLC_TITLE_ID: u64 = 0x0004_008C_000E_5C00;
/// the update's title version, v1.2.0, the only one Atlus released
pub const UPDATE_VERSION: u16 = 1056;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameVersion {
    /// the cartridge's code, v1.0.0
    V100,
    /// the update's code, v1.2.0
    V120,
}

impl GameVersion {
    pub fn name(self) -> &'static str {
        match self {
            GameVersion::V100 => "v1.0.0",
            GameVersion::V120 => "v1.2.0",
        }
    }

    pub fn parse(text: &str) -> Option<GameVersion> {
        match text.trim() {
            "v1.0.0" => Some(GameVersion::V100),
            "v1.2.0" => Some(GameVersion::V120),
            _ => None,
        }
    }

    /// where a v1.0.0 code address is in this version, None when the table
    /// doesn't have it
    pub fn map(self, v100: u32) -> Option<u32> {
        match self {
            GameVersion::V100 => Some(v100),
            GameVersion::V120 => ADDRESSES.iter().find(|a| a.v100 == v100).map(|a| a.v120),
        }
    }
}

pub struct Address {
    pub what: &'static str,
    pub v100: u32,
    pub v120: u32,
}

/// every code address the overrides, patches and Rust hooks name, in v1.0.0
/// and in v1.2.0. Keep in step with games/smt4/addresses.tsv.
pub const ADDRESSES: [Address; 22] = [
    Address { what: "hero EXP add in battle results (patch)", v100: 0x0018_CF84, v120: 0x0018_D084 },
    Address { what: "demon EXP gain load in battle results (patch)", v100: 0x0018_D190, v120: 0x0018_D290 },
    Address { what: "demon EXP add, after the load", v100: 0x0018_D194, v120: 0x0018_D294 },
    Address { what: "demon EXP re-read that undoes the add", v100: 0x0018_D230, v120: 0x0018_D330 },
    Address { what: "App Points gain (override)", v100: 0x0026_E8A0, v120: 0x0026_E630 },
    Address { what: "Macca gain, NOP before the entry (override)", v100: 0x0029_5EA8, v120: 0x0029_5C04 },
    Address { what: "Macca gain entry (override)", v100: 0x0029_5EAC, v120: 0x0029_5C08 },
    Address { what: "Macca earned counter", v100: 0x0029_C0FC, v120: 0x0029_BE5C },
    Address { what: "perspective matrix builder (patch)", v100: 0x002B_761C, v120: 0x002B_72DC },
    Address { what: "camera SetPerspective (patch)", v100: 0x002C_1FFC, v120: 0x002C_1E30 },
    Address { what: "talk debug setting read, script native 0x0259 (patch)", v100: 0x002F_1298, v120: 0x002F_12E4 },
    Address { what: "title menu: items drawn, loop compare (exit game patch)", v100: 0x002C_AAF0, v120: 0x002C_AB64 },
    Address { what: "title menu: item y load (exit game patch)", v100: 0x002C_A9D8, v120: 0x002C_AA4C },
    Address { what: "title menu: item y load (exit game patch)", v100: 0x002C_AA2C, v120: 0x002C_AAA0 },
    Address { what: "title menu: item y load (exit game patch)", v100: 0x002C_AA6C, v120: 0x002C_AAE0 },
    Address { what: "title menu: item y load (exit game patch)", v100: 0x002C_AAA8, v120: 0x002C_AB1C },
    Address { what: "title menu: item x load (exit game patch)", v100: 0x002C_AA44, v120: 0x002C_AAB8 },
    Address { what: "title menu: item x load (exit game patch)", v100: 0x002C_AA88, v120: 0x002C_AAFC },
    Address { what: "title menu: cursor wrap (exit game patch)", v100: 0x001E_9DBC, v120: 0x001E_9EB0 },
    Address { what: "title menu: A on an item, cmp r0, #3 (exit game patch)", v100: 0x001E_A1E8, v120: 0x001E_A2DC },
    Address { what: "camp menu: sprite lookup's return, past its actions (exit game patch)", v100: 0x002C_CB80, v120: 0x002C_CC30 },
    Address { what: "camp menu: command chosen (exit game patch)", v100: 0x0033_2A1C, v120: 0x0033_27E8 },
];

/// the text with each 0x-prefixed 8-digit code address from the table
/// replaced by its place in version, keeping its case and any `u` suffix.
/// Addresses the table doesn't have are left alone: data addresses, which
/// don't move.
pub fn rewrite(text: &str, version: GameVersion) -> String {
    if version == GameVersion::V100 {
        return text.to_owned();
    }
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < bytes.len() {
        let is_hex = |b: &u8| b.is_ascii_hexdigit();
        let starts = bytes[i] == b'0'
            && bytes.get(i + 1).is_some_and(|b| *b == b'x' || *b == b'X')
            && bytes.get(i + 2..i + 10).is_some_and(|d| d.iter().all(is_hex))
            && !bytes.get(i + 10).is_some_and(is_hex)
            && (i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_'));
        if starts {
            let digits = &text[i + 2..i + 10];
            let value = u32::from_str_radix(digits, 16).unwrap();
            if let Some(moved) = version.map(value).filter(|_| ADDRESSES.iter().any(|a| a.v100 == value)) {
                let upper = digits.chars().any(|c| c.is_ascii_uppercase());
                out.push_str(&text[i..i + 2]);
                out.push_str(&if upper { format!("{moved:08X}") } else { format!("{moved:08x}") });
                i += 10;
                continue;
            }
        }
        let ch = text[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// a patch anchor, "/* 0018CF84 E0817000 */", for version
pub fn anchor(anchor: &str, version: GameVersion) -> Result<String, String> {
    let digits = anchor.get(3..11).ok_or_else(|| format!("{anchor:?} is not an instruction comment"))?;
    let address = u32::from_str_radix(digits, 16).map_err(|_| format!("{anchor:?} is not an instruction comment"))?;
    let moved = version.map(address).ok_or_else(|| {
        format!("{anchor:?}: 0x{address:08X} isn't in tools/build/src/version.rs ADDRESSES for {}", version.name())
    })?;
    Ok(format!("{}{moved:08X}{}", &anchor[..3], &anchor[11..]))
}

/// what a .cia holds, read from its title metadata
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CiaInfo {
    pub title_id: u64,
    pub version: u16,
    pub contents: u16,
}

fn align64(x: u64) -> u64 {
    x.div_ceil(64) * 64
}

/// the title id, version and content count of a .cia, None when it isn't one
pub fn cia_info(file: &mut (impl Read + Seek)) -> Option<CiaInfo> {
    let mut header = [0u8; 0x20];
    file.seek(SeekFrom::Start(0)).ok()?;
    file.read_exact(&mut header).ok()?;
    let u32_at = |b: &[u8], at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap()) as u64;
    let (header_size, cert_size, ticket_size, tmd_size) =
        (u32_at(&header, 0), u32_at(&header, 8), u32_at(&header, 12), u32_at(&header, 16));
    if header_size != 0x2020 || tmd_size < 0x200 {
        return None;
    }
    let tmd_at = align64(header_size) + align64(cert_size) + align64(ticket_size);
    let mut tmd = vec![0u8; tmd_size.min(0x1000) as usize];
    file.seek(SeekFrom::Start(tmd_at)).ok()?;
    file.read_exact(&mut tmd).ok()?;
    let signature = u32::from_be_bytes(tmd[..4].try_into().unwrap());
    let skip = match signature {
        0x10003 => 0x240,
        0x10004 => 0x140,
        0x10005 => 0x80,
        _ => return None,
    };
    let body = tmd.get(skip..skip + 0xA0)?;
    Some(CiaInfo {
        title_id: u64::from_be_bytes(body[0x4C..0x54].try_into().unwrap()),
        version: u16::from_be_bytes(body[0x9C..0x9E].try_into().unwrap()),
        contents: u16::from_be_bytes(body[0x9E..0xA0].try_into().unwrap()),
    })
}

/// [MIKADO] T010: writes a .cia's first content, its executable partition
/// (an NCCH, a .cxi), to out. 3dsrecomp refuses an update's .cia but reads
/// its partition as a .cxi; nothing in it is changed.
pub fn extract_executable(cia: &Path, out: &Path) -> Result<(), String> {
    let mut file = std::fs::File::open(cia).map_err(|e| format!("could not open {}: {e}", cia.display()))?;
    let mut header = [0u8; 0x20];
    file.read_exact(&mut header).map_err(|e| e.to_string())?;
    let u32_at = |b: &[u8], at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap()) as u64;
    let tmd_at = align64(u32_at(&header, 0)) + align64(u32_at(&header, 8)) + align64(u32_at(&header, 12));
    let tmd_size = u32_at(&header, 16);
    let mut tmd = vec![0u8; tmd_size as usize];
    file.seek(SeekFrom::Start(tmd_at)).map_err(|e| e.to_string())?;
    file.read_exact(&mut tmd).map_err(|e| e.to_string())?;
    let skip = match u32::from_be_bytes(tmd[..4].try_into().unwrap()) & 0xFFFF {
        0x0000 | 0x0003 => 0x240,
        0x0001 | 0x0004 => 0x140,
        0x0002 | 0x0005 => 0x80,
        _ => return Err(format!("{}: unknown TMD signature", cia.display())),
    };
    // the first content record, after the header and the 64 info records
    let record = skip + 0xC4 + 64 * 36;
    let size = u64::from_be_bytes(tmd.get(record + 8..record + 16).ok_or("TMD too short")?.try_into().unwrap());
    let contents = align64(tmd_at + tmd_size);
    file.seek(SeekFrom::Start(contents)).map_err(|e| e.to_string())?;
    let mut partition = vec![0u8; size as usize];
    file.read_exact(&mut partition).map_err(|e| format!("{}: {e}", cia.display()))?;
    if partition.get(0x100..0x104) != Some(b"NCCH") {
        return Err(format!("{}: its first content is not a decrypted NCCH", cia.display()));
    }
    let same = std::fs::read(out).is_ok_and(|old| old == partition);
    if !same {
        std::fs::write(out, &partition).map_err(|e| format!("could not write {}: {e}", out.display()))?;
    }
    Ok(())
}

/// the .cia files next to the ROM, with what each holds
pub fn cias_next_to(rom: &Path) -> Vec<(PathBuf, CiaInfo)> {
    let Some(dir) = rom.parent() else { return Vec::new() };
    let dir = if dir.as_os_str().is_empty() { Path::new(".") } else { dir };
    let mut found: Vec<(PathBuf, CiaInfo)> = crate::sorted_files(dir, |name| name.to_lowercase().ends_with(".cia"))
        .into_iter()
        .filter_map(|path| {
            let mut file = std::fs::File::open(&path).ok()?;
            Some((path.clone(), cia_info(&mut file)?))
        })
        .collect();
    found.sort_by_key(|(_, info)| std::cmp::Reverse(info.version));
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rewrites_only_known_code_addresses() {
        let source = "RECOMP_OVERRIDE(0x00295EAC) {\n    CALL(RECOMP_ORIGINAL(0x00295EAC));\n}\n\
                      #define SAVE 0x08291C8Cu\nboost(.., 0x0018cf84u); x0x0018CF84 0x0018CF845";
        let out = rewrite(source, GameVersion::V120);
        assert!(out.contains("RECOMP_OVERRIDE(0x00295C08)"));
        assert!(out.contains("RECOMP_ORIGINAL(0x00295C08)"));
        assert!(out.contains("0x08291C8Cu"), "data addresses stay");
        assert!(out.contains("0x0018d084u"), "lower case kept");
        assert!(out.contains("x0x0018CF84"), "inside an identifier stays");
        assert!(out.contains("0x0018CF845"), "a longer number stays");
        assert_eq!(rewrite(source, GameVersion::V100), source);
    }

    #[test]
    fn maps_patch_anchors() {
        assert_eq!(anchor("/* 0018CF84 E0817000 */", GameVersion::V120).unwrap(), "/* 0018D084 E0817000 */");
        assert_eq!(anchor("/* 0018CF84 E0817000 */", GameVersion::V100).unwrap(), "/* 0018CF84 E0817000 */");
        assert!(anchor("/* 00100000 E0817000 */", GameVersion::V120).is_err());
    }

    #[test]
    fn every_address_moves_forward_or_back_a_little() {
        for a in &ADDRESSES {
            assert!(a.v100.abs_diff(a.v120) < 0x1000, "{}", a.what);
            assert_eq!(a.v100 % 4, 0);
            assert_eq!(a.v120 % 4, 0);
        }
    }

    #[test]
    fn reads_a_cia_title() {
        let mut cia = vec![0u8; 0x4000];
        cia[0..4].copy_from_slice(&0x2020u32.to_le_bytes());
        cia[8..12].copy_from_slice(&0xA00u32.to_le_bytes());
        cia[12..16].copy_from_slice(&0x350u32.to_le_bytes());
        cia[16..20].copy_from_slice(&0xB34u32.to_le_bytes());
        let tmd = 0x2040 + 0xA00 + 0x380;
        cia[tmd..tmd + 4].copy_from_slice(&0x10004u32.to_be_bytes());
        let body = tmd + 0x140;
        cia[body + 0x4C..body + 0x54].copy_from_slice(&UPDATE_TITLE_ID.to_be_bytes());
        cia[body + 0x9C..body + 0x9E].copy_from_slice(&UPDATE_VERSION.to_be_bytes());
        cia[body + 0x9E..body + 0xA0].copy_from_slice(&1u16.to_be_bytes());
        let info = cia_info(&mut std::io::Cursor::new(cia)).unwrap();
        assert_eq!(info, CiaInfo { title_id: UPDATE_TITLE_ID, version: UPDATE_VERSION, contents: 1 });
    }
}
