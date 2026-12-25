//! The game's file formats this reads: Atlus's STEX textures, LZ11 compression, CTR fonts (BCFNT) and IPS patches.

use zakuro_gpu::texture::TextureFormat;

use crate::Texture;

fn u16_at(data: &[u8], offset: usize) -> Option<u16> {
    Some(u16::from_le_bytes(data.get(offset..offset + 2)?.try_into().ok()?))
}

fn u32_at(data: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_le_bytes(data.get(offset..offset + 4)?.try_into().ok()?))
}

/// LZ11, the compression .cmp files use: a 0x11 byte, the decompressed size, then flag bytes each saying which of the
/// next 8 items are copies (as tools/extract reads it)
pub fn lz11(data: &[u8]) -> Result<Vec<u8>, String> {
    let header = u32_at(data, 0).ok_or("too short")?;
    let (mut size, mut pos) = ((header >> 8) as usize, 4);
    if size == 0 {
        size = u32_at(data, 4).ok_or("too short")? as usize;
        pos = 8;
    }
    let mut out = Vec::with_capacity(size);
    let byte = |pos: &mut usize| -> Result<usize, String> {
        let b = *data.get(*pos).ok_or("ends early")?;
        *pos += 1;
        Ok(b as usize)
    };
    while out.len() < size {
        let flags = byte(&mut pos)?;
        for bit in (0..8).rev() {
            if out.len() >= size {
                break;
            }
            if flags & (1 << bit) == 0 {
                out.push(byte(&mut pos)? as u8);
                continue;
            }
            let b0 = byte(&mut pos)?;
            let (length, distance) = match b0 >> 4 {
                0 => {
                    let (b1, b2) = (byte(&mut pos)?, byte(&mut pos)?);
                    (((b0 & 0xF) << 4 | b1 >> 4) + 0x11, ((b1 & 0xF) << 8 | b2) + 1)
                }
                1 => {
                    let (b1, b2, b3) = (byte(&mut pos)?, byte(&mut pos)?, byte(&mut pos)?);
                    (((b0 & 0xF) << 12 | b1 << 4 | b2 >> 4) + 0x111, ((b2 & 0xF) << 8 | b3) + 1)
                }
                n => {
                    let b1 = byte(&mut pos)?;
                    (n + 1, ((b0 & 0xF) << 8 | b1) + 1)
                }
            };
            if distance > out.len() {
                return Err("copies from before the start".into());
            }
            for _ in 0..length {
                out.push(out[out.len() - distance]);
            }
        }
    }
    out.truncate(size);
    Ok(out)
}

/// Atlus's STEX texture: "STEX", 0, the GL target, width, height, GL type, GL format, data size, data offset, then
/// the texture in the PICA200's own tiled layout
pub fn stex(stex: &[u8]) -> Result<Texture, String> {
    if stex.get(0..4) != Some(b"STEX") {
        return Err("not an STEX texture".into());
    }
    let field = |i: usize| u32_at(stex, i * 4).ok_or("header too short");
    let (width, height, gl_type, gl_format, offset) = (field(3)?, field(4)?, field(5)?, field(6)?, field(8)?);
    let format = gl_texture_format(gl_type, gl_format).ok_or(format!("unknown format {gl_format:#X}/{gl_type:#X}"))?;
    if width == 0 || height == 0 || !width.is_multiple_of(8) || !height.is_multiple_of(8) {
        return Err(format!("odd size {width}x{height}"));
    }
    let needed = (width as u64 * height as u64 * format.bits_per_pixel() as u64 / 8) as usize;
    let data = stex.get(offset as usize..offset as usize + needed).ok_or("data past the end")?;
    Ok(Texture { width, height, format, data: data.to_vec() })
}

/// the PICA200 format for a GL type and format pair, as the CTR SDK's GL names them
fn gl_texture_format(gl_type: u32, gl_format: u32) -> Option<TextureFormat> {
    const UNSIGNED_BYTE: u32 = 0x1401;
    const SHORT_4444: u32 = 0x8033;
    const SHORT_5551: u32 = 0x8034;
    const SHORT_565: u32 = 0x8363;
    const BYTE_44: u32 = 0x6760;
    const BITS_4: u32 = 0x6761;
    Some(match (gl_format, gl_type) {
        (0x6752, UNSIGNED_BYTE) => TextureFormat::Rgba8,
        (0x6752, SHORT_5551) => TextureFormat::Rgba5551,
        (0x6752, SHORT_4444) => TextureFormat::Rgba4,
        (0x6754, UNSIGNED_BYTE) => TextureFormat::Rgb8,
        (0x6754, SHORT_565) => TextureFormat::Rgb565,
        (0x6756, UNSIGNED_BYTE) => TextureFormat::A8,
        (0x6756, BITS_4) => TextureFormat::A4,
        (0x6757, UNSIGNED_BYTE) => TextureFormat::L8,
        (0x6757, BITS_4) => TextureFormat::L4,
        (0x6758, UNSIGNED_BYTE) => TextureFormat::La8,
        (0x6758, BYTE_44) => TextureFormat::La4,
        (0x675A, _) => TextureFormat::Etc1,
        (0x675B, _) => TextureFormat::Etc1A4,
        _ => return None,
    })
}

/// a font's glyph sheet: the texture, its glyph cells' size (without the line between them) and how many there are
pub struct Sheet {
    pub texture: Texture,
    pub cell: (u32, u32),
    pub columns: u32,
    pub rows: u32,
}

/// the glyph sheets of a CTR font (CFNT), from its TGLP block: cell width and height, sheet size and count, the
/// sheets' format, columns and rows of cells, sheet width and height, and where the sheets start
pub fn font_sheets(font: &[u8]) -> Result<Vec<Sheet>, String> {
    if font.get(0..4) != Some(b"CFNT") {
        return Err("not a CTR font".into());
    }
    let at = font.windows(4).position(|w| w == b"TGLP").ok_or("no glyph sheets")?;
    let byte = |o: usize| font.get(at + o).copied().ok_or("TGLP cut short");
    let half = |o: usize| u16_at(font, at + o).ok_or("TGLP cut short");
    let word = |o: usize| u32_at(font, at + o).ok_or("TGLP cut short");
    let cell = (byte(0x08)? as u32, byte(0x09)? as u32);
    let sheet_size = word(0x0C)? as usize;
    let count = half(0x10)? as usize;
    let format = TextureFormat::from_raw((half(0x12)? & 0x7FFF) as u32);
    let (columns, rows) = (half(0x14)? as u32, half(0x16)? as u32);
    let (width, height) = (half(0x18)? as u32, half(0x1A)? as u32);
    let start = word(0x1C)? as usize;
    let needed = (width as usize * height as usize * format.bits_per_pixel() as usize / 8).min(sheet_size);
    (0..count)
        .map(|i| {
            let from = start + i * sheet_size;
            let data = font.get(from..from + needed).ok_or("sheet past the end")?.to_vec();
            Ok(Sheet { texture: Texture { width, height, format, data }, cell, columns, rows })
        })
        .collect()
}

/// an IPS patch's records, each its offset and the bytes it writes (runs of one byte spelled out)
pub fn ips_records(patch: &[u8]) -> Vec<(usize, Vec<u8>)> {
    let mut out = Vec::new();
    if !patch.starts_with(b"PATCH") {
        return out;
    }
    let mut at = 5;
    let number = |bytes: &[u8]| bytes.iter().fold(0usize, |v, &b| v << 8 | b as usize);
    while let Some(record) = patch.get(at..at + 3) {
        if record == b"EOF" {
            break;
        }
        let offset = number(record);
        let Some(size) = patch.get(at + 3..at + 5).map(number) else { break };
        at += 5;
        if size > 0 {
            let Some(data) = patch.get(at..at + size) else { break };
            out.push((offset, data.to_vec()));
            at += size;
        } else {
            let Some(run) = patch.get(at..at + 3) else { break };
            out.push((offset, vec![run[2]; number(&run[..2])]));
            at += 3;
        }
    }
    out
}
