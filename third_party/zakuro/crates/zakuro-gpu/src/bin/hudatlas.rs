//! [MIKADO] HUD: hudatlas, the single-screen layout checked without playing.
//!
//! It reads the screens the game kept (config\hud_harvest, one folder per
//! screen signature, see zakuro harvest.rs) and F12's reports
//! (config\hud_captures: report-* folders and the older loose bottom-*.png
//! pictures), sorts each again by the current config\hud_modes.txt from what
//! it recorded the game running, and lays it out by the current
//! config\hud_layouts.txt the way the presenter does: the same plan
//! (zakuro_gpu::hud::config), the same places (layout_with, pieces_placed,
//! fitted) and float.frag's look done on the CPU (bounds, the layers, dense
//! panels, the shadow, the plate, fully faded in) over the top screen. It
//! writes a PNG per picture, contact sheets of them and index.txt.
//!
//! What it can't know: the pictures kept are the bottom screen as shown,
//! its backdrop drawn and no alpha, while the pieces float from a picture
//! of what is drawn over the backdrop. A picture with alpha, or under.png
//! and over.png beside it (what is drawn under and over the split), is used
//! as it is. Otherwise the backdrop is guessed away (--backdrop key, the
//! default): a picture mostly black (drawn over black) loses its black, and
//! the cloudy grey one its clouds: what is darker than the clouds round it
//! becomes a dark see-through panel, what is brighter or coloured stays.
//! --backdrop opaque draws the pieces as they are. Old loose captures
//! recorded nothing of what ran, so the kind in their name is kept, and none
//! has the top screen, so a plain one stands in.
//!
//! cargo run --release -p zakuro-gpu --bin hudatlas -- [--out <folder>]
//!   [--root <Mikado folder>] [--size 1280x720] [--backdrop key|opaque]
//!   [--top-shape console|16:9|21:9] [--only <text>]

use std::path::{Path, PathBuf};

use zakuro_gpu::hud::config::{self, HudLayouts, HudModes, HudPlan};
use zakuro_gpu::hud::Shows;
use zakuro_gpu::{layout_with, pieces_placed, PieceSource, ScreenLayout, ScreenOrientation, SmallPlace, Viewport};
use zakuro_gpu::FLOAT_PAD;

fn main() {
    if let Err(error) = run() {
        eprintln!("hudatlas: {error}");
        std::process::exit(1);
    }
}

/// what the command line asked for.
struct Options {
    root: PathBuf,
    out: PathBuf,
    size: (u32, u32),
    opaque: bool,
    top_shape: Option<f32>,
    only: Option<String>,
}

fn options() -> Result<Options, String> {
    let mut args = std::env::args().skip(1);
    let (mut root, mut out, mut size, mut opaque, mut top_shape, mut only) = (None, None, (1280, 720), false, None, None);
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or(format!("{arg} needs a value"));
        match arg.as_str() {
            "--root" => root = Some(PathBuf::from(value()?)),
            "--out" => out = Some(PathBuf::from(value()?)),
            "--size" => {
                let text = value()?;
                let (w, h) = text.split_once('x').ok_or("--size is WIDTHxHEIGHT")?;
                size = (w.parse().map_err(|_| "--size is WIDTHxHEIGHT")?, h.parse().map_err(|_| "--size is WIDTHxHEIGHT")?);
                if size.0 < 64 || size.1 < 64 || size.0 > 8192 || size.1 > 8192 {
                    return Err("--size is 64 to 8192 each way".into());
                }
            }
            "--backdrop" => {
                opaque = match value()?.as_str() {
                    "key" => false,
                    "opaque" => true,
                    other => return Err(format!("--backdrop is key or opaque, not {other}")),
                }
            }
            "--top-shape" => top_shape = Some(top_width(&value()?).ok_or("--top-shape is console, 16:9 or 21:9")?),
            "--only" => only = Some(value()?),
            "-h" | "--help" => {
                println!("hudatlas [--out <folder>] [--root <Mikado folder>] [--size 1280x720] [--backdrop key|opaque] [--top-shape console|16:9|21:9] [--only <text>]");
                std::process::exit(0);
            }
            other => return Err(format!("unknown argument {other}")),
        }
    }
    let root = match root {
        Some(root) => root,
        None => find_root().ok_or("no Mikado folder (with config\\hud_layouts.txt) here or above; give --root")?,
    };
    let out = out.unwrap_or_else(|| root.join("cache").join("hud_atlas"));
    Ok(Options { root, out, size, opaque, top_shape, only })
}

/// the Mikado folder: MIKADO_ROOT, or the first folder up from here with
/// config\hud_layouts.txt in it.
fn find_root() -> Option<PathBuf> {
    if let Some(root) = std::env::var_os("MIKADO_ROOT").map(PathBuf::from).filter(|root| root.join("config").is_dir()) {
        return Some(root);
    }
    let here = std::env::current_dir().ok()?;
    here.ancestors().find(|dir| dir.join("config").join("hud_layouts.txt").is_file()).map(Path::to_path_buf)
}

/// the top screen's width for a shape's name, as settings.toml or the
/// command line write it.
fn top_width(name: &str) -> Option<f32> {
    match name.trim().trim_matches('"') {
        "console" => Some(400.0),
        "wide16x9" | "16:9" => Some(240.0 * 16.0 / 9.0),
        "wide21x9" | "21:9" => Some(560.0),
        _ => None,
    }
}

/// the settings the HUD lays screens out by, from config\settings.toml (only
/// read), the defaults where it says nothing.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Settings {
    top_w: f32,
    map: [f32; 4],
    panel: f32,
    small: f32,
    place: SmallPlace,
    integer: bool,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings { top_w: 400.0, map: [80.0, 39.0, 160.0, 160.0], panel: 0.45, small: 0.4, place: SmallPlace::BottomRight, integer: false }
    }
}

impl Settings {
    fn parse(text: &str) -> Settings {
        let mut settings = Settings::default();
        for line in text.lines() {
            let Some((key, value)) = line.split('#').next().unwrap_or("").split_once('=') else { continue };
            let value = value.trim();
            let number = || value.parse::<f32>().ok();
            match key.trim() {
                "top_shape" => settings.top_w = top_width(value).unwrap_or(settings.top_w),
                "hud_map" => {
                    let numbers: Vec<f32> = value.trim_matches(['[', ']']).split(',').filter_map(|word| word.trim().parse().ok()).collect();
                    if let [x, y, width, height] = numbers[..] {
                        settings.map = [x, y, width, height];
                    }
                }
                "hud_panel_size" => settings.panel = number().map_or(settings.panel, |percent| percent.clamp(25.0, 100.0) / 100.0),
                "small_screen_size" => settings.small = number().map_or(settings.small, |percent| percent.clamp(15.0, 100.0) / 100.0),
                "integer_scale" => settings.integer = value == "true",
                "small_screen_place" => {
                    settings.place = match value.trim_matches('"') {
                        "top_left" => SmallPlace::TopLeft,
                        "top_right" => SmallPlace::TopRight,
                        "middle_right" => SmallPlace::MiddleRight,
                        "bottom_left" => SmallPlace::BottomLeft,
                        _ => SmallPlace::BottomRight,
                    }
                }
                _ => {}
            }
        }
        settings
    }
}

/// what ran when a picture was kept: draw callbacks, sprite sheets and the
/// places drawing sprites.
#[derive(Debug, Clone, Default, PartialEq)]
struct Signals {
    tasks: Vec<u32>,
    groups: Vec<u32>,
    callers: Vec<u32>,
}

/// a picture of the bottom screen to lay out.
#[derive(Debug, Clone, Default)]
struct Snapshot {
    /// what it is called in the atlas.
    name: String,
    /// where it came from, under the Mikado folder.
    source: String,
    bottom: PathBuf,
    top: Option<PathBuf>,
    /// what is drawn under and over the split, with alpha, when kept.
    under: Option<PathBuf>,
    over: Option<PathBuf>,
    /// the kind it showed when it was kept.
    recorded: Option<Shows>,
    signals: Option<Signals>,
    /// how many textures the bottom screen was drawn from.
    textures: Option<usize>,
}

/// a meta.txt's `key=value` lines, the first of each key.
fn meta(text: &str) -> std::collections::HashMap<String, String> {
    let mut found = std::collections::HashMap::new();
    for line in text.lines() {
        if let Some((key, value)) = line.split_once('=') {
            if !key.is_empty() && !key.contains(char::is_whitespace) {
                found.entry(key.to_owned()).or_insert_with(|| value.trim().to_owned());
            }
        }
    }
    found
}

/// what a meta.txt says ran, the kind it showed and how many textures.
fn from_meta(text: &str, snapshot: &mut Snapshot) {
    let found = meta(text);
    let list = |key: &str| found.get(key).map(|value| config::parse_list(value));
    // [MIKADO] HUD: a harvested one's tasks, groups and callers are what ran
    // within its window of pictures, its last_ ones what ran in the picture
    // kept, which is what the game sorts a frame by; a report's are the last
    // frame's already
    let signals = |prefix: &str| match (list(&format!("{prefix}tasks")), list(&format!("{prefix}groups")), list(&format!("{prefix}callers"))) {
        (Some(tasks), Some(groups), Some(callers)) => Some(Signals { tasks, groups, callers }),
        _ => None,
    };
    if let Some(found) = signals("last_").or_else(|| signals("")) {
        snapshot.signals = Some(found);
    }
    // a report's kind is what showed, `-` before anything did, then what it
    // sorted to; a harvested one's what it sorted to
    snapshot.recorded = ["kind", "sorted"].iter().find_map(|key| found.get(*key).and_then(|name| Shows::from_name(name)));
    snapshot.textures = found.get("textures").map(|value| value.split(',').filter(|word| !word.trim().is_empty()).count());
}

/// an old loose capture's name: bottom-<stamp>-<kind>[-<n>tex].png.
fn loose_capture(file: &str) -> Option<(u64, Shows, Option<usize>)> {
    let stem = file.strip_prefix("bottom-")?.strip_suffix(".png")?;
    let mut words = stem.split('-');
    let stamp = words.next()?.parse().ok()?;
    let kind = Shows::from_name(words.next()?)?;
    let textures = words.next().and_then(|word| word.strip_suffix("tex")).and_then(|count| count.parse().ok());
    Some((stamp, kind, textures))
}

fn existing(path: PathBuf) -> Option<PathBuf> {
    path.is_file().then_some(path)
}

fn sorted_entries(dir: &Path) -> Vec<PathBuf> {
    let mut entries: Vec<PathBuf> = std::fs::read_dir(dir).map(|entries| entries.filter_map(|entry| entry.ok().map(|entry| entry.path())).collect()).unwrap_or_default();
    entries.sort();
    entries
}

/// every kept picture under the Mikado folder: harvested ones, then F12's
/// report folders, then its old loose captures.
fn snapshots(root: &Path) -> Vec<Snapshot> {
    let relative = |path: &Path| path.strip_prefix(root).unwrap_or(path).display().to_string();
    let mut found = Vec::new();
    for dir in sorted_entries(&root.join("config").join("hud_harvest")).into_iter().filter(|dir| dir.is_dir()) {
        let signature = dir.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        for number in 1..=9u32 {
            let file = |name: &str, extension: &str| if number == 1 { dir.join(format!("{name}.{extension}")) } else { dir.join(format!("{name}-{number}.{extension}")) };
            let (Ok(text), Some(bottom)) = (std::fs::read_to_string(file("meta", "txt")), existing(file("bottom", "png"))) else { continue };
            let mut snapshot = Snapshot {
                name: if number == 1 { format!("harvest-{signature}") } else { format!("harvest-{signature}-{number}") },
                source: relative(&bottom),
                top: existing(file("top", "png")),
                under: existing(file("under", "png")),
                over: existing(file("over", "png")),
                bottom,
                ..Snapshot::default()
            };
            from_meta(&text, &mut snapshot);
            found.push(snapshot);
        }
    }
    let captures = root.join("config").join("hud_captures");
    let entries = sorted_entries(&captures);
    for dir in entries.iter().filter(|dir| dir.is_dir() && dir.file_name().is_some_and(|name| name.to_string_lossy().starts_with("report-"))) {
        let Some(bottom) = existing(dir.join("bottom.png")) else { continue };
        let mut snapshot = Snapshot {
            name: dir.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default(),
            source: relative(&bottom),
            top: existing(dir.join("top.png")),
            under: existing(dir.join("under.png")),
            over: existing(dir.join("over.png")),
            bottom,
            ..Snapshot::default()
        };
        if let Ok(text) = std::fs::read_to_string(dir.join("meta.txt")) {
            from_meta(&text, &mut snapshot);
        }
        found.push(snapshot);
    }
    for file in entries.iter().filter(|file| file.is_file()) {
        let name = file.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        let Some((stamp, kind, textures)) = loose_capture(&name) else { continue };
        found.push(Snapshot {
            name: format!("capture-{stamp}-{}", kind.name()),
            source: relative(file),
            bottom: file.clone(),
            recorded: Some(kind),
            textures,
            ..Snapshot::default()
        });
    }
    found
}

/// an RGBA picture, 8 bits a channel, rows from the top.
#[derive(Clone)]
struct Picture {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

impl Picture {
    fn new(width: u32, height: u32) -> Picture {
        Picture { width, height, pixels: vec![0; (width * height * 4) as usize] }
    }

    fn read(path: &Path) -> Result<Picture, String> {
        let file = std::fs::File::open(path).map_err(|error| format!("{}: {error}", path.display()))?;
        let mut decoder = png::Decoder::new_with_limits(std::io::BufReader::new(file), png::Limits { bytes: 1 << 30 });
        decoder.set_transformations(png::Transformations::normalize_to_color8());
        let mut reader = decoder.read_info().map_err(|error| format!("{}: {error}", path.display()))?;
        let mut buffer = vec![0; reader.output_buffer_size().ok_or("too big")?];
        let info = reader.next_frame(&mut buffer).map_err(|error| format!("{}: {error}", path.display()))?;
        let channels = match info.color_type {
            png::ColorType::Grayscale => 1,
            png::ColorType::GrayscaleAlpha => 2,
            png::ColorType::Rgb => 3,
            png::ColorType::Rgba => 4,
            png::ColorType::Indexed => return Err(format!("{}: its palette was not expanded", path.display())),
        };
        let mut picture = Picture::new(info.width, info.height);
        let (w, h) = (info.width as usize, info.height as usize);
        for row in 0..h {
            let line = &buffer[row * info.line_size..][..w * channels];
            for x in 0..w {
                let p = &line[x * channels..][..channels];
                let rgba = match channels {
                    4 => [p[0], p[1], p[2], p[3]],
                    3 => [p[0], p[1], p[2], 255],
                    2 => [p[0], p[0], p[0], p[1]],
                    _ => [p[0], p[0], p[0], 255],
                };
                picture.pixels[(row * w + x) * 4..][..4].copy_from_slice(&rgba);
            }
        }
        Ok(picture)
    }

    fn write(&self, path: &Path) -> Result<(), String> {
        let file = std::fs::File::create(path).map_err(|error| format!("{}: {error}", path.display()))?;
        let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), self.width, self.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.write_header().and_then(|mut writer| writer.write_image_data(&self.pixels)).map_err(|error| format!("{}: {error}", path.display()))
    }

    fn texel(&self, x: i64, y: i64) -> [f32; 4] {
        let x = x.clamp(0, self.width as i64 - 1) as usize;
        let y = y.clamp(0, self.height as i64 - 1) as usize;
        let p = &self.pixels[(y * self.width as usize + x) * 4..][..4];
        [p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0, p[3] as f32 / 255.0]
    }

    /// a bilinear sample at p, 0 to 1 across the picture, its edges
    /// clamped, as the presenter's linear sampler does.
    fn sample(&self, p: [f32; 2]) -> [f32; 4] {
        let x = p[0] * self.width as f32 - 0.5;
        let y = p[1] * self.height as f32 - 0.5;
        let (x0, y0) = (x.floor(), y.floor());
        let (fx, fy) = (x - x0, y - y0);
        let (x0, y0) = (x0 as i64, y0 as i64);
        let (a, b, c, d) = (self.texel(x0, y0), self.texel(x0 + 1, y0), self.texel(x0, y0 + 1), self.texel(x0 + 1, y0 + 1));
        std::array::from_fn(|i| (a[i] * (1.0 - fx) + b[i] * fx) * (1.0 - fy) + (c[i] * (1.0 - fx) + d[i] * fx) * fy)
    }

    fn opaque(&self) -> bool {
        self.pixels.chunks_exact(4).all(|p| p[3] == 255)
    }
}

/// how many samples, how far apart, a window pixel covering reach of the
/// picture takes, as float.frag's covering does: one where the picture is
/// drawn as big or bigger, else up to 4 by 4 a pixel and a half apart.
fn taps(reach: [f32; 2], size: [f32; 2]) -> [u32; 2] {
    std::array::from_fn(|i| (reach[i] * size[i] / 1.5).ceil().clamp(1.0, 4.0) as u32)
}

fn covering(reach: [f32; 2], size: [f32; 2], p: [f32; 2], at: impl Fn([f32; 2]) -> [f32; 4]) -> [f32; 4] {
    let [nx, ny] = taps(reach, size);
    if nx * ny == 1 {
        return at(p);
    }
    let apart = [reach[0] / nx as f32, reach[1] / ny as f32];
    let mut sum = [0.0; 4];
    for y in 0..ny {
        for x in 0..nx {
            let q = [p[0] + (x as f32 + 0.5 - nx as f32 * 0.5) * apart[0], p[1] + (y as f32 + 0.5 - ny as f32 * 0.5) * apart[1]];
            let value = at(q);
            for i in 0..4 {
                sum[i] += value[i];
            }
        }
    }
    sum.map(|value| value / (nx * ny) as f32)
}

/// the window being drawn, RGB 0 to 1.
struct Canvas {
    width: u32,
    height: u32,
    pixels: Vec<[f32; 3]>,
}

impl Canvas {
    fn new(width: u32, height: u32) -> Canvas {
        Canvas { width, height, pixels: vec![[0.0; 3]; (width * height) as usize] }
    }

    /// the window's pixels whose centres fall in a place.
    fn covered(&self, place: Viewport) -> (std::ops::Range<u32>, std::ops::Range<u32>) {
        let span = |from: f32, size: f32, most: u32| ((from - 0.5).ceil().max(0.0) as u32).min(most)..((from + size - 0.5).ceil().max(0.0) as u32).min(most);
        (span(place.x, place.width, self.width), span(place.y, place.height, self.height))
    }

    /// premultiplied colour over what is there, as the presenter blends.
    fn blend(&mut self, x: u32, y: u32, colour: [f32; 4]) {
        let pixel = &mut self.pixels[(y * self.width + x) as usize];
        for i in 0..3 {
            pixel[i] = colour[i] + pixel[i] * (1.0 - colour[3]);
        }
    }

    /// a part of a picture (fractions of it: left, top, width, height)
    /// drawn into a place, opaque, as present.frag's smooth filter does.
    fn draw(&mut self, place: Viewport, picture: &Picture, part: [f32; 4]) {
        let size = [picture.width as f32, picture.height as f32];
        let reach = [part[2] / place.width.max(1.0), part[3] / place.height.max(1.0)];
        let (xs, ys) = self.covered(place);
        for y in ys {
            for x in xs.clone() {
                let uv = [(x as f32 + 0.5 - place.x) / place.width, (y as f32 + 0.5 - place.y) / place.height];
                let p = [part[0] + uv[0] * part[2], part[1] + uv[1] * part[3]];
                let colour = covering(reach, size, p, |q| picture.sample(q));
                self.blend(x, y, [colour[0], colour[1], colour[2], 1.0]);
            }
        }
    }

    fn picture(&self) -> Picture {
        let mut picture = Picture::new(self.width, self.height);
        for (pixel, out) in self.pixels.iter().zip(picture.pixels.chunks_exact_mut(4)) {
            out.copy_from_slice(&[to_byte(pixel[0]), to_byte(pixel[1]), to_byte(pixel[2]), 255]);
        }
        picture
    }
}

fn to_byte(value: f32) -> u8 {
    (value.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// what floating pieces are drawn from, float.wgsl's picture: what the game
/// drew over the bottom screen's backdrop, colours over black (premultiplied)
/// and alpha how much covers each pixel; and what is drawn over the split,
/// when kept.
struct Float {
    under: Picture,
    over: Option<Picture>,
}

impl Float {
    /// float.frag's at: nothing outside the bounds, the layer a piece shows
    /// (0 all, 1 under the split, 2 over it).
    fn at(&self, p: [f32; 2], bounds: [f32; 4], layer: u8) -> [f32; 4] {
        if p[0] < bounds[0] || p[1] < bounds[1] || p[0] > bounds[2] || p[1] > bounds[3] {
            return [0.0; 4];
        }
        let under = if layer == 2 { [0.0; 4] } else { self.under.sample(p) };
        let Some(over) = self.over.as_ref().filter(|_| layer != 1) else { return under };
        let above = over.sample(p);
        std::array::from_fn(|i| above[i] + under[i] * (1.0 - above[3]))
    }

    /// which cells of 2 by 2 of the console's pixels what is over the split
    /// covers (alpha over 0.05), as float.wgsl marks them; without an over
    /// picture, what anything covers.
    fn cells(&self) -> Vec<u32> {
        let picture = self.over.as_ref().unwrap_or(&self.under);
        let mut cells = vec![0u32; 160 * 120 / 32];
        for y in 0..picture.height {
            for x in 0..picture.width {
                if picture.pixels[((y * picture.width + x) * 4 + 3) as usize] as f32 / 255.0 > 0.05 {
                    let cell = ((y * 120 / picture.height) * 160 + x * 160 / picture.width) as usize;
                    cells[cell >> 5] |= 1 << (cell & 31);
                }
            }
        }
        cells
    }
}

/// how a kept bottom screen was turned into a floating picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Approximation {
    /// kept with alpha, or under.png and over.png: as the game drew it.
    Kept,
    /// mostly black: drawn over black, its black left out.
    Black,
    /// the cloudy grey backdrop guessed away.
    Clouds,
    /// as it is, backdrop and all (--backdrop opaque).
    Opaque,
}

impl Approximation {
    fn name(self) -> &'static str {
        match self {
            Approximation::Kept => "kept alpha",
            Approximation::Black => "black keyed",
            Approximation::Clouds => "clouds keyed",
            Approximation::Opaque => "opaque",
        }
    }
}

fn luminance(p: &[u8]) -> f32 {
    0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32
}

fn spread(p: &[u8]) -> f32 {
    (p[0].max(p[1]).max(p[2]) - p[0].min(p[1]).min(p[2])) as f32
}

fn smoothstep(from: f32, to: f32, value: f32) -> f32 {
    let t = ((value - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// the layout's key (float.wgsl): pixels within 4 of its colour, in its rows
/// of the console's 240 if it has them, left out.
fn apply_key(picture: &mut Picture, key: Option<(u32, Option<(u32, u32)>)>) {
    let Some((colour, band)) = key else { return };
    let key = [(colour >> 16) & 255, (colour >> 8) & 255, colour & 255].map(|value| value as i32);
    let (width, height) = (picture.width, picture.height);
    for y in 0..height {
        let row = y * 240 / height;
        if band.is_some_and(|(top, bottom)| row < top || row >= bottom) {
            continue;
        }
        for x in 0..width {
            let p = &mut picture.pixels[((y * width + x) * 4) as usize..][..4];
            if (0..3).all(|i| (p[i] as i32 - key[i]).abs() <= 4) {
                p.copy_from_slice(&[0; 4]);
            }
        }
    }
}

/// the cloudy backdrop's brightness round each part of the bottom screen:
/// in blocks of 10 by 10 of the console's pixels, the bright end of its
/// plain grey pixels, blocks without enough of them taking their
/// neighbours'.
fn backdrop_levels(picture: &Picture) -> (Vec<f32>, usize, usize) {
    const BLOCK: u32 = 10;
    let (columns, rows) = ((320 / BLOCK) as usize, (240 / BLOCK) as usize);
    let mut samples: Vec<Vec<f32>> = vec![Vec::new(); columns * rows];
    let step = (picture.width / 320).max(1);
    for y in (0..picture.height).step_by(step as usize) {
        for x in (0..picture.width).step_by(step as usize) {
            let p = &picture.pixels[((y * picture.width + x) * 4) as usize..][..4];
            let level = luminance(p);
            if p[3] == 255 && spread(p) <= 14.0 && (150.0..=245.0).contains(&level) {
                let (column, row) = ((x * 320 / picture.width / BLOCK) as usize, (y * 240 / picture.height / BLOCK) as usize);
                samples[row.min(rows - 1) * columns + column.min(columns - 1)].push(level);
            }
        }
    }
    let mut levels: Vec<Option<f32>> = samples
        .iter_mut()
        .map(|block| {
            (block.len() >= 15).then(|| {
                block.sort_by(f32::total_cmp);
                block[block.len() * 3 / 4]
            })
        })
        .collect();
    for _ in 0..columns.max(rows) {
        if levels.iter().all(Option::is_some) {
            break;
        }
        let before = levels.clone();
        for row in 0..rows {
            for column in 0..columns {
                if before[row * columns + column].is_some() {
                    continue;
                }
                let near: Vec<f32> = [(-1i64, 0i64), (1, 0), (0, -1), (0, 1)]
                    .iter()
                    .filter_map(|&(dx, dy)| {
                        let (c, r) = (column as i64 + dx, row as i64 + dy);
                        (c >= 0 && r >= 0 && (c as usize) < columns && (r as usize) < rows).then(|| before[r as usize * columns + c as usize]).flatten()
                    })
                    .collect();
                if !near.is_empty() {
                    levels[row * columns + column] = Some(near.iter().sum::<f32>() / near.len() as f32);
                }
            }
        }
    }
    (levels.into_iter().map(|level| level.unwrap_or(210.0)).collect(), columns, rows)
}

/// a kept bottom screen made into a floating picture as well as it can be,
/// see the top of this file.
fn floating(bottom: Picture, under: Option<Picture>, over: Option<Picture>, key: Option<(u32, Option<(u32, u32)>)>, opaque: bool) -> (Float, Approximation) {
    if let Some(mut under) = under {
        // as float.wgsl cut it: premultiplied already
        apply_key(&mut under, key);
        let mut over = over;
        if let Some(over) = &mut over {
            apply_key(over, key);
        }
        return (Float { under, over }, Approximation::Kept);
    }
    let mut picture = bottom;
    if !picture.opaque() {
        // a PNG's alpha is straight, the float picture's premultiplied
        for p in picture.pixels.chunks_exact_mut(4) {
            for i in 0..3 {
                p[i] = (p[i] as u32 * p[3] as u32 / 255) as u8;
            }
        }
        apply_key(&mut picture, key);
        return (Float { under: picture, over: None }, Approximation::Kept);
    }
    apply_key(&mut picture, key);
    if opaque {
        return (Float { under: picture, over: None }, Approximation::Opaque);
    }
    let pixels = picture.pixels.len() / 4;
    let black = picture.pixels.chunks_exact(4).filter(|p| p[3] == 255 && p[0].max(p[1]).max(p[2]) <= 8).count();
    if black * 100 > pixels * 35 {
        for p in picture.pixels.chunks_exact_mut(4) {
            if p[0].max(p[1]).max(p[2]) <= 8 {
                p.copy_from_slice(&[0; 4]);
            }
        }
        return (Float { under: picture, over: None }, Approximation::Black);
    }
    let (levels, columns, rows) = backdrop_levels(&picture);
    let level_at = |x: u32, y: u32| {
        // bilinear between the blocks' centres
        let fx = ((x as f32 + 0.5) / picture.width as f32 * columns as f32 - 0.5).clamp(0.0, columns as f32 - 1.0);
        let fy = ((y as f32 + 0.5) / picture.height as f32 * rows as f32 - 0.5).clamp(0.0, rows as f32 - 1.0);
        let (c0, r0) = (fx.floor() as usize, fy.floor() as usize);
        let (c1, r1) = ((c0 + 1).min(columns - 1), (r0 + 1).min(rows - 1));
        let (tx, ty) = (fx - c0 as f32, fy - r0 as f32);
        let at = |c: usize, r: usize| levels[r * columns + c];
        (at(c0, r0) * (1.0 - tx) + at(c1, r0) * tx) * (1.0 - ty) + (at(c0, r1) * (1.0 - tx) + at(c1, r1) * tx) * ty
    };
    let width = picture.width;
    let mut keyed = picture.clone();
    for (index, (p, out)) in picture.pixels.chunks_exact(4).zip(keyed.pixels.chunks_exact_mut(4)).enumerate() {
        if p[3] == 0 {
            continue;
        }
        let (x, y) = (index as u32 % width, index as u32 / width);
        let level = level_at(x, y).max(1.0);
        let lum = luminance(p);
        // coloured, or brighter than the clouds: drawn over them
        let kept = smoothstep(14.0, 40.0, spread(p)).max(smoothstep(level + 8.0, level + 30.0, lum));
        // darker: a dark panel over the clouds, as see-through as it is light
        let dark = ((level - lum - 6.0) / (level - 6.0).max(1.0)).clamp(0.0, 1.0);
        let alpha = kept + (1.0 - kept) * dark;
        out.copy_from_slice(&[(p[0] as f32 * kept) as u8, (p[1] as f32 * kept) as u8, (p[2] as f32 * kept) as u8, to_byte(alpha)]);
    }
    (Float { under: keyed, over: None }, Approximation::Clouds)
}

/// the layout's lift (raster.frag patched by tools/hud/lift_spirv.py) as
/// near as a picture tells it: the game's dark text turned light. The shader
/// lifts only the font's draws; here the dark pixels in short runs along a
/// row stand for the glyphs, the long runs being panels and the highlight's
/// band, which it leaves alone.
fn apply_lift(float: &mut Picture, original: &Picture) {
    if (float.width, float.height) != (original.width, original.height) {
        return;
    }
    let width = original.width as usize;
    let darkish = |p: &[u8]| p[3] > 0 && p[0].max(p[1]).max(p[2]) < 115 && spread(p) < 26.0;
    for y in 0..original.height as usize {
        let row = &original.pixels[y * width * 4..(y + 1) * width * 4];
        let mut x = 0;
        while x < width {
            if !darkish(&row[x * 4..x * 4 + 4]) {
                x += 1;
                continue;
            }
            let start = x;
            while x < width && darkish(&row[x * 4..x * 4 + 4]) {
                x += 1;
            }
            if x - start >= 16 {
                continue;
            }
            for at in start..x {
                let p = &row[at * 4..at * 4 + 4];
                let light = 240.0 - p[0].max(p[1]).max(p[2]) as f32;
                let out = &mut float.pixels[(y * width + at) * 4..(y * width + at) * 4 + 4];
                let alpha = (out[3] as f32 / 255.0).max(0.85);
                out.copy_from_slice(&[(light * alpha) as u8, (light * alpha) as u8, (light * alpha) as u8, to_byte(alpha)]);
            }
        }
    }
}

/// a floating piece drawn as vulkan.rs sets float.frag up and float.frag
/// draws it, fully faded in: its part (fractions of the bottom screen) with
/// FLOAT_PAD of room round it for its shadow.
fn draw_piece(canvas: &mut Canvas, float: &Float, place: Viewport, part: [f32; 4], layer: u8, [shadow, backing, denser]: [f32; 3], soft: f32) {
    let [u, v, w, h] = part;
    let size = [float.under.width as f32, float.under.height as f32];
    let per_pixel = place.width / (w * 320.0).max(1.0);
    let pad = FLOAT_PAD * per_pixel;
    let padded = Viewport { x: place.x - pad, y: place.y - pad, width: place.width + 2.0 * pad, height: place.height + 2.0 * pad };
    let (pad_u, pad_v) = (FLOAT_PAD / 320.0, FLOAT_PAD / 240.0);
    let area = [u - pad_u, v - pad_v, w + 2.0 * pad_u, h + 2.0 * pad_v];
    // the whole picture is the float's, inset half a texel
    let (half_u, half_v) = (0.5 / size[0], 0.5 / size[1]);
    let picture = [half_u, half_v, 1.0 - half_u, 1.0 - half_v];
    let bounds = [(u + half_u).max(picture[0]), (v + half_v).max(picture[1]), (u + w - half_u).min(picture[2]), (v + h - half_v).min(picture[3])];
    let texel = [1.0 / 320.0, 1.0 / 240.0];
    let reach = [area[2] / padded.width.max(1.0), area[3] / padded.height.max(1.0)];
    let at = |q: [f32; 2]| float.at(q, bounds, layer);
    let (xs, ys) = canvas.covered(padded);
    for y in ys {
        for x in xs.clone() {
            let uv = [(x as f32 + 0.5 - padded.x) / padded.width, (y as f32 + 0.5 - padded.y) / padded.height];
            let p = [area[0] + uv[0] * area[2], area[1] + uv[1] * area[3]];
            let mut drawn = covering(reach, size, p, at);
            let dense = 1.0 - (1.0 - drawn[3]) * (1.0 - drawn[3]);
            drawn[3] += (dense - drawn[3]) * denser;
            let mut cover = 0.0;
            for dy in -1..=1 {
                for dx in -1..=1 {
                    cover += at([p[0] - texel[0] * 1.5 + dx as f32 * texel[0], p[1] - texel[1] * 1.5 + dy as f32 * texel[1]])[3];
                }
            }
            let shade = (cover / 9.0f32).clamp(0.0, 1.0) * shadow;
            let inside = [(p[0] - bounds[0]).min(bounds[2] - p[0]) / (texel[0] * 6.0), (p[1] - bounds[1]).min(bounds[3] - p[1]) / (texel[1] * 6.0)];
            let edge = inside[0].min(inside[1]);
            // a bar's are sharp but for its end, over which all of it fades
            let gone = if soft > 0.0 { u + w } else { u };
            let (back, left) = match soft != 0.0 {
                true => (if edge >= 0.0 { backing } else { 0.0 }, ((gone - p[0]) * 320.0 / soft).clamp(0.0, 1.0)),
                false => (edge.clamp(0.0, 1.0) * backing, 1.0),
            };
            let under = shade.max(back);
            let shown = [drawn[0], drawn[1], drawn[2], drawn[3] + under * (1.0 - drawn[3])];
            canvas.blend(x, y, shown.map(|channel| channel * left));
        }
    }
}

/// a plain top screen for pictures kept without one: dark, with a faint grid
/// of the console's 40 pixels so pieces' sizes read.
fn stand_in_top(canvas: &mut Canvas, place: Viewport, top_w: f32) {
    let (xs, ys) = canvas.covered(place);
    for y in ys {
        for x in xs.clone() {
            let (cx, cy) = ((x as f32 + 0.5 - place.x) / place.width * top_w, (y as f32 + 0.5 - place.y) / place.height * 240.0);
            let grid = cx.rem_euclid(40.0) < 0.6 || cy.rem_euclid(40.0) < 0.6;
            let shade = 0.16 + 0.10 * cy / 240.0;
            let value = if grid { shade + 0.06 } else { shade };
            canvas.pixels[(y * canvas.width + x) as usize] = [value * 0.8, value * 0.9, value * 1.1];
        }
    }
}

/// what a picture was laid out as, for index.txt.
struct Laid {
    kind: Shows,
    plan: HudPlan,
    blank: bool,
    approximation: Option<Approximation>,
    pieces: usize,
    /// pieces showing what is over the split, empty with no over.png kept.
    unsplit: usize,
}

/// lays one kept picture out as the HUD layout would show it now.
fn lay_out(snapshot: &Snapshot, modes: &HudModes, layouts: &HudLayouts, settings: &Settings, options: &Options) -> Result<(Picture, Laid), String> {
    let kind = match &snapshot.signals {
        Some(signals) => modes.sort(&signals.tasks, &signals.groups, &signals.callers),
        None => snapshot.recorded.unwrap_or(Shows::Other),
    };
    let blank = snapshot.textures.is_some_and(config::blank);
    let plan = layouts.plan(kind, false, true, true, settings.map);
    let (width, height) = options.size;
    let top_w = settings.top_w;
    let mut canvas = Canvas::new(width, height);
    let bottom = Picture::read(&snapshot.bottom)?;
    let top = snapshot.top.as_deref().map(Picture::read).transpose()?;
    let map = [settings.map[0] / 320.0, settings.map[1] / 240.0, settings.map[2] / 320.0, settings.map[3] / 240.0];
    let small = (settings.small, settings.place);
    let whole_part = [0.0, 0.0, 1.0, 1.0];
    let draw_top = |canvas: &mut Canvas, place: Option<Viewport>| match (place, &top) {
        (Some(place), Some(top)) => canvas.draw(place, top, whole_part),
        (Some(place), None) => stand_in_top(canvas, place, top_w),
        _ => {}
    };
    let mut laid = Laid { kind, plan: plan.clone(), blank, approximation: None, pieces: 0, unsplit: 0 };
    if plan.split {
        // both screens side by side, each whole
        let (top_place, bottom_place) = layout_with(width, height, ScreenLayout::SideBySide, ScreenOrientation::North, top_w, settings.integer, small, false, (None, map));
        draw_top(&mut canvas, top_place);
        if let Some(place) = bottom_place {
            canvas.draw(place, &bottom, whole_part);
        }
        return Ok((canvas.picture(), laid));
    }
    let hidden = blank || plan.hide;
    let panel = plan.pieces.is_empty().then_some(settings.panel);
    let (top_place, bottom_place) = layout_with(width, height, ScreenLayout::Hud, ScreenOrientation::North, top_w, settings.integer, small, hidden, (panel, map));
    draw_top(&mut canvas, top_place);
    if hidden {
        return Ok((canvas.picture(), laid));
    }
    let Some(top_place) = top_place else { return Ok((canvas.picture(), laid)) };
    if plan.pieces.is_empty() {
        // the whole bottom screen in a corner, as it is drawn
        if let Some(place) = bottom_place {
            canvas.draw(place, &bottom, whole_part);
        }
        return Ok((canvas.picture(), laid));
    }
    // a page's pieces of the top screen need it taken apart, which a kept
    // picture isn't: only the bottom one's show here
    let pieces: Vec<_> = plan.pieces.iter().filter(|piece| piece.source == PieceSource::Bottom).map(|&piece| (piece, 1.0)).collect();
    if !plan.float {
        // a solid kind's pieces, backdrop and all
        let placed = pieces_placed(top_place, top_w, &pieces, None, None);
        laid.pieces = placed.len();
        for placed in placed {
            canvas.draw(placed.place, &bottom, placed.part);
        }
        return Ok((canvas.picture(), laid));
    }
    let under = snapshot.under.as_deref().map(Picture::read).transpose()?;
    let over = snapshot.over.as_deref().map(Picture::read).transpose()?;
    let original = (!plan.lift.is_empty()).then(|| bottom.clone());
    let (mut float, approximation) = floating(bottom, under, over, plan.key, options.opaque);
    // a bare picture (a headless script's, the game's own lift in it) is black keyed
    if let Some(original) = original.as_ref().filter(|_| approximation != Approximation::Black) {
        apply_lift(&mut float.under, original);
    }
    laid.approximation = Some(approximation);
    let cells = float.cells();
    // a kept picture doesn't say what there is to choose: three, say
    let three = zakuro_gpu::hud::Choice { words: [65.0, 69.0, 146.0, 69.0], chosen: None };
    let placed = pieces_placed(top_place, top_w, &pieces, Some(&cells), Some(three));
    laid.pieces = placed.len();
    // as float.frag draws them with nothing over the split: empty
    laid.unsplit = if float.over.is_none() { placed.iter().filter(|placed| placed.piece.layer == 2).count() } else { 0 };
    for placed in placed {
        draw_piece(&mut canvas, &float, placed.place, placed.part, placed.piece.layer, placed.piece.look(), placed.piece.soft);
    }
    Ok((canvas.picture(), laid))
}

/// a 5 by 7 font of capitals, digits and a few marks, for the contact
/// sheets' captions; a row a byte, its low 5 bits the pixels.
fn glyph(c: char) -> [u8; 7] {
    match c.to_ascii_uppercase() {
        'A' => [14, 17, 17, 31, 17, 17, 17],
        'B' => [30, 17, 17, 30, 17, 17, 30],
        'C' => [14, 17, 16, 16, 16, 17, 14],
        'D' => [30, 17, 17, 17, 17, 17, 30],
        'E' => [31, 16, 16, 30, 16, 16, 31],
        'F' => [31, 16, 16, 30, 16, 16, 16],
        'G' => [14, 17, 16, 23, 17, 17, 15],
        'H' => [17, 17, 17, 31, 17, 17, 17],
        'I' => [14, 4, 4, 4, 4, 4, 14],
        'J' => [7, 2, 2, 2, 2, 18, 12],
        'K' => [17, 18, 20, 24, 20, 18, 17],
        'L' => [16, 16, 16, 16, 16, 16, 31],
        'M' => [17, 27, 21, 21, 17, 17, 17],
        'N' => [17, 17, 25, 21, 19, 17, 17],
        'O' => [14, 17, 17, 17, 17, 17, 14],
        'P' => [30, 17, 17, 30, 16, 16, 16],
        'Q' => [14, 17, 17, 17, 21, 18, 13],
        'R' => [30, 17, 17, 30, 20, 18, 17],
        'S' => [15, 16, 16, 14, 1, 1, 30],
        'T' => [31, 4, 4, 4, 4, 4, 4],
        'U' => [17, 17, 17, 17, 17, 17, 14],
        'V' => [17, 17, 17, 17, 17, 10, 4],
        'W' => [17, 17, 17, 21, 21, 21, 10],
        'X' => [17, 17, 10, 4, 10, 17, 17],
        'Y' => [17, 17, 10, 4, 4, 4, 4],
        'Z' => [31, 1, 2, 4, 8, 16, 31],
        '0' => [14, 17, 19, 21, 25, 17, 14],
        '1' => [4, 12, 4, 4, 4, 4, 14],
        '2' => [14, 17, 1, 2, 4, 8, 31],
        '3' => [31, 2, 4, 2, 1, 17, 14],
        '4' => [2, 6, 10, 18, 31, 2, 2],
        '5' => [31, 16, 30, 1, 1, 17, 14],
        '6' => [6, 8, 16, 30, 17, 17, 14],
        '7' => [31, 1, 2, 4, 8, 8, 8],
        '8' => [14, 17, 17, 14, 17, 17, 14],
        '9' => [14, 17, 17, 15, 1, 2, 12],
        '-' => [0, 0, 0, 31, 0, 0, 0],
        '>' => [8, 4, 2, 1, 2, 4, 8],
        '.' => [0, 0, 0, 0, 0, 12, 12],
        ':' => [0, 12, 12, 0, 12, 12, 0],
        '/' => [1, 1, 2, 4, 8, 16, 16],
        '(' => [2, 4, 8, 8, 8, 4, 2],
        ')' => [8, 4, 2, 2, 2, 4, 8],
        '_' => [0, 0, 0, 0, 0, 0, 31],
        _ => [0; 7],
    }
}

/// a caption written at the top left of a tile, white on a dark band.
fn caption(picture: &mut Picture, text: &str, scale: u32) {
    let (band_w, band_h) = ((text.chars().count() as u32 * 6 + 2) * scale, 9 * scale);
    for y in 0..band_h.min(picture.height) {
        for x in 0..band_w.min(picture.width) {
            let p = &mut picture.pixels[((y * picture.width + x) * 4) as usize..][..3];
            p.iter_mut().for_each(|channel| *channel /= 4);
        }
    }
    for (index, c) in text.chars().enumerate() {
        let rows = glyph(c);
        for (row, bits) in rows.iter().enumerate() {
            for column in 0..5u32 {
                if bits & (16 >> column) == 0 {
                    continue;
                }
                for dy in 0..scale {
                    for dx in 0..scale {
                        let x = (1 + index as u32 * 6 + column) * scale + dx;
                        let y = (1 + row as u32) * scale + dy;
                        if x < picture.width && y < picture.height {
                            picture.pixels[((y * picture.width + x) * 4) as usize..][..3].copy_from_slice(&[255, 255, 255]);
                        }
                    }
                }
            }
        }
    }
}

/// tiles laid out in a sheet, columns across, a gap of 8 between them.
fn sheet(tiles: &[Picture], columns: usize) -> Picture {
    const GAP: u32 = 8;
    let (tile_w, tile_h) = (tiles[0].width, tiles[0].height);
    let rows = tiles.len().div_ceil(columns) as u32;
    let columns = columns.min(tiles.len()) as u32;
    let mut out = Picture::new(columns * tile_w + (columns + 1) * GAP, rows * tile_h + (rows + 1) * GAP);
    for p in out.pixels.chunks_exact_mut(4) {
        p.copy_from_slice(&[40, 40, 40, 255]);
    }
    for (index, tile) in tiles.iter().enumerate() {
        let (column, row) = (index as u32 % columns, index as u32 / columns);
        let (left, top) = (GAP + column * (tile_w + GAP), GAP + row * (tile_h + GAP));
        for y in 0..tile_h {
            let from = (y * tile_w * 4) as usize;
            let to = (((top + y) * out.width + left) * 4) as usize;
            out.pixels[to..to + (tile_w * 4) as usize].copy_from_slice(&tile.pixels[from..from + (tile_w * 4) as usize]);
        }
    }
    out
}

/// at most this many tiles a contact sheet, 4 across.
const SHEET_TILES: usize = 16;
const SHEET_COLUMNS: usize = 4;

fn run() -> Result<(), String> {
    let options = options()?;
    let read = |name: &str| std::fs::read_to_string(options.root.join("config").join(name)).map_err(|error| format!("config\\{name}: {error}"));
    let modes = HudModes::parse(&read("hud_modes.txt")?);
    let layouts = HudLayouts::parse(&read("hud_layouts.txt")?);
    let mut settings = std::fs::read_to_string(options.root.join("config").join("settings.toml")).map(|text| Settings::parse(&text)).unwrap_or_default();
    if let Some(top_w) = options.top_shape {
        settings.top_w = top_w;
    }
    let mut found = snapshots(&options.root);
    if let Some(only) = &options.only {
        found.retain(|snapshot| snapshot.name.contains(only.as_str()) || snapshot.source.contains(only.as_str()));
    }
    if found.is_empty() {
        return Err(format!("no kept pictures in {}", options.root.join("config").display()));
    }
    std::fs::create_dir_all(&options.out).map_err(|error| format!("{}: {error}", options.out.display()))?;
    let mut index = String::new();
    index.push_str(&format!(
        "# hudatlas: {} pictures laid out by the current config\\hud_modes.txt and hud_layouts.txt, {}x{}, top screen {:.0} wide\n\
         # number name: kind recorded -> kind now | plan | how the floating picture was made | source\n",
        found.len(),
        options.size.0,
        options.size.1,
        settings.top_w
    ));
    let mut tiles = Vec::new();
    let mut sheets = 0;
    let mut failed = 0;
    for (number, snapshot) in found.iter().enumerate() {
        let number = number + 1;
        match lay_out(snapshot, &modes, &layouts, &settings, &options) {
            Ok((mut picture, laid)) => {
                picture.write(&options.out.join(format!("{}.png", snapshot.name)))?;
                let recorded = snapshot.recorded.map_or("-", Shows::name);
                let plan = match () {
                    _ if laid.plan.split => "split".to_owned(),
                    _ if laid.blank => "blank, hidden".to_owned(),
                    _ if laid.plan.hide => "hide".to_owned(),
                    _ if laid.plan.pieces.is_empty() => "whole in a corner".to_owned(),
                    _ => format!(
                        "{} of {} pieces{}{}",
                        laid.pieces,
                        laid.plan.pieces.len(),
                        if laid.plan.float { ", floating" } else { ", solid" },
                        if laid.unsplit > 0 { format!(", {} over the split left empty (no over.png)", laid.unsplit) } else { String::new() }
                    ),
                };
                let signals = if snapshot.signals.is_some() { "" } else { " (no signals: kind from when it was kept)" };
                index.push_str(&format!(
                    "{number:3} {}: {recorded} -> {}{signals} | {plan} | {} | {}\n",
                    snapshot.name,
                    laid.kind.name(),
                    laid.approximation.map_or("-", Approximation::name),
                    snapshot.source
                ));
                let changed = if recorded != laid.kind.name() { format!(" (WAS {recorded})") } else { String::new() };
                caption(&mut picture, &format!("{number} {}{changed}", laid.kind.name()), (options.size.1 / 240).max(2));
                tiles.push(picture);
            }
            Err(error) => {
                failed += 1;
                index.push_str(&format!("{number:3} {}: not laid out: {error}\n", snapshot.name));
                eprintln!("hudatlas: {}: {error}", snapshot.name);
            }
        }
        if tiles.len() == SHEET_TILES || (number == found.len() && !tiles.is_empty()) {
            sheets += 1;
            sheet(&tiles, SHEET_COLUMNS).write(&options.out.join(format!("sheet-{sheets:02}.png")))?;
            tiles.clear();
        }
    }
    std::fs::write(options.out.join("index.txt"), &index).map_err(|error| error.to_string())?;
    println!("hudatlas: {} pictures, {sheets} sheets, {failed} failed, in {}", found.len(), options.out.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_are_read_from_their_lines() {
        let settings = Settings::parse("top_shape = \"wide16x9\"\nhud_map = [80, 39, 160, 160]\nhud_panel_size = 45\nsmall_screen_place = \"top_left\"\nsmall_screen_size = 27\ninteger_scale = false\n");
        assert_eq!(settings.top_w, 240.0 * 16.0 / 9.0);
        assert_eq!(settings.map, [80.0, 39.0, 160.0, 160.0]);
        assert_eq!((settings.panel, settings.small, settings.place), (0.45, 0.27, SmallPlace::TopLeft));
        assert_eq!(Settings::parse(""), Settings::default());
    }

    #[test]
    fn a_loose_capture_s_name_gives_its_kind() {
        assert_eq!(loose_capture("bottom-1797471453-battle-13tex.png"), Some((1797471453, Shows::Battle, Some(13))));
        assert_eq!(loose_capture("bottom-1797332929-map.png"), Some((1797332929, Shows::Map, None)));
        assert_eq!(loose_capture("draws-1797469304.txt"), None);
    }

    #[test]
    fn a_meta_gives_what_ran_and_the_kind() {
        let mut snapshot = Snapshot::default();
        from_meta("kind=-\nsorted=battle\ntasks=1B55F0\ngroups=15,top:14\ncallers=25D65C\ntextures=AA,BB,CC,DD\n", &mut snapshot);
        assert_eq!(snapshot.recorded, Some(Shows::Battle), "the sorted kind before any showed");
        assert_eq!(snapshot.signals, Some(Signals { tasks: vec![0x1B55F0], groups: vec![0x15, 0x14 | zakuro_gpu::hud::TOP], callers: vec![0x25D65C] }));
        assert_eq!(snapshot.textures, Some(4));
    }

    #[test]
    fn a_harvested_meta_sorts_by_what_ran_in_the_picture_kept() {
        let mut snapshot = Snapshot::default();
        from_meta("kind=battle\ntasks=1B55F0,1E49C4\ngroups=15\ncallers=\nlast_tasks=1B55F0\nlast_groups=\nlast_callers=25D65C\n", &mut snapshot);
        assert_eq!(snapshot.signals, Some(Signals { tasks: vec![0x1B55F0], groups: vec![], callers: vec![0x25D65C] }));
    }

    #[test]
    fn a_black_picture_floats_without_its_black() {
        let mut bottom = Picture::new(4, 4);
        bottom.pixels.chunks_exact_mut(4).for_each(|p| p.copy_from_slice(&[0, 0, 0, 255]));
        bottom.pixels[..4].copy_from_slice(&[200, 100, 50, 255]);
        let (float, approximation) = floating(bottom, None, None, None, false);
        assert_eq!(approximation, Approximation::Black);
        assert_eq!(&float.under.pixels[..8], &[200, 100, 50, 255, 0, 0, 0, 0]);
    }

    #[test]
    fn the_layout_s_key_leaves_its_colour_out_only_in_its_rows() {
        let mut picture = Picture::new(1, 240);
        picture.pixels.chunks_exact_mut(4).for_each(|p| p.copy_from_slice(&[0xBD, 0xBE, 0xBD, 255]));
        apply_key(&mut picture, Some((0xBDBEBD, Some((148, 188)))));
        assert_eq!(picture.pixels[147 * 4 + 3], 255);
        assert_eq!(picture.pixels[148 * 4 + 3], 0);
        assert_eq!(picture.pixels[188 * 4 + 3], 255);
    }

    #[test]
    fn a_piece_floats_with_its_shadow_where_it_is_placed() {
        // a white square in the middle of the bottom screen, the rest clear
        let mut under = Picture::new(320, 240);
        for y in 100..140 {
            for x in 140..180 {
                under.pixels[((y * 320 + x) * 4) as usize..][..4].copy_from_slice(&[255; 4]);
            }
        }
        let float = Float { under, over: None };
        let mut canvas = Canvas::new(320, 240);
        let place = Viewport { x: 0.0, y: 0.0, width: 320.0, height: 240.0 };
        draw_piece(&mut canvas, &float, place, [0.0, 0.0, 1.0, 1.0], 0, zakuro_gpu::HudPiece::default().look(), 0.0);
        assert_eq!(canvas.pixels[(120 * 320 + 160) as usize], [1.0; 3], "the square drawn");
        assert_eq!(canvas.pixels[(20 * 320 + 20) as usize], [0.0; 3], "nothing elsewhere");
        let mut lit = Canvas::new(320, 240);
        lit.pixels.iter_mut().for_each(|p| *p = [1.0; 3]);
        draw_piece(&mut lit, &float, place, [0.0, 0.0, 1.0, 1.0], 0, zakuro_gpu::HudPiece::default().look(), 0.0);
        assert!(lit.pixels[(140 * 320 + 180) as usize][0] < 0.7, "its shadow below and right");
        assert_eq!(lit.pixels[(20 * 320 + 20) as usize], [1.0; 3]);
    }
}
