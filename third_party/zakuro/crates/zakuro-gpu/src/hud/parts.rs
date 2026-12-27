//! [MIKADO] HUD: taking the top screen apart while the game draws it, for a
//! layout to arrange its parts anew: the scene (all up to the last of its
//! 3D), then what the game draws flat over it: a page's frame, the big art
//! on that (a demon's), its text and numbers, and what someone says over it
//! all, from their speech bubble on. The game's own picture stays as it is:
//! what is over the scene is drawn once more, each part into a picture of its
//! own, and the scene is copied before the first of it (raster\hardware.rs),
//! for the presenter to draw them where the layout says (backend\mod.rs,
//! PieceSource).

use super::Veil;
use std::sync::Mutex;

/// a part of the top screen's picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Part {
    Scene,
    /// all over the scene, or, on a page with art, its sheet and the bands
    /// across it.
    Frame,
    Art,
    /// what else there is on a page with art.
    Text,
    /// a speech bubble, or the game's window for its own messages, and all
    /// drawn after it.
    Speech,
}

impl Part {
    /// the ones drawn over the scene, in their order.
    pub const OVER: [Part; 4] = [Part::Frame, Part::Art, Part::Text, Part::Speech];

    /// its place among those, the scene none.
    pub(crate) fn over(self) -> Option<usize> {
        Part::OVER.iter().position(|&part| part == self)
    }
}

/// a page's art is drawn from its own texture in a quad at least this big
/// both ways, in the console's pixels.
const ART: f32 = 128.0;

/// a page's sheet and bands go all across the screen, in the console's
/// pixels, wherever they are while the page slides in or out.
const ACROSS: f32 = 400.0;

/// the bands of light that slide over the grid of a menu's page go this far
/// across at least, the page's own 444, in the console's pixels.
const GLOW: f32 = 448.0;

/// how far a draw goes across and up the screen, how far down that its middle
/// is, and how far across its left edge, in the console's pixels.
pub(crate) type Extent = [f32; 4];

/// a painting is twice as wide as high, 440 pixels of its 512 the picture, for
/// either eye to look a little past the screen's sides: what is further out is
/// a slice of it over again.
const SPARE: f32 = 36.0 / 512.0;

/// how high the band is that says where this is, see in_title.
const TITLE: f32 = 22.0;

/// whether a draw is a glow or a haze, all over the screen and hardly past its
/// edges.
fn covers([across, up, ..]: Extent) -> bool {
    (ACROSS..ACROSS + 24.0).contains(&across) && (240.0..264.0).contains(&up)
}

/// whether a draw is the band along the head of the screen that says where
/// this is ("Mikado Castle"), or a letter on it.
fn in_title([_, up, middle, _]: Extent) -> bool {
    up > 0.0 && up <= 26.0 && middle + up / 2.0 <= 26.0
}

/// whether one from the speech bubble's own texture is its tail, a small one
/// over it that points at who speaks.
fn is_tail([across, up, ..]: Extent) -> bool {
    across <= 40.0 && up <= 40.0
}

/// whether something plain is the game's window for its own messages ("Save
/// complete."), along the foot of the screen: it opens and closes about its
/// middle, up to 58 high, two lines of words.
fn is_message([across, up, middle, _]: Extent) -> bool {
    (across - 440.0).abs() <= 2.0 && up <= 62.0 && (middle - 212.0).abs() <= 2.0
}

/// how much closer a room is shown, its top right corner staying where it is,
/// for each pixel it is moved to the right: past what the game shows of it a
/// room may end (the Cathedral's turns a corner of nothing in now and then).
#[cfg_attr(not(feature = "vulkan"), allow(dead_code))]
pub(crate) const CLOSER: f32 = 0.04 / 110.0;

/// what a layout wants told apart over the scene: a page's art, and a speech
/// bubble, by the texture it is drawn from (0, not).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Wants {
    pub art: bool,
    pub speech: u64,
    /// the scene is painted, with no 3D in it (a shop's) or over it (a demon
    /// that speaks after a battle), and ends at the speech bubble, the game's
    /// own message or the first draw from this texture (0, only 3D makes a
    /// scene).
    pub painted: u64,
    /// where no 3D comes, the scene is a painting and ends with the draws from
    /// this texture and the glows over them (the grid a camp menu's page lies
    /// on, in a town); 0, not.
    pub past: u64,
    /// what someone says shows right where the game has it, over the scene,
    /// so the bubble's tail goes along with whom it points at.
    pub tail: bool,
    /// how far past the screen's sides a scene in 3D goes on, one built for a
    /// single view of it (0, as far as it is seen).
    pub sides: u32,
}

struct Taking {
    /// what a layout wants of the parts, if any does.
    wanted: Option<Wants>,
    /// what the last one that did wanted, for its scene to go on being told
    /// apart while it glides back into place.
    last: Wants,
    /// how far to the right this picture's scene is drawn, see set_lens.
    lens: f32,
    /// the buffer the top screen was last copied from.
    source: u32,
    /// the game draws the top screen now: after the bottom one's copy, until
    /// the top one's first (a second one goes to the right eye).
    drawing: bool,
    /// how far this picture got.
    part: Part,
    /// some of the scene's 3D came.
    solid: bool,
    /// a draw from the texture a page comes past did, see Wants, or the
    /// painting a page with art lies on.
    ground: bool,
    /// where the painting a scene without 3D starts with begins, or one built
    /// in 3D, across the screen as the game has it, and how high the band over
    /// it is that stays where it is.
    painting: Option<f32>,
    title: f32,
    /// the art's texture.
    art: u64,
    /// the speech is the game's own message, in its window.
    message: bool,
    /// which of the parts this picture has so far, in their order, the scene
    /// once something is over it, and what fades each, see hud::Veil.
    begun: [bool; 1 + Part::OVER.len()],
    veils: [Veil; 1 + Part::OVER.len()],
    /// what fades all of this picture so far, taken apart or not, and what
    /// faded the last whole one.
    veil: Veil,
    faded: Veil,
}

impl Taking {
    const fn new() -> Taking {
        Taking { wanted: None, last: Wants { art: false, speech: 0, painted: 0, past: 0, tail: false, sides: 0 }, lens: 0.0, source: 0, drawing: false, part: Part::Scene, solid: false, ground: false, painting: None, title: 0.0, art: 0, message: false, begun: [false; 5], veils: [[0.0; 4]; 5], veil: [0.0; 4], faded: [0.0; 4] }
    }

    /// a draw: the part it belongs to (the scene its 3D or its painting,
    /// what comes flat before its 3D none), and whether the scene ends right
    /// before it. flat draws are the game's 2D, submitted a quad at a time;
    /// how far across and up the screen it goes (none for one outside it),
    /// and whether it is a veil over it all, is only worked out while that
    /// matters.
    fn drawn(&mut self, target: u32, flat: bool, texture: u64, size: impl Fn() -> Option<Extent>, veil: impl Fn() -> Option<Veil>) -> Option<(Part, bool)> {
        if !self.drawing || target == 0 || target != self.source {
            return None;
        }
        let over = if flat && texture == 0 { veil() } else { None };
        match over {
            Some(over) => self.veil = super::veiled(self.veil, over),
            // more of the scene over it, or a picture as big as the screen:
            // it was no fade of all of it
            None if self.veil[3] > 0.0 && (!flat || texture != 0 && size().is_some_and(|[across, up, ..]| across >= ACROSS && up >= 240.0)) => self.veil = [0.0; 4],
            None => {}
        }
        // no more parts wanted, only the scene still on its way back
        let gliding = self.wanted.is_none() && self.lens != 0.0;
        let wants = if gliding { self.last } else { self.wanted? };
        // a veil fades each of the parts there are; with nothing over the
        // scene yet it is in the scene's picture, where the game has it
        if let Some(over) = over {
            for (veil, _) in self.veils.iter_mut().zip(self.begun).filter(|(_, begun)| *begun) {
                *veil = super::veiled(*veil, over);
            }
            return None;
        }
        let found = self.told(wants, flat, texture, size);
        match found.map(|(part, _)| part.over()) {
            Some(Some(over)) => (self.begun[0], self.begun[1 + over]) = (true, true),
            // the scene went on, all of it is taken anew
            Some(None) => (self.begun, self.veils, self.message) = ([false; 5], [[0.0; 4]; 5], false),
            None => {}
        }
        found.filter(|&(part, _)| !gliding || part == Part::Scene)
    }

    fn told(&mut self, Wants { art, speech, painted, past, .. }: Wants, flat: bool, texture: u64, size: impl Fn() -> Option<Extent>) -> Option<(Part, bool)> {
        if !flat {
            // the scene's 3D; with some of it after what looked like the
            // page over it, that was still the scene's
            self.solid = true;
            self.part = Part::Scene;
            return Some((Part::Scene, false));
        }
        let begins = self.part == Part::Scene;
        if begins && past != 0 && !self.solid {
            self.ground |= texture == past;
            // the glows sliding over the grid go further past the screen's
            // sides than a page's own bands
            if !self.ground || texture == past || texture == 0 && size().is_none_or(|[across, ..]| across >= GLOW) {
                return Some((Part::Scene, false));
            }
        }
        // a page with art over a battle whose place is only a painting (some
        // bosses'), as big as the screen: that is the scene
        if begins && art && past == 0 && painted == 0 && !self.solid && texture != 0 && size().is_some_and(|[across, up, ..]| across >= ACROSS && up >= 240.0) {
            self.ground = true;
            return Some((Part::Scene, false));
        }
        let grounded = self.solid || self.ground;
        let message = texture == 0 && (grounded || painted != 0) && size().is_some_and(is_message);
        if begins && painted != 0 && !message && (texture == 0 || texture != speech && texture != painted) {
            return Some((Part::Scene, false));
        }
        if begins && painted == 0 && !grounded {
            return None;
        }
        if begins {
            // what is put away outside the screen (a battle's icons) begins
            // no page, and a glow the game lays over all of its 3D once that
            // is drawn (a battle's, the field's) is the scene's own
            let size = size()?;
            if self.solid && texture != 0 && texture != speech && covers(size) {
                return Some((Part::Scene, false));
            }
            self.part = Part::Frame;
        }
        if message || speech != 0 && texture == speech {
            self.part = Part::Speech;
            self.message |= message;
        }
        if art && self.part != Part::Speech {
            let [across, up, ..] = size()?;
            let big = texture != 0 && across >= ART && up >= ART;
            self.part = match self.part {
                Part::Frame | Part::Text if big && self.art == 0 => {
                    self.art = texture;
                    Part::Art
                }
                Part::Frame if across < ACROSS => Part::Text,
                Part::Art if texture != self.art && !big => Part::Text,
                part => part,
            };
        }
        Some((self.part, begins))
    }

    /// notes what a painted scene is made of, for its edge to be known: its
    /// painting, the first or a new one over it, and the band along its head.
    fn painted(&mut self, part: Part, flat: bool, texture: u64, size: impl Fn() -> Option<Extent>) {
        if part != Part::Scene || self.lens == 0.0 {
            return;
        }
        if !flat {
            let Wants { sides, .. } = self.wanted.unwrap_or(self.last);
            (self.painting, self.title) = ((sides > 0).then_some(-(sides as f32)), 0.0);
            return;
        }
        let Some(size) = size().filter(|_| !self.solid) else { return };
        let [across, up, _, left] = size;
        if texture != 0 && across >= ACROSS && up >= 240.0 && across >= up * 1.5 {
            let spare = if (across / up - 2.0).abs() < 0.02 { across * SPARE } else { 0.0 };
            self.painting = Some(left + spare);
        } else if texture == 0 && across >= ART && in_title(size) {
            self.title = TITLE;
        }
    }

    /// how far across the screen a painting's own edge is once it is moved to
    /// the right, for what is left of it to be mirrored in, and how far down
    /// that begins, in the console's pixels.
    fn edge(&self) -> [f32; 2] {
        [self.painting.map_or(0.0, |left| (left + self.lens).clamp(0.0, ACROSS / 2.0)), self.title]
    }

    /// how far to the right a draw of a part goes: the scene as its lens is
    /// shifted, but not the glows over all of its 3D, which fill the screen as
    /// it is, nor the place's name over a painted one; and the tail of a
    /// speech bubble with whom it points at.
    fn shifted(&self, part: Part, flat: bool, texture: u64, size: impl Fn() -> Option<Extent>) -> f32 {
        if self.lens == 0.0 {
            return 0.0;
        }
        let Wants { speech, tail, .. } = self.wanted.unwrap_or(self.last);
        let goes = match part {
            Part::Scene => !flat || !size().is_some_and(|size| self.solid && covers(size) || in_title(size)),
            Part::Speech => tail && flat && speech != 0 && texture == speech && size().is_some_and(is_tail),
            _ => false,
        };
        if goes { self.lens } else { 0.0 }
    }

    /// a copy to a screen: whether it is the top one's first of a picture.
    fn copied(&mut self, top: bool, bottom: bool, from: u32) -> bool {
        let first = top && self.drawing;
        if first {
            self.faded = self.veil;
        }
        if top {
            self.source = from;
            self.drawing = false;
        }
        if bottom {
            (self.drawing, self.part, self.solid, self.ground, self.art) = (true, Part::Scene, false, false, 0);
            (self.painting, self.title) = (None, 0.0);
            (self.begun, self.veils, self.message) = ([false; 5], [[0.0; 4]; 5], false);
            self.veil = [0.0; 4];
            self.lens = lens();
        }
        first
    }
}

static TAKING: Mutex<Taking> = Mutex::new(Taking::new());

fn taking() -> std::sync::MutexGuard<'static, Taking> {
    TAKING.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// takes the top screen apart from its next picture on, or no more: its
/// parts' pictures go with it.
pub fn want(parts: Option<Wants>) {
    let mut taking = taking();
    let before = std::mem::replace(&mut taking.wanted, parts);
    taking.last = parts.or(before).unwrap_or(taking.last);
    drop(taking);
    if before.is_some() && parts.is_none() {
        crate::backend::set_part_screens(None);
    }
}

pub fn wanted() -> bool {
    taking().wanted.is_some()
}

/// the scene on its way from one place to another: from, to and since when.
type Glide = (f32, f32, Option<std::time::Instant>);

static LENS: Mutex<Glide> = Mutex::new((0.0, 0.0, None));

fn glided((from, to, since): Glide, now: std::time::Instant) -> f32 {
    /// how long it takes, in seconds.
    const GLIDE: f32 = 0.3;
    let Some(since) = since else { return to };
    let far = (now.saturating_duration_since(since).as_secs_f32() / GLIDE).clamp(0.0, 1.0);
    if far >= 1.0 { to } else { from + (to - from) * (1.0 - (1.0 - far).powi(3)) }
}

/// how far to the right the scene is drawn from where the game has it, in
/// the console's pixels, the way a camera's lens is shifted: more of the
/// scene comes in at the left, and nothing is drawn askew. it glides there.
pub fn set_lens(shift: f32) {
    let mut lens = LENS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if lens.1 != shift {
        let now = super::now();
        *lens = (glided(*lens, now), shift, Some(now));
    }
}

/// where it is now.
pub(crate) fn lens() -> f32 {
    glided(*LENS.lock().unwrap_or_else(|poisoned| poisoned.into_inner()), super::now())
}

/// where it was as the picture being drawn began, the same for all of it.
pub(crate) fn picture_lens() -> f32 {
    taking().lens
}

/// the last picture's painting's own edge, see Taking::edge.
pub(crate) fn edge() -> [f32; 2] {
    taking().edge()
}

/// a draw into a buffer, see Taking::drawn, and how far to the right it is
/// drawn.
pub(crate) fn drawn(target: u32, flat: bool, texture: u64, size: impl Fn() -> Option<Extent>, veil: impl Fn() -> Option<Veil>) -> Option<(Part, bool, f32)> {
    let mut taking = taking();
    let (part, begins) = taking.drawn(target, flat, texture, &size, veil)?;
    taking.painted(part, flat, texture, &size);
    Some((part, begins, taking.shifted(part, flat, texture, size)))
}

/// what fades the parts of the picture just drawn, the scene first, then as
/// in Part::OVER.
pub(crate) fn veils() -> [Veil; 1 + Part::OVER.len()] {
    taking().veils
}

/// what fades all of the top screen's last picture, taken apart or not.
pub(crate) fn faded() -> Veil {
    taking().faded
}

/// whether the last of them, the speech, is the game's own message.
pub(crate) fn message() -> bool {
    taking().message
}

pub(crate) fn copied(top: bool, bottom: bool, from: u32) -> bool {
    taking().copied(top, bottom, from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_over_a_painting_begins_past_the_grid() {
        let mut taking = Taking { wanted: Some(Wants { past: 3, ..Wants::default() }), source: 1, ..Taking::new() };
        let light = (450.0, 32.0);
        // a town's painting, the grid and the lights on it, then the page
        let town = [(true, 9, BIG), (true, 3, BIG), (true, 3, SMALL), (true, 0, light), (true, 0, light), (true, 0, BAND), (true, 5, SMALL)];
        let (scene, begins, frame) = (Some((Part::Scene, false)), Some((Part::Frame, true)), Some((Part::Frame, false)));
        assert_eq!(parts(&mut taking, &town), [scene, scene, scene, scene, scene, begins, frame]);
        // the same with a hero in 3D on it, as without the line
        let hero = [(true, 9, BIG), (true, 3, BIG), (false, 8, BIG), (true, 0, BAND), (true, 5, SMALL)];
        assert_eq!(parts(&mut taking, &hero)[2..], [scene, begins, frame]);
        taking.wanted = Some(Wants::default());
        assert_eq!(parts(&mut taking, &hero)[2..], [scene, begins, frame]);
    }

    const BIG: (f32, f32) = (256.0, 256.0);
    const BAND: (f32, f32) = (444.0, 24.0);
    const SMALL: (f32, f32) = (76.0, 17.0);
    /// outside the screen.
    const AWAY: (f32, f32) = (0.0, 0.0);

    /// the game's window for its own messages, opening and open.
    const OPENING: (f32, f32) = (440.0, 22.0);
    const WINDOW: (f32, f32) = (440.0, 58.0);

    /// where something this big is, for all that matters here.
    fn at((across, up): (f32, f32)) -> Extent {
        [across, up, if across == WINDOW.0 { 212.0 } else { 120.0 }, 0.0]
    }

    /// a picture's draws, each flat or not, with its texture and its size:
    /// the parts they go into.
    fn parts(taking: &mut Taking, draws: &[(bool, u64, (f32, f32))]) -> Vec<Option<(Part, bool)>> {
        taking.copied(false, true, 2);
        let shown = |size: (f32, f32)| Some(at(size)).filter(|_| size != AWAY);
        let found = draws.iter().map(|&(flat, texture, size)| taking.drawn(1, flat, texture, || shown(size), || None)).collect();
        assert!(taking.copied(true, false, 1), "the first copy");
        assert!(!taking.copied(true, false, 1), "the right eye's is no new picture");
        found
    }

    #[test]
    fn a_demon_page_comes_apart_into_frame_art_and_text() {
        let mut taking = Taking { wanted: Some(Wants { art: true, ..Wants::default() }), source: 1, ..Taking::new() };
        let part = |part: Part| Some((part, false));
        // a backdrop, the room, then sheet, bands, the page's name, the
        // art's three quads, a small one of them last, and the numbers
        let draws = [(true, 9, BIG), (false, 5, SMALL), (false, 6, SMALL), (true, 0, (444.0, 186.0)), (true, 3, BAND), (true, 3, SMALL), (true, 7, BIG), (true, 7, BIG), (true, 7, SMALL), (true, 3, SMALL), (true, 8, SMALL)];
        let found = parts(&mut taking, &draws);
        let expected = [None, part(Part::Scene), part(Part::Scene), Some((Part::Frame, true)), part(Part::Frame), part(Part::Text), part(Part::Art), part(Part::Art), part(Part::Art), part(Part::Text), part(Part::Text)];
        assert_eq!(found, expected);
        // sliding out, the art gone first: the numbers are still no frame
        let draws = [(false, 5, SMALL), (true, 0, (444.0, 186.0)), (true, 3, BAND), (true, 3, SMALL), (true, 3, BAND)];
        assert_eq!(parts(&mut taking, &draws), [part(Part::Scene), Some((Part::Frame, true)), part(Part::Frame), part(Part::Text), part(Part::Text)]);
        // over a battle in front of a painting, with no 3D at all
        let draws = [(true, 9, (491.0, 524.0)), (true, 0, (444.0, 186.0)), (true, 3, BAND), (true, 3, SMALL), (true, 7, BIG), (true, 8, SMALL)];
        assert_eq!(parts(&mut taking, &draws), [part(Part::Scene), Some((Part::Frame, true)), part(Part::Frame), part(Part::Text), part(Part::Art), part(Part::Text)]);
        // over a battle: its glow first, and its icons put away
        let draws = [(false, 5, SMALL), (true, 7, (406.0, 246.0)), (true, 2, AWAY), (true, 0, (444.0, 186.0)), (true, 3, BAND), (true, 7, BIG), (true, 3, AWAY), (true, 3, SMALL)];
        assert_eq!(parts(&mut taking, &draws), [part(Part::Scene), part(Part::Scene), None, Some((Part::Frame, true)), part(Part::Frame), part(Part::Art), None, part(Part::Text)]);
    }

    #[test]
    fn without_art_all_over_the_scene_is_its_frame() {
        let mut taking = Taking { wanted: Some(Wants::default()), source: 1, ..Taking::new() };
        let scene = Some((Part::Scene, false));
        assert_eq!(parts(&mut taking, &[(false, 5, SMALL), (true, 7, BIG), (true, 3, SMALL)]), [scene, Some((Part::Frame, true)), Some((Part::Frame, false))]);
        // a glow over all of the 3D is still the scene, a page as large with
        // no picture on it isn't
        let all = (400.0, 240.0);
        assert_eq!(parts(&mut taking, &[(false, 5, SMALL), (true, 7, all), (true, 8, all), (true, 3, SMALL)]), [scene, scene, scene, Some((Part::Frame, true))]);
        assert_eq!(parts(&mut taking, &[(false, 5, SMALL), (true, 0, all), (true, 8, all)]), [scene, Some((Part::Frame, true)), Some((Part::Frame, false))]);
        // 3D after it: the scene went on, and ends later
        assert_eq!(parts(&mut taking, &[(false, 5, SMALL), (true, 7, BIG), (false, 5, SMALL), (true, 3, SMALL)]), [scene, Some((Part::Frame, true)), scene, Some((Part::Frame, true))]);
    }

    #[test]
    fn a_speech_bubble_goes_over_the_rest_by_itself() {
        let mut taking = Taking { wanted: Some(Wants { art: true, speech: 4, ..Wants::default() }), source: 1, ..Taking::new() };
        let part = |part: Part| Some((part, false));
        // over a demon's page: its words after the bubble come from other
        // textures, one of them big
        let page = [(false, 5, SMALL), (true, 3, BAND), (true, 7, BIG), (true, 6, SMALL), (true, 4, SMALL), (true, 8, SMALL), (true, 9, BIG)];
        assert_eq!(parts(&mut taking, &page), [part(Part::Scene), Some((Part::Frame, true)), part(Part::Art), part(Part::Text), part(Part::Speech), part(Part::Speech), part(Part::Speech)]);
        assert!(!taking.message);
        // over the scene itself
        assert_eq!(parts(&mut taking, &[(false, 5, SMALL), (true, 4, SMALL), (true, 8, SMALL)]), [part(Part::Scene), Some((Part::Speech, true)), part(Part::Speech)]);
    }

    #[test]
    fn the_game_s_own_message_goes_over_the_rest_like_a_bubble() {
        const LINE: (f32, f32) = (440.0, 1.0);
        let mut taking = Taking { wanted: Some(Wants::default()), source: 1, ..Taking::new() };
        let part = |part: Part| Some((part, false));
        // over a page: its sheet, its numbers, then the window, a line along
        // it and the words
        let page = [(false, 5, SMALL), (true, 0, (444.0, 186.0)), (true, 3, SMALL), (true, 0, WINDOW), (true, 0, LINE), (true, 8, SMALL)];
        assert_eq!(parts(&mut taking, &page), [part(Part::Scene), Some((Part::Frame, true)), part(Part::Frame), part(Part::Speech), part(Part::Speech), part(Part::Speech)]);
        assert!(taking.message);
        assert_eq!(parts(&mut taking, &[(false, 5, SMALL), (true, 3, SMALL), (true, 0, OPENING)]), [part(Part::Scene), Some((Part::Frame, true)), part(Part::Speech)]);
        // a picture as large isn't one, nor is a page's band
        assert_eq!(parts(&mut taking, &[(false, 5, SMALL), (true, 3, WINDOW), (true, 0, BAND)]), [part(Part::Scene), Some((Part::Frame, true)), part(Part::Frame)]);
        assert!(!taking.message);
    }

    #[test]
    fn a_painted_scene_ends_at_the_bubble_or_its_sheet() {
        let scene = Some((Part::Scene, false));
        let mut taking = Taking { wanted: Some(Wants { speech: 4, painted: 7, ..Wants::default() }), source: 1, ..Taking::new() };
        // the shop, a fade over it, its keeper, then what is said, the box
        // of money
        let shop = [(true, 9, BIG), (true, 0, BIG), (true, 8, SMALL), (true, 4, BIG), (true, 5, SMALL), (true, 7, SMALL)];
        assert_eq!(parts(&mut taking, &shop), [scene, scene, scene, Some((Part::Speech, true)), Some((Part::Speech, false)), Some((Part::Speech, false))]);
        // nothing said
        assert_eq!(parts(&mut taking, &[(true, 9, BIG), (true, 7, SMALL), (true, 5, SMALL)]), [scene, Some((Part::Frame, true)), Some((Part::Frame, false))]);
        // no layout wants it any more, but it glides back: the scene alone
        // is told, for it to be drawn on its way
        (taking.last, taking.wanted) = (taking.wanted.unwrap(), None);
        taking.copied(false, true, 2);
        taking.lens = 12.0;
        assert_eq!(taking.drawn(1, true, 9, || Some(at(BIG)), || None), scene);
        assert_eq!(taking.drawn(1, true, 7, || Some(at(SMALL)), || None), None);
        taking.lens = 0.0;
        assert_eq!(taking.drawn(1, false, 9, || Some(at(BIG)), || None), None, "back in its place");
    }

    #[test]
    fn a_fade_goes_over_the_parts_there_are() {
        let mut taking = Taking { wanted: Some(Wants { speech: 4, ..Wants::default() }), source: 1, ..Taking::new() };
        let black = |strong: f32| [0.0, 0.0, 0.0, strong];
        let none = black(0.0);
        let mut draw = |taking: &mut Taking, flat: bool, texture: u64, veil: Option<Veil>| taking.drawn(1, flat, texture, || Some(at(BIG)), || veil);
        taking.copied(false, true, 2);
        draw(&mut taking, false, 5, None);
        assert_eq!(draw(&mut taking, true, 0, Some(black(0.5))), None, "over the scene alone, in its picture");
        assert_eq!(taking.veils, [none; 5]);
        draw(&mut taking, true, 7, None);
        assert_eq!(draw(&mut taking, true, 0, Some(black(0.5))), None);
        assert_eq!(taking.veils, [black(0.5), black(0.5), none, none, none], "the scene and the frame");
        draw(&mut taking, true, 4, None);
        draw(&mut taking, true, 0, Some(black(0.5)));
        assert_eq!(taking.veils, [black(0.75), black(0.75), none, none, black(0.5)], "the speech too, the others twice");
        taking.copied(true, false, 1);
        taking.copied(false, true, 2);
        assert_eq!(taking.veils, [none; 5], "a new picture");
    }

    #[test]
    fn a_fade_of_all_of_the_top_screen_is_known_taken_apart_or_not() {
        let mut taking = Taking { source: 1, ..Taking::new() };
        let half: Veil = [0.0, 0.0, 0.0, 0.5];
        // each draw flat or not, with its texture, its size and its veil
        let mut picture = |draws: &[(bool, u64, (f32, f32), Option<Veil>)]| {
            taking.copied(false, true, 2);
            for &(flat, texture, size, veil) in draws {
                assert_eq!(taking.drawn(1, flat, texture, || Some(at(size)), || veil), None, "nothing wants its parts");
            }
            assert!(taking.copied(true, false, 1) && !taking.copied(true, false, 1), "the right eye's copy changes nothing");
            taking.faded[3]
        };
        let (scene, words, fade) = ((false, 5, SMALL, None), (true, 3, SMALL, None), (true, 0, BIG, Some(half)));
        assert_eq!(picture(&[scene, words, fade]), 0.5);
        assert_eq!(picture(&[scene, fade, words]), 0.5, "words over it");
        assert_eq!(picture(&[scene, words, fade, fade]), 0.75);
        assert_eq!(picture(&[fade, scene, words]), 0.0, "the scene over it");
        assert_eq!(picture(&[fade, (true, 9, (512.0, 256.0), None), words]), 0.0, "a painting over it");
        assert_eq!(picture(&[scene, words]), 0.0);
    }

    #[test]
    fn the_scene_glides_where_it_goes() {
        let start = std::time::Instant::now();
        let at = |milliseconds: u64| glided((0.0, 100.0, Some(start)), start + std::time::Duration::from_millis(milliseconds));
        assert_eq!([at(0), at(300), at(900)], [0.0, 100.0, 100.0]);
        assert!(at(50) > 0.0 && at(50) < at(100) && at(100) < at(200) && at(200) < 100.0);
        assert_eq!(glided((3.0, 7.0, None), start), 7.0);
    }

    #[test]
    fn a_demon_painted_over_the_3d_moves_with_the_scene_and_its_glow_does_not() {
        let mut taking = Taking { wanted: Some(Wants { speech: 6, painted: 6, ..Wants::default() }), source: 1, lens: 110.0, ..Taking::new() };
        const GLOW: (f32, f32) = (406.0, 246.0);
        const DEMON: (f32, f32) = (512.0, 512.0);
        // the room, its glow, the demon, a whirl over it, the bubble and
        // what the demon says
        let draws = [(false, 5, SMALL), (true, 7, GLOW), (true, 8, DEMON), (true, 9, (560.0, 560.0)), (true, 6, (379.0, 85.0)), (true, 3, SMALL)];
        let (scene, speech) = (Some((Part::Scene, false)), |begins| Some((Part::Speech, begins)));
        assert_eq!(parts(&mut taking, &draws), [scene, scene, scene, scene, speech(true), speech(false)]);
        // or the game's window for its own messages
        let draws = [(false, 5, SMALL), (true, 7, GLOW), (true, 8, DEMON), (true, 0, (440.0, 58.0)), (true, 0, (440.0, 1.0)), (true, 3, SMALL)];
        assert_eq!(parts(&mut taking, &draws), [scene, scene, scene, speech(true), speech(false), speech(false)]);
        taking.lens = 110.0;
        let shifted = |part, flat, size| taking.shifted(part, flat, 9, || Some(at(size)));
        assert_eq!([shifted(Part::Scene, false, SMALL), shifted(Part::Scene, true, GLOW), shifted(Part::Scene, true, DEMON)], [110.0, 0.0, 110.0]);
        assert_eq!(shifted(Part::Speech, true, SMALL), 0.0);
    }

    #[test]
    fn a_painted_scene_moves_under_its_place_s_name_and_takes_the_bubble_s_tail_along() {
        let mut taking = Taking { wanted: Some(Wants { speech: 6, painted: 7, tail: true, ..Wants::default() }), source: 1, lens: 56.0, ..Taking::new() };
        let shifted = |taking: &Taking, part, texture, size: Extent| taking.shifted(part, true, texture, || Some(size));
        // the band across the head of the screen, a letter on it, one of the
        // people under it, a painting
        assert_eq!([[400.0, 22.0, 11.0, 0.0], [9.0, 15.0, 13.0, 30.0]].map(|size| shifted(&taking, Part::Scene, 3, size)), [0.0, 0.0]);
        assert_eq!([[64.0, 128.0, 131.0, 168.0], [512.0, 256.0, 120.0, -56.0], [20.0, 12.0, 90.0, 9.0]].map(|size| shifted(&taking, Part::Scene, 3, size)), [56.0; 3]);
        // the bubble, its tail, a letter in it, an icon as small as the tail
        let speech = [(6, [379.0, 85.0, 219.0, 10.0]), (6, [32.0, 32.0, 166.0, 199.0]), (3, [9.0, 15.0, 200.0, 40.0]), (7, [13.0, 13.0, 227.0, 362.0])];
        assert_eq!(speech.map(|(texture, size)| shifted(&taking, Part::Speech, texture, size)), [0.0, 56.0, 0.0, 0.0]);
        taking.wanted = Some(Wants { speech: 6, painted: 7, ..Wants::default() });
        assert_eq!(shifted(&taking, Part::Speech, 6, [32.0, 32.0, 166.0, 199.0]), 0.0, "a bubble shown somewhere else keeps its shape");
    }

    #[test]
    fn a_painting_moved_over_is_mirrored_in_from_its_own_edge() {
        let mut taking = Taking { lens: 56.0, ..Taking::new() };
        let mut edge = |lens: f32, draws: &[(bool, u64, Extent)]| {
            taking.copied(false, true, 2);
            taking.lens = lens;
            for &(flat, texture, size) in draws {
                taking.painted(Part::Scene, flat, texture, || Some(size));
            }
            taking.edge()
        };
        let town = (true, 9, [512.0, 256.0, 120.0, -56.0]);
        assert_eq!(edge(56.0, &[town, (true, 0, [512.0, 256.0, 120.0, -56.0])]), [36.0, 0.0], "20 pixels past the screen's side");
        assert_eq!(edge(10.0, &[town]), [0.0, 0.0], "on its way there, none of it in sight yet");
        assert_eq!(edge(56.0, &[town, (true, 0, [172.0, 22.0, 11.0, -22.0]), (true, 3, [256.0, 256.0, 120.0, 72.0])]), [36.0, 22.0], "under the place's name, a portrait over it");
        assert_eq!(edge(56.0, &[(true, 9, [400.0, 240.0, 120.0, 0.0])]), [56.0, 0.0], "a picture as big as the screen");
        assert_eq!(edge(56.0, &[town, (false, 5, [0.0; 4])]), [0.0, 0.0], "a room in 3D has no edge");
        assert_eq!(edge(0.0, &[town]), [0.0, 0.0]);
        assert_eq!(edge(56.0, &[town, (true, 8, [512.0, 512.0, 120.0, -56.0])]), [36.0, 0.0], "a demon over it is no painting");
        // one built in 3D for the view of it the game shows
        let mut taking = Taking { wanted: Some(Wants { sides: 36, ..Wants::default() }), ..Taking::new() };
        taking.lens = 56.0;
        taking.painted(Part::Scene, false, 5, || Some([0.0; 4]));
        assert_eq!(taking.edge(), [20.0, 0.0]);
    }

    #[test]
    fn only_the_top_screen_s_own_draws_count() {
        let mut taking = Taking { wanted: Some(Wants::default()), source: 1, ..Taking::new() };
        taking.copied(false, true, 2);
        assert_eq!(taking.drawn(1, false, 5, || Some(at(SMALL)), || None), Some((Part::Scene, false)));
        assert_eq!(taking.drawn(4, false, 5, || Some(at(SMALL)), || None), None, "into another buffer, a shadow's");
        assert_eq!(taking.drawn(4, true, 5, || Some(at(SMALL)), || None), None, "into another buffer");
        taking.copied(true, false, 1);
        assert_eq!(taking.drawn(1, true, 5, || Some(at(SMALL)), || None), None, "the bottom screen's, into the same buffer");
        taking.wanted = None;
        taking.copied(false, true, 2);
        assert_eq!(taking.drawn(1, false, 5, || Some(at(SMALL)), || None), None);
        assert_eq!(taking.drawn(1, true, 5, || Some(at(SMALL)), || None), None, "not wanted");
    }
}
