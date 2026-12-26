//! presentation backends.

use crate::hud::Choice;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering}; // [MIKADO] T030

#[cfg(feature = "opengl")]
pub mod gl;
#[cfg(feature = "vulkan")]
pub mod vulkan;
#[cfg(feature = "vulkan")]
mod vulkan_overlay;

/// one screen's pixels, already converted to straight RGBA8, or where they
/// are on the GPU, for a presenter sharing the renderer's device.
pub struct ScreenImage<'a> {
    pub width: u32,
    pub height: u32,
    pub pixels: &'a [u8],
    pub gpu: Option<GpuScreen>,
}

impl ScreenImage<'_> {
    pub fn is_empty(&self) -> bool {
        self.width == 0 || self.height == 0 || (self.pixels.is_empty() && self.gpu.is_none())
    }
}

/// a screen's picture upright in an image of the renderer's, in the general
/// layout, which the Vulkan presenter draws straight from when the two share
/// a device.
#[derive(Debug, Clone, Copy)]
pub struct GpuScreen {
    #[cfg(feature = "vulkan")]
    pub(crate) view: ash::vk::ImageView,
    /// where the screen's pixels lie in the image, as texture coordinates,
    /// the corner and the size, then the corners inset by half a texel,
    /// which filtering keeps within.
    pub(crate) area: [f32; 4],
    pub(crate) bounds: [f32; 4],
}

/// what is drawn over the screens, a user interface, as textured triangles
/// in window pixels.
#[derive(Default)]
pub struct Overlay {
    /// textures to make or change before drawing.
    pub textures: Vec<OverlayTexture>,
    pub meshes: Vec<OverlayMesh>,
    /// textures that go away once this frame is drawn.
    pub free: Vec<u64>,
}

/// pixels for a texture of the overlay.
pub struct OverlayTexture {
    pub id: u64,
    /// where the pixels go in a texture that exists, none to make it anew at
    /// this size.
    pub offset: Option<[u32; 2]>,
    pub size: [u32; 2],
    /// RGBA, premultiplied by alpha, in sRGB.
    pub pixels: Vec<u8>,
    /// filtered when scaled, rather than nearest.
    pub linear: bool,
}

/// one corner of an overlay triangle.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct OverlayVertex {
    /// window pixels from the top left.
    pub position: [f32; 2],
    pub uv: [f32; 2],
    /// premultiplied sRGB.
    pub color: [u8; 4],
}

/// triangles of the overlay that share a texture and a clip.
pub struct OverlayMesh {
    pub texture: u64,
    /// the part of the window they may draw in, left, top, right, bottom.
    pub clip: [u32; 4],
    pub vertices: Vec<OverlayVertex>,
    pub indices: Vec<u32>,
}

/// where a screen goes in the window, in pixels from the top left.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Viewport {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// how the screens are arranged in the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ScreenLayout {
    /// the top screen over the bottom one, as on the console.
    #[default]
    Stacked,
    /// next to each other, the top screen on the left.
    SideBySide,
    /// the top screen alone.
    TopOnly,
    /// the bottom screen alone.
    BottomOnly,
    /// the top screen big, the bottom one small at its lower right.
    LargeTop,
    /// [MIKADO] T030: the top screen fills the window and the bottom one
    /// sits over a corner of it, small, as a picture in picture, or hides.
    Overlay,
    /// [MIKADO] HUD: one screen, as the console games after it have. the top
    /// screen fills the window and only a part of the bottom one, the map,
    /// sits over a corner as a minimap; expanded, the whole bottom screen
    /// shows big in the middle, for menus.
    Hud,
}

/// [MIKADO] HUD: the part of the bottom screen the minimap shows, in the
/// console's pixels, and whether the whole bottom screen shows instead.
static HUD_MAP: [AtomicU32; 4] = [AtomicU32::new(0), AtomicU32::new(0), AtomicU32::new(320), AtomicU32::new(240)];
// the whole bottom screen until the map is known: battles, Burroughs and
// dialogue choices are all on it
static HUD_EXPANDED: AtomicBool = AtomicBool::new(true);
static HUD_PANEL_PERCENT: AtomicU32 = AtomicU32::new(45);

/// [MIKADO] HUD: the size of the whole bottom screen's panel, 25 to 100 %
/// of the console's screen at the top screen's scale.
pub fn set_hud_panel(percent: u32) {
    HUD_PANEL_PERCENT.store(percent.clamp(25, 100), Ordering::Relaxed);
}

fn hud_panel() -> f32 {
    HUD_PANEL_PERCENT.load(Ordering::Relaxed) as f32 / 100.0
}

/// [MIKADO] HUD: which picture a piece is a part of: the bottom screen, or
/// what the game draws over the top screen's scene, all of it or one of its
/// parts, see hud::parts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PieceSource {
    #[default]
    Bottom,
    /// all the top screen shows over its scene.
    Top,
    /// what it draws before its art, the art, and what it draws after it.
    Frame,
    Art,
    Text,
    /// a speech bubble and what is said in it.
    Speech,
    /// the game's window for its own messages, along the foot of the screen.
    Message,
}

impl PieceSource {
    /// its picture's size, in the console's pixels.
    pub fn size(self) -> [f32; 2] {
        match self {
            PieceSource::Bottom => [320.0, 240.0],
            _ => [400.0, 240.0],
        }
    }

    /// which of the parts over the scene it shows, in their order.
    pub(crate) fn parts(self) -> std::ops::Range<usize> {
        match self {
            PieceSource::Bottom => 0..0,
            PieceSource::Top => 0..4,
            PieceSource::Frame => 0..1,
            PieceSource::Art => 1..2,
            PieceSource::Text => 2..3,
            PieceSource::Speech | PieceSource::Message => 3..4,
        }
    }

    /// whether it shows in a picture: what is over the rest of it is either
    /// someone's speech bubble or the game's window for its own messages.
    pub(crate) fn shows(self, message: bool) -> bool {
        match self {
            PieceSource::Speech => !message,
            PieceSource::Message => message,
            _ => true,
        }
    }
}

/// [MIKADO] HUD: a piece of the bottom screen placed on its own over the
/// top one, so a screen can be laid out for one screen: a battle's commands
/// in a column at the side, a menu big in the middle. Or a piece of the top
/// screen itself, taken apart and laid out anew over its scene (HudScene).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct HudPiece {
    /// which picture it is a part of.
    pub source: PieceSource,
    /// the part of that picture, x, y, width and height in its pixels.
    pub src: [f32; 4],
    /// where it goes across and down the top screen: 0 at the left or top
    /// edge, 0.5 centred, 1 at the right or bottom edge.
    pub align: [f32; 2],
    /// moved from there by these many of the top screen's pixels.
    pub offset: [f32; 2],
    /// its size, times its size on the console next to the top screen.
    pub scale: f32,
    /// while the pieces float and the bottom screen splits: 0 shows all of
    /// it, 1 what is drawn under the split, 2 what is drawn over it.
    pub layer: u8,
    /// cut down to what is drawn over the split inside its part, wherever
    /// the game puts it there, and not shown with nothing there.
    pub fit: bool,
    /// [MIKADO] HUD: a dark plate under its part, its edges feathered, so
    /// what it shows reads over a bright scene once its backdrop is gone.
    pub plate: bool,
    /// [MIKADO] HUD: just as the game draws it, its half-covered panels no
    /// denser and with no shadow, for one that lies on the game's own frame.
    pub clear: bool,
    /// [MIKADO] HUD: a piece of the top screen where the top screen itself
    /// would show it, as wide as it shows, moved from there: its frame.
    pub wide: bool,
    /// [MIKADO] HUD: the same, but stretched across the whole screen: a band
    /// from a part of it that has nothing else on it.
    pub band: bool,
    /// [MIKADO] HUD: a choice to make: its part is the panel it is drawn on,
    /// all across the bottom screen, of which it shows a bar for each row, as
    /// long as the longest words, and none with none there. with a plate too,
    /// the bars are dark ones, rather than the panel's white.
    pub rows: bool,
    /// [MIKADO] HUD: smaller on a top screen narrower than 16:9, by as much
    /// as that is narrower, so that it stays beside the piece it is beside.
    pub narrow: bool,
    /// [MIKADO] HUD: a bar, which fades out over so many of the console's
    /// pixels at its right end, or with less than none at its left one.
    pub soft: f32,
}

/// [MIKADO] HUD: the top screen's scene behind a page laid out anew: how far
/// it goes to the right, in the console's pixels (its edge mirrored in),
/// how bright, how far it is blurred, and how much darker its left side is
/// and how far across that reaches.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HudScene {
    pub shift: f32,
    pub bright: f32,
    pub blur: f32,
    pub shade: [f32; 2],
    /// it may be a painting with no 3D, which ends at the speech bubble or at
    /// this texture (0, not), see hud::parts::Wants.
    pub painted: u64,
    /// where it is only a painting, what comes past the draws from this
    /// texture is the page over it (0, not), see hud::parts::Wants.
    pub past: u64,
    /// how far past the screen's sides one in 3D goes on, see there.
    pub sides: u32,
}

static HUD_SCENE: std::sync::Mutex<Option<HudScene>> = std::sync::Mutex::new(None);

/// [MIKADO] HUD: lays the top screen out anew, its scene like this and its
/// parts where pieces show them, or shows it as the game does.
pub fn set_hud_scene(scene: Option<HudScene>) {
    *HUD_SCENE.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = scene;
}

pub fn hud_scene() -> Option<HudScene> {
    *HUD_SCENE.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// [MIKADO] HUD: the top screen's parts as its last picture had them, see
/// hud::parts: the scene, the same small, and what is over it, the ones
/// there are.
#[derive(Debug, Clone, Copy)]
pub(crate) struct PartScreens {
    pub(crate) scene: GpuScreen,
    pub(crate) small: GpuScreen,
    pub(crate) over: [Option<GpuScreen>; 4],
    /// how far to the right the scene is drawn in them, see
    /// hud::parts::set_lens.
    pub(crate) lens: f32,
    /// what fades the scene and each of the others.
    pub(crate) veils: [crate::hud::Veil; 5],
    /// the last of them is the game's own message, not someone's speech.
    pub(crate) message: bool,
    /// how far across a painted scene's own edge is, for what is left of it
    /// to be mirrored in, and how far down that begins, see hud::parts::edge.
    pub(crate) edge: [f32; 2],
}

static PART_SCREENS: std::sync::Mutex<Option<PartScreens>> = std::sync::Mutex::new(None);

pub(crate) fn set_part_screens(screens: Option<PartScreens>) {
    *PART_SCREENS.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = screens;
}

/// the parts, while a layout shows them.
#[cfg_attr(not(feature = "vulkan"), allow(dead_code))]
pub(crate) fn part_screens() -> Option<(HudScene, PartScreens)> {
    let scene = hud_scene()?;
    let screens = *PART_SCREENS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    screens.map(|screens| (scene, screens))
}

/// [MIKADO] HUD: how a floating piece looks (float.frag), for the presenter
/// and hudatlas alike: the console's pixels of room around it for its
/// shadow, its shadow's darkness, how much denser half-covered pixels get,
/// and a piece with a plate's plate (dark enough for white text to read over
/// a bright scene while the scene still shows through) and darker shadow.
pub const FLOAT_PAD: f32 = 3.0;
pub const FLOAT_SHADOW: f32 = 0.55;
pub const FLOAT_DENSE: f32 = 1.0;
pub const FLOAT_PLATE: f32 = 0.6;
pub const FLOAT_PLATE_SHADOW: f32 = 0.75;
/// [MIKADO] HUD: how dark the bars of a choice are, as the game's own line of
/// news is.
pub const FLOAT_BAR: f32 = 0.62;

impl HudPiece {
    /// how the piece looks: its shadow's darkness, its plate's, and how much
    /// denser its half-covered pixels get.
    pub fn look(&self) -> [f32; 3] {
        match (self.clear || self.source != PieceSource::Bottom, self.plate) {
            (_, true) if self.soft != 0.0 => [0.0, FLOAT_BAR, 0.0],
            (_, true) => [FLOAT_PLATE_SHADOW, FLOAT_PLATE, FLOAT_DENSE],
            (true, false) => [0.0, 0.0, 0.0],
            (false, false) => [FLOAT_SHADOW, 0.0, FLOAT_DENSE],
        }
    }
}

/// [MIKADO] HUD: a piece drawn now: when it came, for it to fade in by
/// itself, and where it was before it moved, and when that was, for it to
/// glide from there.
#[derive(Debug, Clone, Copy, PartialEq)]
struct ShownPiece {
    piece: HudPiece,
    since: std::time::Instant,
    from: [f32; 2],
    moved: std::time::Instant,
}

impl ShownPiece {
    /// whether a piece is this one, only moved at most.
    fn still(&self, piece: &HudPiece) -> bool {
        HudPiece { offset: self.piece.offset, ..*piece } == self.piece
    }

    /// the piece where it is by now, and how far it has faded in.
    fn at(&self, now: std::time::Instant) -> (HudPiece, f32) {
        /// how long a piece glides, in seconds.
        const GLIDE: f32 = 0.2;
        let since = |start: std::time::Instant| now.saturating_duration_since(start).as_secs_f32();
        let left = (1.0 - since(self.moved) / GLIDE).max(0.0).powi(3);
        let offset = std::array::from_fn(|axis| self.piece.offset[axis] + (self.from[axis] - self.piece.offset[axis]) * left);
        (HudPiece { offset, ..self.piece }, piece_fade(since(self.since)))
    }
}

/// [MIKADO] HUD: the pieces drawn now, none for the whole bottom screen.
static HUD_PIECES: std::sync::Mutex<Vec<ShownPiece>> = std::sync::Mutex::new(Vec::new());

/// [MIKADO] HUD: lays the bottom screen out in these pieces, or shows it
/// whole (as a minimap or a panel) with none.
pub fn set_hud_pieces(pieces: Vec<HudPiece>) {
    /// how long a new piece waits before it fades in: the picture there is
    /// was drawn for the last layout, its backdrops not left out for this one.
    const WAITS: std::time::Duration = std::time::Duration::from_millis(40);
    let mut held = HUD_PIECES.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    // a page that comes in as a whole has no pieces fading or gliding in by
    // themselves
    let whole = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).1.is_some();
    let now = crate::hud::now();
    let before = now.checked_sub(std::time::Duration::from_secs(1)).filter(|_| whole).unwrap_or(now);
    *held = pieces_since(&held, pieces, now, before, if whole { before } else { now + WAITS });
}

/// [MIKADO] HUD: the first sign of another screen, laid out in these pieces
/// once it is sure: the ones it doesn't have go at once, for the picture they
/// are cut from is that screen's already. false when none are left, for the
/// whole bottom screen not to show instead.
#[must_use]
pub fn keep_hud_pieces(next: &[HudPiece]) -> bool {
    let mut held = HUD_PIECES.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    held.retain(|shown| next.iter().any(|piece| shown.still(piece)));
    !held.is_empty()
}

/// [MIKADO] HUD: one of the game's pages giving way to another that is laid
/// out differently. what tells the next one apart takes a few of its
/// pictures, and taking the top screen apart one more, so meanwhile the
/// window keeps what it showed last (Held), until the next one is laid out
/// (Laid) and its parts are there, and then fades over to it.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Turn {
    Held(std::time::Instant),
    Laid(std::time::Instant),
    Fading(std::time::Instant),
}

/// how many turns there were, and the one going on.
static TURN: std::sync::Mutex<(u32, Option<Turn>)> = std::sync::Mutex::new((0, None));
static KEEPS_PAGES: AtomicBool = AtomicBool::new(false);

/// whether the window's pictures are kept, for a page to hold.
pub fn keep_pages(keep: bool) {
    KEEPS_PAGES.store(keep, Ordering::Relaxed);
}

/// [MIKADO] HUD: the first sign of another page: the window keeps its last
/// picture until turn_page.
pub fn hold_page() {
    let mut turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if KEEPS_PAGES.load(Ordering::Relaxed) && !matches!(turn.1, Some(Turn::Held(_))) {
        *turn = (turn.0.wrapping_add(1), Some(Turn::Held(crate::hud::now())));
    }
}

/// [MIKADO] HUD: the next page is laid out, or it was none after all.
pub fn turn_page() {
    let mut turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(Turn::Held(_)) = turn.1 {
        turn.1 = Some(Turn::Laid(crate::hud::now()));
    }
}

/// how many turns there were, and how much of the old page shows now, none
/// between them. ready is whether the next page can be drawn as laid out.
fn turning((turns, turn): &mut (u32, Option<Turn>), now: std::time::Instant, ready: bool) -> (u32, Option<f32>) {
    /// seconds a page is kept at most while nothing tells the next one apart,
    /// one is waited for, and the old one takes to fade.
    const HELD: f32 = 0.4;
    const WAITED: f32 = 0.15;
    const FADE: f32 = 0.13;
    let since = |start: std::time::Instant| now.saturating_duration_since(start).as_secs_f32();
    if matches!(*turn, Some(Turn::Held(start)) if since(start) > HELD) {
        *turn = Some(Turn::Laid(now));
    }
    if matches!(*turn, Some(Turn::Laid(start)) if ready || since(start) > WAITED) {
        *turn = Some(Turn::Fading(now));
    }
    let left = match *turn {
        None => None,
        Some(Turn::Held(_) | Turn::Laid(_)) => Some(1.0),
        Some(Turn::Fading(start)) => Some(1.0 - since(start) / FADE).filter(|&left| left > 0.0),
    };
    if left.is_none() {
        *turn = None;
    }
    (*turns, left.map(|left| left * left * (3.0 - 2.0 * left)))
}

/// what the presenter shows of the old page, see turning.
pub(crate) fn page_turning() -> (u32, Option<f32>) {
    let ready = hud_scene().is_none() || part_screens().is_some();
    turning(&mut TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner()), crate::hud::now(), ready)
}

/// whether the presenter keeps its picture.
pub(crate) fn keeps_pages() -> bool {
    KEEPS_PAGES.load(Ordering::Relaxed)
}

/// [MIKADO] HUD: the pieces drawn now, for F12's report.
pub fn current_hud_pieces() -> Vec<HudPiece> {
    HUD_PIECES.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).iter().map(|shown| shown.piece).collect()
}

/// [MIKADO] HUD: the new pieces: a piece the layout had already, its part,
/// size and layer the same, keeps its time, so it stays as it is while the
/// layout changes round it (the party's panels while a battle's commands
/// come and go), or glides from this moment before now on to where it is put;
/// only the new ones fade in, from the moment they come. pieces that go just
/// go: the picture they were cut from is already the next screen's, so fading
/// them out would show that instead.
fn pieces_since(held: &[ShownPiece], pieces: Vec<HudPiece>, now: std::time::Instant, before: std::time::Instant, comes: std::time::Instant) -> Vec<ShownPiece> {
    /// how far a choice slides in, in the top screen's pixels.
    const COMES: f32 = 60.0;
    pieces
        .into_iter()
        .map(|piece| match held.iter().find(|shown| shown.still(&piece)) {
            Some(shown) if shown.piece == piece => *shown,
            Some(shown) => ShownPiece { piece, since: shown.since.min(before), from: shown.at(now).0.offset, moved: before },
            // a choice comes in from the screen's side it lies at
            None => ShownPiece { piece, since: comes, from: [piece.offset[0] + if piece.rows { COMES * (piece.align[0] - 0.5).signum() } else { 0.0 }, piece.offset[1]], moved: if piece.rows { comes } else { before } },
        })
        .collect()
}

/// [MIKADO] HUD: how far a piece has faded in these many seconds after it
/// came, 0 to 1 over a few frames.
fn piece_fade(seconds: f32) -> f32 {
    const FADE: f32 = 0.18;
    (seconds / FADE).clamp(0.0, 1.0)
}

/// [MIKADO] HUD: the bottom screen with what covers it, which floating
/// pieces are drawn from, see hud::set_float.
/// what is drawn over the split, when the bottom screen splits.
static FLOAT_SCREEN: std::sync::Mutex<(Option<GpuScreen>, Option<GpuScreen>)> = std::sync::Mutex::new((None, None));

pub(crate) fn set_float_screen(screen: Option<GpuScreen>) {
    set_float_screens(screen, None);
}

pub(crate) fn set_float_screens(under: Option<GpuScreen>, over: Option<GpuScreen>) {
    *FLOAT_SCREEN.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = (under, over);
}

/// how the bottom screen's pieces fade with it: the veil over them, see
/// hud::Veil, and how much of them shows.
static FLOAT_VEIL: std::sync::Mutex<(crate::hud::Veil, f32)> = std::sync::Mutex::new(([0.0; 4], 1.0));

/// what fades the bottom screen's picture, and what fades the top one's.
#[cfg_attr(not(feature = "vulkan"), allow(dead_code))]
pub(crate) fn set_float_veil(bottom: crate::hud::Veil, top: crate::hud::Veil) {
    *FLOAT_VEIL.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = piece_veil(bottom, top);
}

#[cfg_attr(not(feature = "vulkan"), allow(dead_code))]
pub(crate) fn float_veil() -> (crate::hud::Veil, f32) {
    *FLOAT_VEIL.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// the pieces darken with the top screen they lie over, as the game fades both
/// at once. by what the bottom screen alone is darker they fade out, rather
/// than stand there black over a scene that still shows.
#[cfg_attr(not(feature = "vulkan"), allow(dead_code))]
fn piece_veil(bottom: crate::hud::Veil, top: crate::hud::Veil) -> (crate::hud::Veil, f32) {
    let [red, green, blue, strong] = bottom;
    if strong <= top[3] {
        return (bottom, 1.0);
    }
    ([red, green, blue, top[3]], (1.0 - strong) / (1.0 - top[3]))
}

/// what is drawn over the bottom screen's split, while its pieces float
/// and it splits.
pub fn float_over() -> Option<GpuScreen> {
    if !crate::hud::floating() {
        return None;
    }
    FLOAT_SCREEN.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).1
}

/// the picture floating pieces are drawn from, while they float.
pub fn float_screen() -> Option<GpuScreen> {
    if !crate::hud::floating() {
        return None;
    }
    FLOAT_SCREEN.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).0
}

/// the pieces, each with how far it has faded in.
fn hud_pieces() -> Vec<(HudPiece, f32)> {
    let held = HUD_PIECES.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let now = crate::hud::now();
    held.iter().map(|shown| shown.at(now)).collect()
}

/// [MIKADO] HUD: where pieces go over the top screen's place, each with
/// the part of its picture it shows as fractions of it.
pub fn piece_places(top: Viewport, top_w: f32, pieces: &[HudPiece]) -> Vec<(Viewport, [f32; 4])> {
    let k = top.height / 240.0;
    let _ = top_w;
    pieces
        .iter()
        .map(|piece| {
            let [x, y, width, height] = piece.src;
            let [across, down] = piece.source.size();
            let part = [x / across, y / down, width / across, height / down];
            if piece.wide || piece.band {
                let (from, over) = if piece.band { (0.0, 1.0) } else { (part[0], part[2]) };
                let viewport = Viewport {
                    x: top.x + from * top.width + piece.offset[0] * k,
                    y: top.y + part[1] * top.height + piece.offset[1] * k,
                    width: over * top.width,
                    height: part[3] * top.height,
                };
                return (viewport, part);
            }
            let fit = if piece.narrow { (top.width / (top.height * 16.0 / 9.0)).min(1.0) } else { 1.0 };
            let (w, h) = (width * piece.scale * fit * k, height * piece.scale * fit * k);
            let viewport = Viewport {
                x: top.x + piece.align[0] * (top.width - w) + piece.offset[0] * fit * k,
                y: top.y + piece.align[1] * (top.height - h) + piece.offset[1] * k,
                width: w,
                height: h,
            };
            (viewport, part)
        })
        .collect()
}

/// [MIKADO] HUD: a piece where it goes in a window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlacedPiece {
    pub place: Viewport,
    /// the part of its picture it shows, as fractions of it: left, top,
    /// width, height.
    pub part: [f32; 4],
    /// how far it has faded in, 0 to 1.
    pub fade: f32,
    /// the piece, its part as it is cut down to what it fits.
    pub piece: HudPiece,
}

/// [MIKADO] HUD: the bottom screen's pieces' places in a window, for the
/// touch screen's mouse; none outside the HUD layout or without pieces.
pub fn hud_piece_places(window_width: u32, window_height: u32, arrangement: ScreenLayout, orientation: ScreenOrientation, top_w: f32, integer: bool) -> Vec<(Viewport, [f32; 4])> {
    hud_pieces_placed(window_width, window_height, arrangement, orientation, top_w, integer)
        .into_iter()
        .filter(|placed| placed.piece.source == PieceSource::Bottom)
        .map(|placed| (placed.place, placed.part))
        .collect()
}

/// every piece where it goes, for the presenters.
fn hud_pieces_placed(window_width: u32, window_height: u32, arrangement: ScreenLayout, orientation: ScreenOrientation, top_w: f32, integer: bool) -> Vec<PlacedPiece> {
    if arrangement != ScreenLayout::Hud || orientation != ScreenOrientation::North || hud_split() {
        return Vec::new();
    }
    let pieces = hud_pieces();
    if pieces.is_empty() || overlay_hidden() {
        return Vec::new();
    }
    let cells = FLOAT_CELLS.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clone();
    let hud = (hud_expanded().then(hud_panel), hud_map());
    let (top, _) = layout_with(window_width, window_height, arrangement, orientation, top_w, integer, small_screen(), overlay_hidden(), hud);
    let Some(top) = top else { return Vec::new() };
    pieces_placed(top, top_w, &pieces, cells.as_deref(), crate::hud::choice())
}

/// [MIKADO] HUD: where pieces, each with how far it has faded in, go over
/// the top screen's place, with the part each shows, its layer, whether it
/// has a plate and its fade: fitted ones cut down to what is over the split
/// in these covered cells, a choice to make to its rows, or left out (with
/// none known, or none there). shared with hudatlas, which has no presenter.
pub fn pieces_placed(top: Viewport, top_w: f32, pieces: &[(HudPiece, f32)], cells: Option<&[u32]>, choice: Option<Choice>) -> Vec<PlacedPiece> {
    let (shown, fades): (Vec<HudPiece>, Vec<f32>) = pieces
        .iter()
        .flat_map(|&(piece, fade)| {
            let cut = match (piece.rows, piece.fit) {
                (true, _) => choice.map_or(Vec::new(), |choice| bars(piece, choice)),
                (_, true) => cells.and_then(|cells| fitted_beside(cells, piece, pieces)).map(|src| HudPiece { src, ..piece }).into_iter().collect(),
                _ => vec![under_a_list(piece, pieces, cells)],
            };
            cut.into_iter().map(move |piece| (piece, fade))
        })
        .unzip();
    piece_places(top, top_w, &shown).into_iter().zip(shown.iter().zip(fades)).map(|((place, part), (&piece, fade))| PlacedPiece { place, part, fade, piece }).collect()
}

/// [MIKADO] HUD: a choice to make as bars of their own, one under the other
/// from the piece's place on, each coming in from the screen's side it lies at
/// and fading out at its other end, the way the game draws its bars on the top
/// screen; the chosen one's goes a little further.
fn bars(piece: HudPiece, choice: Choice) -> Vec<HudPiece> {
    /// how far apart its rows are, how high the bar under the chosen one is,
    /// and how far above the words it starts, all in the console's pixels.
    const APART: f32 = 27.0;
    const HIGH: f32 = 25.0;
    const ABOVE: f32 = 6.0;
    /// how far a bar goes on past the words and the arrow at the chosen one,
    /// which starts so far left of them, at the screen's side; at the other
    /// end before it fades, how far that takes, and how much further the
    /// chosen one's goes.
    const ARROW: f32 = 23.0;
    const SIDE: f32 = 14.0;
    const PAST: f32 = 6.0;
    const FADES: f32 = 44.0;
    const FURTHER: f32 = 14.0;
    let [x, _, width, _] = piece.src;
    let from_right = piece.align[0] > 0.5;
    let [words, top, wide, high] = choice.words;
    let rows = (((high - 15.0) / APART).round().max(0.0) as usize + 1).min(8);
    let first = top - ABOVE;
    let whole = rows as f32 * APART - (APART - HIGH);
    (0..rows)
        .map(|row| {
            let below = row as f32 * APART;
            let chosen = choice.chosen.is_some_and(|bar| (bar - first - below).abs() < APART / 2.0);
            let end = PAST + FADES + if chosen { FURTHER } else { 0.0 };
            let (before, after) = if from_right { (end, SIDE) } else { (SIDE, end) };
            let left = (words - ARROW - before).max(x);
            let right = (words + wide + after).min(x + width);
            let soft = if from_right { -FADES.min(words - ARROW - PAST - left) } else { FADES };
            // where it goes among all of them, which is what the piece places
            let down = (below - piece.align[1] * (whole - HIGH)) * piece.scale;
            HudPiece { src: [left, first + below, right - left, HIGH], offset: [piece.offset[0], piece.offset[1] + down], soft, ..piece }
        })
        .collect()
}

/// [MIKADO] HUD: which cells of 2 by 2 of the bottom screen's pixels what
/// is over its split covers, a bit each, 160 across and 120 down, while it
/// splits.
static FLOAT_CELLS: std::sync::Mutex<Option<Vec<u32>>> = std::sync::Mutex::new(None);

pub(crate) fn set_float_cells(cells: Option<Vec<u32>>) {
    *FLOAT_CELLS.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = cells;
}

/// the part of a piece's part the covered cells take, with a pixel to
/// spare round it, or none with none covered there.
pub fn fitted(cells: &[u32], src: [f32; 4]) -> Option<[f32; 4]> {
    let [x, y, width, height] = src;
    let covered = |cx: u32, cy: u32| {
        let cell = (cy * 160 + cx) as usize;
        cells.get(cell >> 5).is_some_and(|word| word & (1 << (cell & 31)) != 0)
    };
    let (left, top) = ((x / 2.0).floor().max(0.0) as u32, (y / 2.0).floor().max(0.0) as u32);
    let (right, bottom) = (((x + width) / 2.0).ceil().min(160.0) as u32, ((y + height) / 2.0).ceil().min(120.0) as u32);
    let mut found: Option<[u32; 4]> = None;
    for cy in top..bottom {
        for cx in left..right {
            if covered(cx, cy) {
                let box_ = found.get_or_insert([cx, cy, cx, cy]);
                *box_ = [box_[0].min(cx), box_[1].min(cy), box_[2].max(cx), box_[3].max(cy)];
            }
        }
    }
    let [x0, y0, x1, y1] = found?;
    let (x0, y0) = ((x0 as f32 * 2.0 - 1.0).max(x), (y0 as f32 * 2.0 - 1.0).max(y));
    let (x1, y1) = ((x1 as f32 * 2.0 + 3.0).min(x + width), (y1 as f32 * 2.0 + 3.0).min(y + height));
    Some([x0, y0, x1 - x0, y1 - y0])
}

/// how far down a fitted piece's part is its own, before that of a piece
/// below it in the same layer begins.
fn own_part(piece: HudPiece, pieces: &[(HudPiece, f32)]) -> f32 {
    let [_, y, _, height] = piece.src;
    let below = pieces.iter().map(|(other, _)| other).filter(|other| !other.fit && !other.rows && other.layer == piece.layer);
    below.map(|other| other.src[1]).filter(|&top| top > y && top < y + height).fold(y + height, f32::min)
}

/// what a fitted piece takes: what the two share is its own only when what is
/// drawn in its part goes on into that (a list of six rows, down to the
/// commands), not when only something of the other's stands up into it (the
/// chosen command, which swells).
fn fitted_beside(cells: &[u32], piece: HudPiece, pieces: &[(HudPiece, f32)]) -> Option<[f32; 4]> {
    let [x, y, width, height] = piece.src;
    let ends = own_part(piece, pieces);
    let own = fitted(cells, [x, y, width, ends - y])?;
    let goes_on = ends < y + height && own[1] + own[3] >= ends;
    if goes_on { fitted(cells, piece.src) } else { Some(own) }
}

/// a piece without what a fitted one above it takes of its part.
fn under_a_list(piece: HudPiece, pieces: &[(HudPiece, f32)], cells: Option<&[u32]>) -> HudPiece {
    let [x, y, width, height] = piece.src;
    let lists = pieces.iter().map(|&(list, _)| list).filter(|list| list.fit && list.layer == piece.layer && list.src[1] < y && list.src[1] + list.src[3] > y);
    let taken = lists.filter_map(|list| cells.and_then(|cells| fitted_beside(cells, list, pieces)).filter(|src| src[1] + src[3] > y).map(|_| list.src[1] + list.src[3]));
    let top = taken.fold(y, f32::max).min(y + height);
    if top == y {
        return piece;
    }
    // it stays where it is: only its head goes
    let down = (top - y) * (1.0 - piece.align[1]) * piece.scale;
    HudPiece { src: [x, top, width, y + height - top], offset: [piece.offset[0], piece.offset[1] + down], ..piece }
}

/// [MIKADO] HUD: sets the minimap's part of the bottom screen, x and y from
/// its top left and the size, in the console's pixels, kept inside it.
pub fn set_hud_map(x: u32, y: u32, width: u32, height: u32) {
    // at least 16 pixels each way, so the corner can't start nearer the edge
    let x = x.min(304);
    let y = y.min(224);
    let width = width.clamp(16, 320 - x);
    let height = height.clamp(16, 240 - y);
    for (slot, value) in HUD_MAP.iter().zip([x, y, width, height]) {
        slot.store(value, Ordering::Relaxed);
    }
}

/// [MIKADO] HUD: shows the whole bottom screen, or the minimap again.
/// [MIKADO] HUD: the two screens side by side, each whole, for the
/// screens where both carry what's needed (the Cathedral of Shadows).
static HUD_SPLIT: AtomicBool = AtomicBool::new(false);

pub fn set_hud_split(split: bool) {
    HUD_SPLIT.store(split, Ordering::Relaxed);
}

pub fn hud_split() -> bool {
    HUD_SPLIT.load(Ordering::Relaxed)
}

pub fn set_hud_expanded(expanded: bool) {
    HUD_EXPANDED.store(expanded, Ordering::Relaxed);
}

pub fn hud_expanded() -> bool {
    HUD_EXPANDED.load(Ordering::Relaxed)
}

/// [MIKADO] HUD: the minimap's part of the bottom screen, as fractions of
/// it: left, top, width, height.
fn hud_map() -> [f32; 4] {
    let [x, y, width, height] = HUD_MAP.each_ref().map(|slot| slot.load(Ordering::Relaxed) as f32);
    [x / 320.0, y / 240.0, width / 320.0, height / 240.0]
}

/// [MIKADO] HUD: the part of the bottom screen a layout shows, as fractions
/// of it, left, top, width, height: the minimap's in the HUD layout unless
/// expanded, all of it otherwise. the presenters draw only that part, and
/// the touch screen's mouse lands in it.
pub fn bottom_crop(arrangement: ScreenLayout) -> [f32; 4] {
    if arrangement == ScreenLayout::Hud && !hud_expanded() {
        hud_map()
    } else {
        [0.0, 0.0, 1.0, 1.0]
    }
}

/// [MIKADO] T030: where the small bottom screen of LargeTop and Overlay goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SmallPlace {
    TopLeft,
    TopRight,
    MiddleRight,
    BottomLeft,
    #[default]
    BottomRight,
}

impl SmallPlace {
    const ALL: [SmallPlace; 5] =
        [SmallPlace::TopLeft, SmallPlace::TopRight, SmallPlace::MiddleRight, SmallPlace::BottomLeft, SmallPlace::BottomRight];

    fn left(self) -> bool {
        matches!(self, SmallPlace::TopLeft | SmallPlace::BottomLeft)
    }

    /// 0 at the top, 0.5 in the middle, 1 at the bottom.
    fn down(self) -> f32 {
        match self {
            SmallPlace::TopLeft | SmallPlace::TopRight => 0.0,
            SmallPlace::MiddleRight => 0.5,
            SmallPlace::BottomLeft | SmallPlace::BottomRight => 1.0,
        }
    }
}

/// [MIKADO] T030: the small bottom screen's size, in percent of the
/// console's, and place, shared by everything that lays the screens out, the
/// presenters and the touch screen's mouse alike. 50 % at the lower right is
/// the layout Zakuro had.
static SMALL_PERCENT: AtomicU32 = AtomicU32::new(50);
static SMALL_PLACE: AtomicU8 = AtomicU8::new(4);
static OVERLAY_HIDDEN: AtomicBool = AtomicBool::new(false);

/// [MIKADO] T030: sets the small bottom screen's size, 15 to 100 % of the
/// console's, and place.
pub fn set_small_screen(percent: u32, place: SmallPlace) {
    SMALL_PERCENT.store(percent.clamp(15, 100), Ordering::Relaxed);
    let index = SmallPlace::ALL.iter().position(|&p| p == place).unwrap_or(4);
    SMALL_PLACE.store(index as u8, Ordering::Relaxed);
}

/// [MIKADO] T030: hides or shows the bottom screen of the Overlay layout.
pub fn set_overlay_hidden(hidden: bool) {
    OVERLAY_HIDDEN.store(hidden, Ordering::Relaxed);
}

pub fn overlay_hidden() -> bool {
    OVERLAY_HIDDEN.load(Ordering::Relaxed)
}

fn small_screen() -> (f32, SmallPlace) {
    let place = SmallPlace::ALL.get(SMALL_PLACE.load(Ordering::Relaxed) as usize).copied().unwrap_or_default();
    (SMALL_PERCENT.load(Ordering::Relaxed) as f32 / 100.0, place)
}

/// the Orientation of both screens. north is up
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ScreenOrientation {
    #[default]
    North,
    East,
    South,
    West,
}

impl ScreenOrientation {
    pub fn is_portrait(&self) -> bool {
        *self == Self::East || *self == Self::West
    }

    /// clockwise rotation in degrees
    pub(crate) fn clockwise_angle(&self) -> i32 {
        match self {
            ScreenOrientation::North => 0,
            ScreenOrientation::East => 90,
            ScreenOrientation::South => 180,
            ScreenOrientation::West => 270,
        }
    }
}

/// how the screens' pixels are drawn when scaled to the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ScreenFilter {
    /// blended between pixels.
    #[default]
    Smooth,
    /// whole pixels kept sharp and blended only where two meet, so that a
    /// screen scaled by an odd amount stays crisp without stairs.
    Sharp,
    /// every pixel a square of the nearest one.
    Pixels,
}

impl ScreenFilter {
    /// the number the present shaders know it by.
    pub(crate) fn mode(self) -> i32 {
        match self {
            ScreenFilter::Smooth => 0,
            ScreenFilter::Pixels => 1,
            ScreenFilter::Sharp => 2,
        }
    }
}

impl ScreenLayout {
    /// the size the screens take up together at the console's resolution,
    /// with the top screen top_width wide.
    pub fn size(self, top_width: f32) -> (u32, u32) {
        let (width, height) = self.size_f(top_width);
        (width.ceil() as u32, height as u32)
    }

    fn size_f(self, top_width: f32) -> (f32, f32) {
        self.size_with(top_width, small_screen().0)
    }

    /// [MIKADO] T030: the size with the small screen small times the console's
    fn size_with(self, top_width: f32, small: f32) -> (f32, f32) {
        match self {
            ScreenLayout::Stacked => (top_width.max(320.0), 480.0),
            ScreenLayout::SideBySide => (top_width + 320.0, 240.0),
            ScreenLayout::TopOnly => (top_width, 240.0),
            ScreenLayout::BottomOnly => (320.0, 240.0),
            // [MIKADO] T030: the small screen's size is set
            ScreenLayout::LargeTop => (top_width + 320.0 * small, 240.0),
            ScreenLayout::Overlay => (top_width, 240.0),
            ScreenLayout::Hud => (top_width, 240.0),
        }
    }
}

/// the top screen's width at the console's resolution, its own shape. a
/// wider one shows a game that a widescreen code makes draw a wider scene
/// into the same 400x240.
pub const TOP_WIDTH: f32 = 400.0;


/// works out where the screens go inside a window, keeping the 3DS's
/// aspect ratio, or the top screen top_w wide, rotating and centring them, scaled by
/// a whole number when integer asks and the window has room. a screen that
/// does not show has no place.
pub fn layout(window_width: u32, window_height: u32, arrangement: ScreenLayout, orientation: ScreenOrientation, top_w: f32, integer: bool) -> (Option<Viewport>, Option<Viewport>) {
    let hud = (hud_expanded().then(hud_panel), hud_map());
    // [MIKADO] HUD: side by side while both screens carry what's needed
    let shown = if arrangement == ScreenLayout::Hud && hud_split() { ScreenLayout::SideBySide } else { arrangement };
    let (top, bottom) = layout_with(window_width, window_height, shown, orientation, top_w, integer, small_screen(), overlay_hidden(), hud);
    // [MIKADO] HUD: in pieces, the bottom screen has no place of its own
    if !hud_pieces_placed(window_width, window_height, arrangement, orientation, top_w, integer).is_empty() {
        return (top, None);
    }
    (top, bottom)
}

/// [MIKADO] T030: layout with the small screen's size and place, and whether
/// the overlay's is hidden, given rather than shared.
/// [MIKADO] HUD: and the HUD's panel size (with the whole bottom screen
/// shown) and minimap part; nothing shared is read, so hudatlas lays screens
/// out with it too (the HUD's side by side screens come in as SideBySide).
#[allow(clippy::too_many_arguments)]
pub fn layout_with(
    window_width: u32,
    window_height: u32,
    arrangement: ScreenLayout,
    orientation: ScreenOrientation,
    top_w: f32,
    integer: bool,
    (small, place): (f32, SmallPlace),
    hidden: bool,
    (panel, map): (Option<f32>, [f32; 4]),
) -> (Option<Viewport>, Option<Viewport>) {
    let (layout_width, layout_height) = arrangement.size_with(top_w, small);
    let (total_width, total_height) = if matches!(orientation, ScreenOrientation::East | ScreenOrientation::West) {
        (layout_height, layout_width)
    } else {
        (layout_width, layout_height)
    };

    let mut scale = (window_width as f32 / total_width).min(window_height as f32 / total_height);
    if integer && scale >= 1.0 {
        scale = scale.floor();
    }

    // [MIKADO] T030: the small screen on the left moves the big one right
    let top_x = if arrangement == ScreenLayout::LargeTop && place.left() { 320.0 * small * scale } else { 0.0 };
    let top = (arrangement != ScreenLayout::BottomOnly).then_some(Viewport {
        x: top_x,
        y: 0.0,
        width: top_w * scale,
        height: 240.0 * scale,
    });
    let bottom = match arrangement {
        // the bottom screen is narrower, so it is centered under the top one.
        ScreenLayout::Stacked => Some(Viewport {
            x: (layout_width - 320.0) / 2.0 * scale,
            y: 240.0 * scale,
            width: 320.0 * scale,
            height: 240.0 * scale,
        }),
        ScreenLayout::SideBySide => Some(Viewport {
            x: top_w * scale,
            y: 0.0,
            width: 320.0 * scale,
            height: 240.0 * scale,
        }),
        ScreenLayout::LargeTop => {
            // [MIKADO] T030: the set part of the top screen's scale, a whole
            // number of it when the screens are scaled by whole numbers, on
            // the side and at the height set
            let part = small * scale;
            let part = if integer && part >= 1.0 { part.floor() } else { part };
            Some(Viewport {
                x: if place.left() { 0.0 } else { top_w * scale },
                y: (240.0 * scale - 240.0 * part) * place.down(),
                width: 320.0 * part,
                height: 240.0 * part,
            })
        }
        // [MIKADO] T030: over a corner of the top screen, a little in from
        // its edges, or nowhere while hidden
        ScreenLayout::Overlay if hidden => None,
        ScreenLayout::Overlay => {
            let part = small * scale;
            let part = if integer && part >= 1.0 { part.floor() } else { part };
            let (width, height) = (320.0 * part, 240.0 * part);
            let margin = (8.0 * scale).min(top_w * scale - width).max(0.0);
            let free_y = (240.0 * scale - height - 2.0 * margin).max(0.0);
            Some(Viewport {
                x: if place.left() { margin } else { top_w * scale - width - margin },
                y: margin + free_y * place.down(),
                width,
                height,
            })
        }
        // [MIKADO] HUD: the whole bottom screen, as a panel over the corner
        // set, big enough to read and use, for battles, menus and choices
        // [MIKADO] HUD: hidden while the bottom screen shows nothing
        ScreenLayout::Hud if hidden => None,
        ScreenLayout::Hud if panel.is_some() => {
            let part = panel.unwrap_or(1.0) * scale;
            let part = if integer && part >= 1.0 { part.floor() } else { part };
            let fit = (top_w * scale / (320.0 * part)).min(240.0 * scale / (240.0 * part)).min(1.0);
            let (width, height) = (320.0 * part * fit, 240.0 * part * fit);
            let margin = (8.0 * scale).min(top_w * scale - width).max(0.0);
            let free_y = (240.0 * scale - height - 2.0 * margin).max(0.0);
            Some(Viewport {
                x: if place.left() { margin } else { top_w * scale - width - margin },
                y: margin + free_y * place.down(),
                width,
                height,
            })
        }
        // [MIKADO] HUD: the minimap, the map's part of the bottom screen at
        // the small screen's scale, over the corner set as in Overlay
        ScreenLayout::Hud => {
            let part = small * scale;
            let part = if integer && part >= 1.0 { part.floor() } else { part };
            let (width, height) = (320.0 * map[2] * part, 240.0 * map[3] * part);
            // never bigger than the top screen
            let fit = (top_w * scale / width).min(240.0 * scale / height).min(1.0);
            let (width, height) = (width * fit, height * fit);
            let margin = (8.0 * scale).min(top_w * scale - width).max(0.0);
            let free_y = (240.0 * scale - height - 2.0 * margin).max(0.0);
            Some(Viewport {
                x: if place.left() { margin } else { top_w * scale - width - margin },
                y: margin + free_y * place.down(),
                width,
                height,
            })
        }
        ScreenLayout::TopOnly => None,
        ScreenLayout::BottomOnly => Some(Viewport {
            x: 0.0,
            y: 0.0,
            width: 320.0 * scale,
            height: 240.0 * scale,
        }),
    };

    let canvas_width = layout_width * scale;
    let canvas_height = layout_height * scale;
    let rotate = |viewport: Viewport| {
        let Viewport { x, y, width, height } = viewport;
        let (x, y, width, height) = match orientation {
            ScreenOrientation::North => (x, y, width, height),
            ScreenOrientation::East => (canvas_height - y - height, x, height, width),
            ScreenOrientation::South => (canvas_width - x - width, canvas_height - y - height, width, height),
            ScreenOrientation::West => (y, canvas_width - x - width, height, width),
        };
        Viewport { x, y, width, height }
    };
    let (top, bottom) = (top.map(rotate), bottom.map(rotate));

    let mut offset_x = (window_width as f32 - total_width * scale) / 2.0;
    let mut offset_y = (window_height as f32 - total_height * scale) / 2.0;
    if integer {
        // whole pixels, or every texel would not get the same size
        offset_x = offset_x.floor();
        offset_y = offset_y.floor();
    }
    let offset = |viewport: Viewport| Viewport {
        x: offset_x + viewport.x,
        y: offset_y + viewport.y,
        ..viewport
    };
    (top.map(offset), bottom.map(offset))
}

/// how the top screen's two pictures, one for each eye, are shown when the
/// title draws in 3D.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StereoMode {
    /// the left eye's picture alone, as with the 3D slider down.
    #[default]
    Off,
    /// the eyes mixed into red for the left one and cyan for the right, for
    /// glasses of those colors.
    Anaglyph,
    /// each eye in its half of the window, for 3D TVs and headsets.
    SideBySide,
    /// the same squeezed to half width, which a 3D TV stretches back.
    HalfSideBySide,
    /// the eyes on alternate rows of the window, for passive 3D monitors.
    Interlaced,
}

/// the 3D a presenter shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Stereo {
    pub mode: StereoMode,
    /// the right eye's picture where the left one's goes, for viewing cross
    /// eyed, glasses worn the other way round or rows counted the other way.
    pub swap: bool,
}

/// which picture a place in the window shows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Shown {
    /// the top screen, as the left eye sees it.
    Top,
    /// the top screen as the right eye sees it.
    Right,
    Bottom,
    /// the top screen's two pictures mixed the way the stereo mode does.
    Both,
    /// [MIKADO] HUD: a piece of the bottom screen, or of the top one taken
    /// apart.
    Piece(PlacedPiece),
}

/// the screens a frame draws, where and from which picture. the 3D shows
/// when the title drew a picture for the right eye, side by side shows the
/// left one's twice otherwise, so a 3D TV keeps its halves.
pub fn place(window_width: u32, window_height: u32, arrangement: ScreenLayout, orientation: ScreenOrientation, top_width: f32, integer: bool, stereo: Stereo, right: bool) -> Vec<(Viewport, Shown)> {
    let screens = |(top, bottom): (Option<Viewport>, Option<Viewport>), eye: Shown| {
        top.map(|viewport| (viewport, eye)).into_iter().chain(bottom.map(|viewport| (viewport, Shown::Bottom)))
    };
    let (first, second) = match (right, stereo.swap) {
        (false, _) => (Shown::Top, Shown::Top),
        (true, false) => (Shown::Top, Shown::Right),
        (true, true) => (Shown::Right, Shown::Top),
    };
    // [MIKADO] HUD: the bottom screen's pieces, over the top screen
    let pieces = || {
        hud_pieces_placed(window_width, window_height, arrangement, orientation, top_width, integer).into_iter().map(|placed| (placed.place, Shown::Piece(placed)))
    };
    match stereo.mode {
        StereoMode::Off => screens(layout(window_width, window_height, arrangement, orientation, top_width, integer), Shown::Top).chain(pieces()).collect(),
        StereoMode::Anaglyph | StereoMode::Interlaced => {
            let top = if right { Shown::Both } else { Shown::Top };
            screens(layout(window_width, window_height, arrangement, orientation, top_width, integer), top).chain(pieces()).collect()
        }
        StereoMode::SideBySide => {
            // each half a window of its own
            let half = window_width / 2;
            let places = layout(half, window_height, arrangement, orientation, top_width, integer);
            let moved = |(viewport, shown): (Viewport, Shown)| (Viewport { x: viewport.x + half as f32, ..viewport }, shown);
            screens(places, first).chain(screens(places, second).map(moved)).collect()
        }
        StereoMode::HalfSideBySide => {
            // the whole window's places, squeezed into each half
            let places = layout(window_width, window_height, arrangement, orientation, top_width, integer);
            let half = window_width as f32 / 2.0;
            let squeezed = |by: f32| move |(viewport, shown): (Viewport, Shown)| {
                (Viewport { x: viewport.x / 2.0 + by, width: viewport.width / 2.0, ..viewport }, shown)
            };
            screens(places, first).map(squeezed(0.0)).chain(screens(places, second).map(squeezed(half))).collect()
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum PresentError {
    #[error("{0}")]
    Backend(String),
    #[error("the swapchain is out of date and was recreated")]
    OutOfDate,
}

pub trait Presenter {
    fn name(&self) -> &'static str;

    /// draws both screens into the window, and the overlay over them. right
    /// is the top screen's picture for the right eye, empty when the title
    /// draws no 3D or none is shown.
    fn present(
        &mut self,
        top: ScreenImage<'_>,
        bottom: ScreenImage<'_>,
        right: ScreenImage<'_>,
        overlay: &Overlay,
    ) -> Result<(), PresentError>;

    /// the window changed size.
    fn resize(&mut self, width: u32, height: u32);

    /// how the screens are arranged from the next frame on.
    fn set_layout(&mut self, arrangement: ScreenLayout);

    /// sets the orientation of both screens.
    fn set_orientation(&mut self, orientation: ScreenOrientation);

    /// how wide the top screen shows, TOP_WIDTH for the console's shape.
    fn set_top_width(&mut self, width: f32);

    /// how the screens are filtered, and whether they are scaled by whole
    /// numbers, from the next frame on.
    fn set_scaling(&mut self, filter: ScreenFilter, integer: bool);

    /// how the 3D shows from the next frame on.
    fn set_stereo(&mut self, stereo: Stereo);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fitted_piece_takes_what_is_drawn_in_its_part() {
        let mut cells = vec![0u32; 160 * 120 / 32];
        let mut cover = |x: u32, y: u32| {
            let cell = ((y / 2) * 160 + x / 2) as usize;
            cells[cell >> 5] |= 1 << (cell & 31);
        };
        // a list at the left, and something lower down, outside the part
        for y in (42..90).step_by(2) {
            for x in (0..164).step_by(2) {
                cover(x, y);
            }
        }
        cover(300, 200);
        let src = [0.0, 39.0, 320.0, 92.0];
        assert_eq!(fitted(&cells, src), Some([0.0, 41.0, 165.0, 50.0]), "the list with a pixel round it");
        assert_eq!(fitted(&vec![0; 600], src), None, "nothing there");
    }

    #[test]
    fn a_list_takes_the_head_of_the_commands_only_when_it_reaches_them() {
        let list = HudPiece { src: [0.0, 39.0, 320.0, 103.0], layer: 2, fit: true, ..HudPiece::default() };
        let commands = HudPiece { src: [0.0, 133.0, 320.0, 55.0], layer: 2, align: [1.0, 1.0], ..HudPiece::default() };
        let pieces = [(list, 1.0), (commands, 1.0)];
        let drawn = |rows: std::ops::Range<u32>| {
            let mut cells = vec![0u32; 160 * 120 / 32];
            // the rows, and the chosen command standing up a little
            for y in rows.chain(140..180) {
                let cell = ((y / 2) * 160 + 40) as usize;
                cells[cell >> 5] |= 1 << (cell & 31);
            }
            cells
        };
        let shows = |cells: &[u32]| (fitted_beside(cells, list, &pieces).map(|src| [src[1], src[1] + src[3]]), under_a_list(commands, &pieces, Some(cells)).src);
        assert_eq!(shows(&drawn(0..0)), (None, commands.src), "no list");
        assert_eq!(shows(&drawn(60..124)), (Some([59.0, 125.0]), commands.src), "a list of four");
        assert_eq!(shows(&drawn(42..142)), (Some([41.0, 142.0]), [0.0, 142.0, 320.0, 46.0]), "a list of six");
    }

    #[test]
    fn placed_pieces_keep_their_look_and_a_fitted_one_needs_its_cells() {
        let top = Viewport { x: 0.0, y: 0.0, width: 1280.0, height: 720.0 };
        let panel = HudPiece { src: [0.0, 0.0, 80.0, 40.0], scale: 1.0, layer: 1, plate: true, ..HudPiece::default() };
        let list = HudPiece { src: [0.0, 39.0, 320.0, 92.0], layer: 2, fit: true, plate: false, ..panel };
        let mut cells = vec![0u32; 160 * 120 / 32];
        let cell = 25 * 160 + 3;
        cells[cell >> 5] |= 1 << (cell & 31);
        let placed = pieces_placed(top, TOP_WIDTH, &[(panel, 1.0), (list, 0.5)], Some(&cells), None);
        assert_eq!(placed.len(), 2);
        assert_eq!((placed[0].piece.layer, placed[0].piece.plate, placed[0].fade), (1, true, 1.0));
        assert_eq!(placed[1].part, [5.0 / 320.0, 49.0 / 240.0, 4.0 / 320.0, 4.0 / 240.0], "cut down to its one cell");
        assert_eq!((placed[1].piece.layer, placed[1].fade), (2, 0.5));
        assert_eq!(pieces_placed(top, TOP_WIDTH, &[(panel, 1.0), (list, 1.0)], None, None).len(), 1, "no cells, no fitted piece");
        // a choice of three, its longest words 65 to 211 across, the second
        // one chosen
        let choice = HudPiece { src: [0.0, 42.0, 320.0, 124.0], align: [0.0, 1.0], offset: [0.0, -80.0], scale: 0.5, layer: 2, rows: true, ..HudPiece::default() };
        let three = Choice { words: [65.0, 69.0, 146.0, 69.0], chosen: Some(90.0) };
        let placed = pieces_placed(top, TOP_WIDTH, &[(choice, 1.0)], None, Some(three));
        let parts: Vec<[f32; 4]> = placed.iter().map(|placed| placed.piece.src).collect();
        assert_eq!(parts, [[28.0, 63.0, 233.0, 25.0], [28.0, 90.0, 247.0, 25.0], [28.0, 117.0, 233.0, 25.0]], "a bar each, the chosen one's longer");
        assert!(placed.iter().all(|placed| placed.piece.soft > 0.0));
        let k = top.height / 240.0;
        let tops: Vec<f32> = placed.iter().map(|placed| ((placed.place.y - top.y) / k * 100.0).round() / 100.0).collect();
        assert_eq!(tops, [120.5, 134.0, 147.5], "one under the other, the last one's end where the piece's is");
        let one = pieces_placed(top, TOP_WIDTH, &[(choice, 1.0)], None, Some(Choice { words: [65.0, 96.0, 30.0, 15.0], chosen: None }));
        assert_eq!((one.len(), one[0].piece.src[1]), (1, 90.0));
        // at the right they fade towards the left, their words still in line
        let right = HudPiece { align: [1.0, 1.0], ..choice };
        let placed = pieces_placed(top, TOP_WIDTH, &[(right, 1.0)], None, Some(Choice { words: [100.0, 69.0, 60.0, 69.0], ..three }));
        assert!(placed.iter().all(|placed| placed.piece.soft < 0.0 && placed.piece.src[0] + placed.piece.src[2] == 174.0));
        assert!(placed[1].piece.src[0] < placed[0].piece.src[0]);
        assert!(pieces_placed(top, TOP_WIDTH, &[(choice, 1.0)], None, None).is_empty(), "no words, no choice");
    }

    fn bounds(viewport: Viewport) -> (f32, f32, f32, f32) {
        (viewport.x, viewport.y, viewport.width, viewport.height)
    }

    #[test]
    fn layout_keeps_the_aspect_ratio_and_centers() {
        // a window exactly 400x480 needs no scaling or offset.
        let (top, bottom) = layout(400, 480, ScreenLayout::Stacked, ScreenOrientation::North, TOP_WIDTH, false);
        let (top, bottom) = (top.unwrap(), bottom.unwrap());
        assert_eq!(top.x, 0.0);
        assert_eq!(top.y, 0.0);
        assert_eq!(top.width, 400.0);
        assert_eq!(bottom.y, 240.0);
        assert_eq!(bottom.x, 40.0);
        assert_eq!(bottom.width, 320.0);

        // doubling both dimensions doubles the scale.
        let top = layout(800, 960, ScreenLayout::Stacked, ScreenOrientation::North, TOP_WIDTH, false).0.unwrap();
        assert_eq!(top.width, 800.0);
        assert_eq!(top.height, 480.0);

        // a window that is too wide letterboxes horizontally.
        let top = layout(1000, 480, ScreenLayout::Stacked, ScreenOrientation::North, TOP_WIDTH, false).0.unwrap();
        assert_eq!(top.width, 400.0);
        assert_eq!(top.x, 300.0);
    }

    #[test]
    fn the_other_layouts_place_the_screens_their_way() {
        // side by side, the bottom screen starts where the top one ends
        let (top, bottom) = layout(1440, 480, ScreenLayout::SideBySide, ScreenOrientation::North, TOP_WIDTH, false);
        let (top, bottom) = (top.unwrap(), bottom.unwrap());
        assert_eq!((top.x, top.y, top.width), (0.0, 0.0, 800.0));
        assert_eq!((bottom.x, bottom.y, bottom.width, bottom.height), (800.0, 0.0, 640.0, 480.0));

        // the top screen alone fills a window of its shape, and a taller
        // one centers it
        let (top, bottom) = layout(800, 960, ScreenLayout::TopOnly, ScreenOrientation::North, TOP_WIDTH, false);
        assert!(bottom.is_none());
        let top = top.unwrap();
        assert_eq!((top.x, top.y, top.width, top.height), (0.0, 240.0, 800.0, 480.0));

        // and so does the bottom screen alone, a wider window centering it
        let (top, bottom) = layout(800, 480, ScreenLayout::BottomOnly, ScreenOrientation::North, TOP_WIDTH, false);
        assert!(top.is_none());
        let bottom = bottom.unwrap();
        assert_eq!((bottom.x, bottom.y, bottom.width, bottom.height), (80.0, 0.0, 640.0, 480.0));
    }

    #[test]
    fn all_layouts_center_the_visible_screens() {
        for (arrangement, expected) in [
            (ScreenLayout::Stacked, (Some((100.0, 20.0, 800.0, 480.0)), Some((180.0, 500.0, 640.0, 480.0)))),
            (ScreenLayout::SideBySide, (Some((140.0, 380.0, 400.0, 240.0)), Some((540.0, 380.0, 320.0, 240.0)))),
            (ScreenLayout::LargeTop, (Some((220.0, 380.0, 400.0, 240.0)), Some((620.0, 500.0, 160.0, 120.0)))),
            (ScreenLayout::TopOnly, (Some((100.0, 260.0, 800.0, 480.0)), None)),
            (ScreenLayout::BottomOnly, (None, Some((20.0, 140.0, 960.0, 720.0)))),
        ] {
            let (top, bottom) = layout(1000, 1000, arrangement, ScreenOrientation::North, TOP_WIDTH, true);
            assert_eq!((top.map(bounds), bottom.map(bounds)), expected, "{arrangement:?}");
        }
    }

    #[test]
    fn the_large_top_screen_takes_most_of_the_window() {
        // the bottom screen at half size sits at the top one's lower right
        let (top, bottom) = layout(1120, 480, ScreenLayout::LargeTop, ScreenOrientation::North, TOP_WIDTH, false);
        let (top, bottom) = (top.unwrap(), bottom.unwrap());
        assert_eq!((top.x, top.y, top.width, top.height), (0.0, 0.0, 800.0, 480.0));
        assert_eq!((bottom.x, bottom.y, bottom.width, bottom.height), (800.0, 240.0, 320.0, 240.0));
    }

    /// a wider top screen fills a window of its shape, and the screens
    /// around it move over to make room.
    #[test]
    fn a_wider_top_screen_takes_its_shape() {
        let wide = 240.0 * 16.0 / 9.0;
        let (top, _) = layout(1920, 1080, ScreenLayout::TopOnly, ScreenOrientation::North, wide, false);
        let top = top.unwrap();
        assert_eq!((top.x, top.y, top.width.round(), top.height), (0.0, 0.0, 1920.0, 1080.0));

        // stacked, the bottom screen stays centered under it
        let (top, bottom) = layout(560, 480, ScreenLayout::Stacked, ScreenOrientation::North, 560.0, false);
        let (top, bottom) = (top.unwrap(), bottom.unwrap());
        assert_eq!((top.x, top.width), (0.0, 560.0));
        assert_eq!((bottom.x, bottom.width), (120.0, 320.0));

        // side by side, it starts where the top screen ends
        let (_, bottom) = layout(880, 240, ScreenLayout::SideBySide, ScreenOrientation::North, 560.0, false);
        assert_eq!(bottom.unwrap().x, 560.0);
        assert_eq!(ScreenLayout::TopOnly.size(wide), (427, 240));
    }

    /// the screens each stereo mode draws, from which picture and where.
    #[test]
    fn the_stereo_modes_place_the_eyes() {
        let on = |mode| Stereo { mode, swap: false };
        let shown = |places: &[(Viewport, Shown)]| places.iter().map(|(_, shown)| *shown).collect::<Vec<_>>();
        let at = |places: &[(Viewport, Shown)], index: usize| {
            let viewport = places[index].0;
            (viewport.x, viewport.y, viewport.width, viewport.height)
        };

        // off, or a title drawing no 3D, the screens as ever
        let off = place(400, 480, ScreenLayout::Stacked, ScreenOrientation::North, TOP_WIDTH, false, on(StereoMode::Off), true);
        assert_eq!(shown(&off), [Shown::Top, Shown::Bottom]);
        let flat = place(400, 480, ScreenLayout::Stacked, ScreenOrientation::North, TOP_WIDTH, false, on(StereoMode::Anaglyph), false);
        assert_eq!(shown(&flat), [Shown::Top, Shown::Bottom]);

        // red and cyan or rows, both pictures where the top screen goes
        let mixed = place(400, 480, ScreenLayout::Stacked, ScreenOrientation::North, TOP_WIDTH, false, on(StereoMode::Interlaced), true);
        assert_eq!(shown(&mixed), [Shown::Both, Shown::Bottom]);
        assert_eq!(at(&mixed, 0), (0.0, 0.0, 400.0, 240.0));

        // side by side, each half a window of its own
        let halves = place(800, 480, ScreenLayout::Stacked, ScreenOrientation::North, TOP_WIDTH, false, on(StereoMode::SideBySide), true);
        assert_eq!(shown(&halves), [Shown::Top, Shown::Bottom, Shown::Right, Shown::Bottom]);
        assert_eq!(at(&halves, 0), (0.0, 0.0, 400.0, 240.0));
        assert_eq!(at(&halves, 2), (400.0, 0.0, 400.0, 240.0));
        assert_eq!(at(&halves, 3), (440.0, 240.0, 320.0, 240.0));

        // squeezed, the whole window's places at half width in each half
        let squeezed = place(800, 480, ScreenLayout::Stacked, ScreenOrientation::North, TOP_WIDTH, false, on(StereoMode::HalfSideBySide), true);
        assert_eq!(shown(&squeezed), [Shown::Top, Shown::Bottom, Shown::Right, Shown::Bottom]);
        assert_eq!(at(&squeezed, 0), (100.0, 0.0, 200.0, 240.0));
        assert_eq!(at(&squeezed, 1), (120.0, 240.0, 160.0, 240.0));
        assert_eq!(at(&squeezed, 2), (500.0, 0.0, 200.0, 240.0));

        // swapped, the right eye on the left, and with no 3D drawn both
        // halves the left eye's
        let swapped = place(800, 480, ScreenLayout::Stacked, ScreenOrientation::North, TOP_WIDTH, false, Stereo { mode: StereoMode::SideBySide, swap: true }, true);
        assert_eq!(shown(&swapped), [Shown::Right, Shown::Bottom, Shown::Top, Shown::Bottom]);
        let flat = place(800, 480, ScreenLayout::TopOnly, ScreenOrientation::North, TOP_WIDTH, false, on(StereoMode::SideBySide), false);
        assert_eq!(shown(&flat), [Shown::Top, Shown::Top]);
    }

    #[test]
    fn the_screens_rotate_together() {
        use ScreenOrientation::{East, South, West};

        for (orientation, width, height, expected) in [
            (East, 240, 560, ((0.0, 0.0, 240.0, 400.0), (0.0, 400.0, 120.0, 160.0))),
            (South, 560, 240, ((160.0, 0.0, 400.0, 240.0), (0.0, 0.0, 160.0, 120.0))),
            (West, 240, 560, ((0.0, 160.0, 240.0, 400.0), (120.0, 0.0, 120.0, 160.0))),
        ] {
            let (top, bottom) = layout(width, height, ScreenLayout::LargeTop, orientation, TOP_WIDTH, false);
            assert_eq!((bounds(top.unwrap()), bounds(bottom.unwrap())), expected, "{orientation:?}");
        }
    }

    /// [MIKADO] T030: the overlay's bottom screen sits inside the top one,
    /// which fills the window, and hides on asking; the big top layout's
    /// small screen takes the size and side set.
    #[test]
    fn the_overlay_and_the_small_screen_settings() {
        let at = |w, h, arrangement, small, hidden| {
            layout_with(w, h, arrangement, ScreenOrientation::North, TOP_WIDTH, false, small, hidden, (None, [0.0, 0.0, 1.0, 1.0]))
        };
        let (top, bottom) = at(1600, 960, ScreenLayout::Overlay, (0.4, SmallPlace::BottomRight), false);
        assert_eq!(bounds(top.unwrap()), (0.0, 0.0, 1600.0, 960.0));
        // 40 % of 320x240 at 4x, 32 pixels in from the corner
        assert_eq!(bounds(bottom.unwrap()), (1600.0 - 512.0 - 32.0, 960.0 - 384.0 - 32.0, 512.0, 384.0));
        let (_, bottom) = at(1600, 960, ScreenLayout::Overlay, (0.4, SmallPlace::TopLeft), false);
        assert_eq!((bottom.unwrap().x, bottom.unwrap().y), (32.0, 32.0));
        assert!(at(1600, 960, ScreenLayout::Overlay, (0.4, SmallPlace::TopLeft), true).1.is_none());
        let (top, bottom) = at(1920, 960, ScreenLayout::LargeTop, (0.25, SmallPlace::BottomLeft), false);
        assert_eq!(bounds(top.unwrap()), (320.0, 0.0, 1600.0, 960.0));
        assert_eq!(bounds(bottom.unwrap()), (0.0, 720.0, 320.0, 240.0));
        // the default is the layout Zakuro had
        assert_eq!(small_screen(), (0.5, SmallPlace::BottomRight));
    }

    /// [MIKADO] HUD: the minimap is the map's part of the bottom screen at
    /// the small screen's scale in its corner; expanded, the whole bottom
    /// screen sits big in the middle; the top screen fills the window both
    /// ways.
    #[test]
    fn the_hud_minimap_and_expanded_bottom_screen() {
        let at = |panel, map| {
            layout_with(1600, 960, ScreenLayout::Hud, ScreenOrientation::North, TOP_WIDTH, false, (0.5, SmallPlace::TopRight), false, (panel, map))
        };
        // a 160x120 part of the bottom screen, at half of 4x
        let (top, map) = at(None, [0.25, 0.25, 0.5, 0.5]);
        assert_eq!(bounds(top.unwrap()), (0.0, 0.0, 1600.0, 960.0));
        assert_eq!(bounds(map.unwrap()), (1600.0 - 320.0 - 32.0, 32.0, 320.0, 240.0));
        // the whole bottom screen at 75 % of 4x, in the same corner
        let (top, whole) = at(Some(0.75), [0.25, 0.25, 0.5, 0.5]);
        assert_eq!(bounds(top.unwrap()), (0.0, 0.0, 1600.0, 960.0));
        assert_eq!(bounds(whole.unwrap()), (1600.0 - 960.0 - 32.0, 32.0, 960.0, 720.0));
        // a minimap bigger than the top screen shrinks to fit it
        let (_, map) = layout_with(1600, 960, ScreenLayout::Hud, ScreenOrientation::North, TOP_WIDTH, false, (1.0, SmallPlace::TopLeft), false, (None, [0.0, 0.0, 1.0, 1.0]));
        assert!(map.unwrap().height <= 960.0);
        // only the HUD crops, and not when expanded
        assert_eq!(bottom_crop(ScreenLayout::Overlay), [0.0, 0.0, 1.0, 1.0]);
    }

    /// [MIKADO] HUD: a piece keeps its shape at its scale of the top
    /// screen's, aligned and moved over it.
    #[test]
    fn pieces_go_where_they_are_aligned() {
        let top = Viewport { x: 0.0, y: 0.0, width: 1600.0, height: 960.0 };
        let right = HudPiece { src: [160.0, 0.0, 160.0, 120.0], align: [1.0, 0.0], offset: [-2.0, 4.0], scale: 0.5, ..HudPiece::default() };
        let centred = HudPiece { src: [0.0, 0.0, 320.0, 240.0], align: [0.5, 1.0], scale: 1.0, ..HudPiece::default() };
        let places = piece_places(top, TOP_WIDTH, &[right, centred]);
        // 4x the console's: 160x120 at half is 320x240
        assert_eq!(bounds(places[0].0), (1600.0 - 320.0 - 8.0, 16.0, 320.0, 240.0));
        assert_eq!(places[0].1, [0.5, 0.0, 0.5, 0.5]);
        assert_eq!(bounds(places[1].0), (160.0, 0.0, 1280.0, 960.0));
        // the top screen's own parts, out of its 400 by 240: a band where a
        // wider top screen shows it, and a card half its size at the right
        let wide = Viewport { x: 0.0, y: 0.0, width: 1920.0, height: 1080.0 };
        let band = HudPiece { source: PieceSource::Frame, src: [0.0, 0.0, 400.0, 24.0], scale: 1.0, wide: true, ..HudPiece::default() };
        let card = HudPiece { source: PieceSource::Top, src: [0.0, 0.0, 400.0, 240.0], align: [1.0, 0.0], scale: 0.5, ..HudPiece::default() };
        let places = piece_places(wide, 240.0 * 16.0 / 9.0, &[band, card]);
        assert_eq!(bounds(places[0].0), (0.0, 0.0, 1920.0, 108.0));
        assert_eq!(places[0].1, [0.0, 0.0, 1.0, 0.1]);
        assert_eq!(bounds(places[1].0), (1920.0 - 900.0, 0.0, 900.0, 540.0));
        let foot = HudPiece { source: PieceSource::Frame, src: [100.0, 216.0, 60.0, 24.0], scale: 1.0, band: true, ..HudPiece::default() };
        assert_eq!(bounds(piece_places(wide, 240.0 * 16.0 / 9.0, &[foot])[0].0), (0.0, 972.0, 1920.0, 108.0), "stretched across it all");
    }

    /// [MIKADO] HUD: two pieces side by side on a 16:9 top screen are so on
    /// the console's own too, and no different on a wider one.
    #[test]
    fn narrow_pieces_stay_side_by_side_on_a_narrower_screen() {
        let list = HudPiece { src: [0.0, 0.0, 320.0, 221.0], offset: [5.0, 85.0], scale: 0.61, narrow: true, ..HudPiece::default() };
        let card = HudPiece { source: PieceSource::Frame, src: [6.0, 82.0, 390.0, 158.0], align: [1.0, 0.0], offset: [-5.0, 85.0], scale: 0.55, narrow: true, ..HudPiece::default() };
        let placed = |width: f32, pieces: [HudPiece; 2]| {
            let places = piece_places(Viewport { x: 0.0, y: 0.0, width, height: 1080.0 }, TOP_WIDTH, &pieces);
            [places[0].0, places[1].0]
        };
        let fixed = [HudPiece { narrow: false, ..list }, HudPiece { narrow: false, ..card }];
        let over = |[list, card]: [Viewport; 2]| list.x + list.width - card.x;
        assert!(over(placed(1800.0, fixed)) > 0.0, "they lay over each other");
        assert!(over(placed(1800.0, [list, card])) < 0.0);
        for width in [1920.0, 2520.0] {
            assert_eq!(placed(width, [list, card]).map(bounds), placed(width, fixed).map(bounds));
        }
    }

    /// [MIKADO] HUD: a battle's commands opening: the party's panel stays as
    /// it was, only the commands fade in.
    #[test]
    fn a_piece_the_layout_keeps_keeps_its_fade() {
        let panel = HudPiece { src: [3.0, 2.0, 76.0, 37.0], offset: [4.0, 52.0], scale: 0.9, ..HudPiece::default() };
        let commands = HudPiece { src: [0.0, 133.0, 320.0, 55.0], align: [1.0, 1.0], offset: [-4.0, -4.0], scale: 0.45, ..HudPiece::default() };
        let at = clock();
        let came = |held: &[ShownPiece]| -> Vec<(HudPiece, std::time::Instant)> { held.iter().map(|shown| (shown.piece, shown.since)).collect() };
        let held = pieces_since(&[], vec![panel], at(1), at(1), at(1));
        assert_eq!(came(&held), vec![(panel, at(1))]);
        let held = pieces_since(&held, vec![panel, commands], at(5), at(5), at(5));
        assert_eq!(came(&held), vec![(panel, at(1)), (commands, at(5))]);
        // and closing: the panel still keeps its time, the commands go
        assert_eq!(came(&pieces_since(&held, vec![panel], at(9), at(9), at(9))), vec![(panel, at(1))]);
    }

    /// moments these many hundredths of a second after one.
    fn clock() -> impl Fn(u64) -> std::time::Instant {
        let start = std::time::Instant::now();
        move |hundredths| start + std::time::Duration::from_millis(10 * hundredths)
    }

    /// resized or on another layer it is a new piece, and fades in.
    #[test]
    fn a_piece_resized_or_on_another_layer_fades_in_again() {
        let panel = HudPiece { src: [3.0, 39.0, 77.0, 92.0], offset: [74.0, 52.0], scale: 0.362, ..HudPiece::default() };
        let at = clock();
        let held = pieces_since(&[], vec![panel], at(1), at(1), at(1));
        for changed in [HudPiece { layer: 1, ..panel }, HudPiece { scale: 0.5, ..panel }, HudPiece { src: [82.0, 39.0, 77.0, 92.0], ..panel }] {
            let held = pieces_since(&held, vec![changed], at(5), at(5), at(5));
            assert_eq!((held[0].piece, held[0].since), (changed, at(5)));
        }
        // gone in between, it comes back new
        let gone = pieces_since(&held, Vec::new(), at(5), at(5), at(5));
        assert_eq!(pieces_since(&gone, vec![panel], at(9), at(9), at(9))[0].since, at(9));
    }

    /// only moved, it glides there from where it is by then, as it was.
    #[test]
    fn a_moved_piece_glides() {
        let low = HudPiece { src: [0.0, 133.0, 320.0, 55.0], align: [1.0, 1.0], offset: [-4.0, -4.0], scale: 0.45, ..HudPiece::default() };
        let high = HudPiece { offset: [-4.0, -24.0], ..low };
        let at = clock();
        let held = pieces_since(&[], vec![low], at(0), at(0), at(0));
        let moved = pieces_since(&held, vec![high], at(100), at(100), at(100));
        assert_eq!(moved[0].at(at(100)), (low, 1.0), "from where it was, there all along");
        let half = moved[0].at(at(105)).0.offset[1];
        assert!(half < -10.0 && half > -24.0, "on its way: {half}");
        assert_eq!(moved[0].at(at(125)).0, high);
        // back before it is there: from where it is
        let back = pieces_since(&moved, vec![low], at(105), at(105), at(105));
        assert_eq!(back[0].at(at(105)).0.offset[1], half);
        // with a whole page it is there at once
        assert_eq!(pieces_since(&held, vec![high], at(200), at(100), at(100))[0].at(at(200)).0, high);
    }

    #[test]
    fn a_piece_fades_in_over_a_few_frames() {
        assert_eq!(piece_fade(0.0), 0.0);
        assert!((piece_fade(0.09) - 0.5).abs() < 1e-5);
        assert_eq!(piece_fade(0.18), 1.0);
        assert_eq!(piece_fade(5.0), 1.0);
        assert_eq!(piece_fade(-1.0), 0.0);
    }

    #[test]
    fn the_hud_map_stays_inside_the_bottom_screen() {
        set_hud_map(300, 230, 100, 100);
        let [x, y, width, height] = HUD_MAP.each_ref().map(|slot| slot.load(Ordering::Relaxed));
        assert_eq!((x, y), (300, 224));
        assert!(x + width <= 320 && y + height <= 240);
        set_hud_map(0, 0, 320, 240);
    }

    #[test]
    fn rotated_layouts_keep_integer_scaling() {
        let (top, bottom) = layout(1001, 1201, ScreenLayout::Stacked, ScreenOrientation::East, 560.0, true);
        assert_eq!(bounds(top.unwrap()), (500.0, 40.0, 480.0, 1120.0));
        assert_eq!(bounds(bottom.unwrap()), (20.0, 280.0, 480.0, 640.0));
    }

    #[test]
    fn stereo_places_rotate_within_each_eye() {
        for (mode, width, expected) in [
            (StereoMode::SideBySide, 960, [
                (240.0, 0.0, 240.0, 400.0), (0.0, 40.0, 240.0, 320.0),
                (720.0, 0.0, 240.0, 400.0), (480.0, 40.0, 240.0, 320.0),
            ]),
            (StereoMode::HalfSideBySide, 480, [
                (120.0, 0.0, 120.0, 400.0), (0.0, 40.0, 120.0, 320.0),
                (360.0, 0.0, 120.0, 400.0), (240.0, 40.0, 120.0, 320.0),
            ]),
        ] {
            let places = place(width, 400, ScreenLayout::Stacked, ScreenOrientation::East,
                TOP_WIDTH, false, Stereo { mode, swap: false }, true);
            let actual: Vec<_> = places.iter().map(|(viewport, _)| bounds(*viewport)).collect();
            assert_eq!(actual, expected, "{mode:?}");
        }
    }

    #[test]
    fn pieces_darken_with_the_scene_and_fade_out_by_what_only_they_would() {
        let black = |strong: f32| [0.0, 0.0, 0.0, strong];
        // both screens fade alike, or the top one more: as the game has it
        for (bottom, top) in [(0.0, 0.0), (0.3, 0.3), (1.0, 1.0), (0.0, 0.5), (0.2, 1.0)] {
            assert_eq!(piece_veil(black(bottom), black(top)), (black(bottom), 1.0));
        }
        // the bottom one alone: never black over the scene
        assert_eq!(piece_veil(black(0.25), black(0.0)), (black(0.0), 0.75));
        assert_eq!(piece_veil(black(1.0), black(0.0)), (black(0.0), 0.0));
        assert_eq!(piece_veil([1.0, 1.0, 1.0, 1.0], black(0.5)), ([1.0, 1.0, 1.0, 0.5], 0.0));
        // the scene half dark: what shows of them is as dark as it is
        assert_eq!(piece_veil(black(0.75), black(0.5)), (black(0.5), 0.5));
    }

    #[test]
    fn integer_scaling_keeps_whole_multiples() {
        // 2.5 times fits, 2 is used, and the rest is border
        let top = layout(1000, 1200, ScreenLayout::Stacked, ScreenOrientation::North, TOP_WIDTH, true).0.unwrap();
        assert_eq!((top.width, top.height), (800.0, 480.0));
        assert_eq!((top.x, top.y), (100.0, 120.0));
        // a window smaller than the console's screens still shows them whole
        let top = layout(200, 240, ScreenLayout::Stacked, ScreenOrientation::North, TOP_WIDTH, true).0.unwrap();
        assert_eq!(top.width, 200.0);
        // an odd window puts the screens on whole pixels
        let (top, bottom) = layout(1001, 961, ScreenLayout::Stacked, ScreenOrientation::North, TOP_WIDTH, true);
        assert_eq!((top.unwrap().x, top.unwrap().y), (100.0, 0.0));
        assert_eq!(bottom.unwrap().x, 180.0);
        // the small bottom screen of the big top layout keeps a whole scale
        let (top, bottom) = layout(1680, 720, ScreenLayout::LargeTop, ScreenOrientation::North, TOP_WIDTH, true);
        assert_eq!(top.unwrap().width, 1200.0);
        assert_eq!((bottom.unwrap().width, bottom.unwrap().height), (320.0, 240.0));
    }
}
