//! [MIKADO] a native look for the camp menu's Burroughs App list, a
//! prototype: the game's own list task keeps running and deciding
//! everything, this only reads what it shows and draws it over the top
//! screen while the bottom screen hides. Input still goes to the game as
//! buttons. Off unless MIKADO_NATIVE_APPS is set.
//!
//! What is read (Shin Megami Tensei IV, USA v1.0, see docs/dev/HANDOFF.md):
//! - [0x0043DC88]: the open list's state, 0 while it is closed. +0x20 rows
//!   shown, +0x2C entries, +0x30 the cursor's row, +0x34 the first row shown,
//!   +0x64 the entry the cursor is on, from +0x74 each entry's app.
//! - [0x004938E0]: the game's app table (TBCR/TBL1), 64 bytes an app: its
//!   name, then at +0x20 its number and at +0x26 its cost.
//! - [0x00493900]: the app descriptions (TBCR/TBL1), 96 bytes each:
//!   the app's number, then its text.
//!
//! Not known yet: which apps are bought, the points left, the state of the
//! game's popups (Sort, buying), so a popup shows the game's own screen.

use zakuro_core::memory::Memory;

/// the list's state, at the address this static pointer holds.
const LIST: u32 = 0x0043_DC88;
/// the app table and the descriptions, the game's files as it loaded them.
const APPS: u32 = 0x0049_38E0;
const TEXTS: u32 = 0x0049_3900;
/// the routine drawing the list, and the one drawing a popup's window over
/// it (the Sort menu), as the HUD tells screens apart.
const LIST_DRAWN: u32 = 0x0033_171C;
const POPUP_DRAWN: u32 = 0x001A_2694;

#[derive(Debug, Clone, PartialEq)]
pub struct AppList {
    /// each entry's name and cost, in the list's order.
    pub entries: Vec<(String, u32)>,
    pub first: usize,
    pub cursor: usize,
    pub shown: usize,
    pub description: String,
}

/// whether the skin is asked for.
pub fn wanted() -> bool {
    static WANTED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *WANTED.get_or_init(|| std::env::var_os("MIKADO_NATIVE_APPS").is_some_and(|value| value != "0"))
}

fn word(memory: &mut Memory, address: u32) -> u32 {
    let mut bytes = [0u8; 4];
    memory.read_bytes(address, &mut bytes);
    u32::from_le_bytes(bytes)
}

/// a table file of the game's: its records' start, size and count.
fn table(memory: &mut Memory, pointer: u32, size: u32) -> Option<(u32, u32)> {
    let base = word(memory, pointer);
    let mut head = [0u8; 0x20];
    memory.read_bytes(base, &mut head);
    let at = |offset: usize| u32::from_le_bytes(head[offset..offset + 4].try_into().unwrap_or_default());
    (base != 0 && &head[0..4] == b"TBCR" && &head[0x10..0x14] == b"TBL1" && at(0x18) == size && at(0x14) / size <= 512).then(|| (base + 0x20, at(0x14) / size))
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes.split(|&byte| byte == 0).next().unwrap_or_default()).into_owned()
}

/// what the list shows now, if it is open and no popup is over it; the
/// sprites the game drew this frame tell the popups apart.
pub fn read(memory: &mut Memory, callers: &[u32]) -> Option<AppList> {
    if !callers.contains(&LIST_DRAWN) || callers.contains(&POPUP_DRAWN) {
        return None;
    }
    let block = word(memory, LIST);
    if block == 0 {
        return None;
    }
    let (shown, count) = (word(memory, block + 0x20) as usize, word(memory, block + 0x2C) as usize);
    let (first, cursor) = (word(memory, block + 0x34) as usize, word(memory, block + 0x64) as usize);
    if count == 0 || count > 0x100 || shown == 0 || shown > 0x20 || cursor >= count || first >= count {
        return None;
    }
    let (apps, app_count) = table(memory, APPS, 0x40)?;
    let mut table_apps = vec![0u8; app_count as usize * 0x40];
    memory.read_bytes(apps, &mut table_apps);
    let (texts, text_count) = table(memory, TEXTS, 0x60)?;
    let mut table_texts = vec![0u8; text_count as usize * 0x60];
    memory.read_bytes(texts, &mut table_texts);
    let number = |record: &[u8], offset: usize| u32::from(u16::from_le_bytes([record[offset], record[offset + 1]]));
    let mut entries = Vec::with_capacity(count);
    let mut description = String::new();
    for index in 0..count {
        let app = word(memory, block + 0x74 + 4 * index as u32);
        let record = table_apps.chunks_exact(0x40).find(|record| number(record, 0x20) == app)?;
        entries.push((text(&record[..0x20]), number(record, 0x26)));
        if index == cursor {
            description = table_texts.chunks_exact(0x60).find(|entry| number(entry, 0) == app).map(|entry| text(&entry[2..])).unwrap_or_default();
        }
    }
    Some(AppList { entries, first, cursor, shown, description })
}

/// the font drawn with, the system's (Windows' Segoe UI Semibold): none
/// leaves the game's list as it is.
fn font() -> Option<&'static ab_glyph::FontVec> {
    static FONT: std::sync::OnceLock<Option<ab_glyph::FontVec>> = std::sync::OnceLock::new();
    FONT.get_or_init(|| {
        let folder = std::path::PathBuf::from(std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into())).join("Fonts");
        ["seguisb.ttf", "segoeui.ttf", "arial.ttf"].iter().find_map(|name| std::fs::read(folder.join(name)).ok().and_then(|bytes| ab_glyph::FontVec::try_from_vec(bytes).ok()))
    })
    .as_ref()
}

/// the picture's size, the top screen's twice over.
pub const WIDTH: u32 = 800;
pub const HEIGHT: u32 = 480;

type Rgba = [u8; 4];
const ORANGE: Rgba = [240, 150, 20, 255];
const RED: Rgba = [214, 36, 30, 255];
const WHITE: Rgba = [240, 240, 240, 255];
const GREY: Rgba = [175, 175, 180, 255];
const BLACK: Rgba = [8, 8, 10, 255];

struct Canvas {
    pixels: Vec<u8>,
}

impl Canvas {
    fn blend(&mut self, x: i32, y: i32, colour: Rgba, cover: f32) {
        if x < 0 || y < 0 || x >= WIDTH as i32 || y >= HEIGHT as i32 {
            return;
        }
        let at = (y as usize * WIDTH as usize + x as usize) * 4;
        let alpha = cover.clamp(0.0, 1.0) * f32::from(colour[3]) / 255.0;
        for channel in 0..3 {
            let below = f32::from(self.pixels[at + channel]);
            self.pixels[at + channel] = (below + (f32::from(colour[channel]) - below) * alpha).round() as u8;
        }
        let below = f32::from(self.pixels[at + 3]) / 255.0;
        self.pixels[at + 3] = ((below + alpha * (1.0 - below)) * 255.0).round() as u8;
    }

    fn fill(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, colour: Rgba) {
        for y in y0..y1 {
            for x in x0..x1 {
                self.blend(x, y, colour, 1.0);
            }
        }
    }

    /// a line of text from (x, baseline), or ending at x when right; its width.
    fn text(&mut self, font: &ab_glyph::FontVec, size: f32, x: f32, baseline: f32, line: &str, colour: Rgba, right: bool) -> f32 {
        use ab_glyph::{Font, ScaleFont};
        let scaled = font.as_scaled(size);
        let mut glyphs = Vec::new();
        let mut caret = 0.0;
        let mut last = None;
        for character in line.chars() {
            let id = scaled.glyph_id(character);
            if let Some(last) = last {
                caret += scaled.kern(last, id);
            }
            glyphs.push(id.with_scale_and_position(size, ab_glyph::point(caret, 0.0)));
            caret += scaled.h_advance(id);
            last = Some(id);
        }
        let left = if right { x - caret } else { x };
        for glyph in glyphs {
            let mut glyph = glyph;
            glyph.position.x += left;
            glyph.position.y += baseline;
            if let Some(outline) = font.outline_glyph(glyph) {
                let bounds = outline.px_bounds();
                outline.draw(|gx, gy, cover| self.blend(bounds.min.x as i32 + gx as i32, bounds.min.y as i32 + gy as i32, colour, cover));
            }
        }
        caret
    }
}

/// the list drawn as a panel over the top screen, WIDTH by HEIGHT, clear
/// around it.
pub fn render(list: &AppList) -> Option<Vec<u8>> {
    let font = font()?;
    let mut canvas = Canvas { pixels: vec![0; (WIDTH * HEIGHT * 4) as usize] };
    let (left, right) = (110, 690);
    let row_height = 28;
    let rows_top = 92;
    let rows_bottom = rows_top + row_height * list.shown as i32;
    // the panel, the scene showing faintly through it
    canvas.fill(left, 40, right, rows_bottom + 84, [14, 14, 18, 215]);
    // the title bar, then the columns' heads on orange
    canvas.fill(left, 40, right, 76, BLACK);
    canvas.fill(left, 74, right, 76, RED);
    canvas.text(font, 26.0, (left + 16) as f32, 67.0, "Burroughs App", ORANGE, false);
    canvas.fill(left, 76, right, 92, ORANGE);
    canvas.text(font, 15.0, (left + 52) as f32, 89.0, "Name", BLACK, false);
    canvas.text(font, 15.0, (right - 20) as f32, 89.0, "Point Cost", BLACK, true);
    for (slot, index) in (list.first..list.entries.len()).take(list.shown).enumerate() {
        let (name, cost) = &list.entries[index];
        let y = rows_top + slot as i32 * row_height;
        let chosen = index == list.cursor;
        if chosen {
            canvas.fill(left + 6, y + 1, right - 20, y + row_height - 1, BLACK);
            canvas.fill(left + 6, y + row_height - 3, right - 20, y + row_height - 1, RED);
        } else if slot % 2 == 1 {
            canvas.fill(left + 6, y + 1, right - 20, y + row_height - 1, [255, 255, 255, 14]);
        }
        let baseline = (y + row_height - 7) as f32;
        canvas.text(font, if chosen { 22.0 } else { 20.0 }, (left + 24) as f32, baseline, name, if chosen { WHITE } else { GREY }, false);
        // the cost in red on a dark box, as the game shows it
        canvas.fill(right - 108, y + 4, right - 28, y + row_height - 4, [40, 40, 44, 255]);
        canvas.text(font, 20.0, (right - 36) as f32, baseline, &cost.to_string(), RED, true);
    }
    // where the shown rows are in the whole list
    if list.entries.len() > list.shown {
        let track = (rows_bottom - rows_top - 8) as f32;
        let span = track * list.shown as f32 / list.entries.len() as f32;
        let from = rows_top as f32 + 4.0 + track * list.first as f32 / list.entries.len() as f32;
        canvas.fill(right - 13, rows_top + 4, right - 9, rows_bottom - 4, [60, 60, 66, 255]);
        canvas.fill(right - 14, from as i32, right - 8, (from + span) as i32, WHITE);
    }
    // the description, a line each
    canvas.fill(left, rows_bottom + 8, right, rows_bottom + 10, ORANGE);
    for (line, text) in list.description.lines().take(2).enumerate() {
        canvas.text(font, 22.0, (left + 24) as f32, (rows_bottom + 38 + 28 * line as i32) as f32, text, WHITE, false);
    }
    Some(canvas.pixels)
}
