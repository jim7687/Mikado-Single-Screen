//! [MIKADO] HUD: config\hud_layouts.txt and config\hud_modes.txt read, a
//! screen sorted into its kind and the kind's plan worked out, with nothing
//! else to go by: the frontend (zakuro lib.rs) feeds them what the game runs
//! and pushes the plan into the presenter, and hudatlas (src/bin) does the
//! same from harvested snapshots and F12 reports, so both lay screens out
//! alike. The files' lines are explained at their tops; the defaults are
//! HUD_LAYOUTS and HUD_MODES in zakuro lib.rs.

use super::{parse_tagged, Shows, Split, TOP};
use crate::hud::parts::Wants;
use crate::{HudPiece, HudScene, PieceSource};

/// [MIKADO] HUD: how each kind of screen is laid out, from
/// config\hud_layouts.txt (its lines are explained at its top): pieces of the
/// bottom screen on the top one, the two screens side by side, or nothing of
/// the bottom screen. A kind with none of these shows it whole in a corner.
#[derive(Default)]
pub struct HudLayouts {
    /// each kind's pieces of the bottom screen.
    pub pieces: std::collections::HashMap<Shows, Vec<HudPiece>>,
    /// the kinds shown side by side with the top screen, a line `<kind> split`.
    pub split: Vec<Shows>,
    /// the kinds that hide the bottom screen, a line `<kind> hide`.
    pub hide: Vec<Shows>,
    /// the kinds whose pieces show as they are drawn, backdrop and all,
    /// rather than floating, a line `<kind> solid`.
    pub solid: Vec<Shows>,
    /// the textures of the bottom screen's backdrops, left out while its
    /// pieces float, a line `backdrop <texture>`.
    pub backdrops: Vec<u64>,
    /// a flat colour of each kind's panels left out while its pieces float,
    /// a line `<kind> key <RRGGBB>`, only in some rows with `<top> <bottom>`
    /// after it.
    pub keys: std::collections::HashMap<Shows, (u32, Option<(u32, u32)>)>,
    /// where each kind's bottom screen splits while its pieces float: at the
    /// plain bar a menu starts with, in these rows, a line `<kind> over <top>
    /// <bottom>`, or at a list's first row, `<kind> over list`; its pieces
    /// show what is drawn under the split or over it.
    pub splits: std::collections::HashMap<Shows, Split>,
    /// the textures whose dark text turns light while each kind's pieces
    /// float, a line `<kind> lift <texture>...`.
    pub lifts: std::collections::HashMap<Shows, Vec<u64>>,
    /// more textures left out as backdrops while each kind's pieces float,
    /// a line `<kind> backdrop <texture>...` (the panels a kind's menu is
    /// drawn on, which over the scene only box it in).
    pub kind_backdrops: std::collections::HashMap<Shows, Vec<u64>>,
    /// the texture each kind's row of buttons is drawn from, shown as plain
    /// hints, a line `<kind> hints <texture>`, see hud::set_hints.
    pub hints: std::collections::HashMap<Shows, u64>,
    /// the texture of the frame around a battle's chosen card, left out, a
    /// line `<kind> glow <texture>`, see hud::set_glow.
    pub glows: std::collections::HashMap<Shows, u64>,
    /// the kinds whose light after the split shines on what is under it, a
    /// line `<kind> over <top> <bottom> light`, see hud::set_light.
    pub lights: Vec<Shows>,
    /// how the top screen's scene shows behind each kind whose top screen is
    /// taken apart and laid out anew, a line `<kind> scene ...`: its pieces
    /// can then be the top screen's too, `<kind> top|frame|art|text|speech ...`.
    pub scenes: std::collections::HashMap<Shows, HudScene>,
    /// the texture of the game's speech bubble, from a line `speech
    /// <texture>`: it and what is drawn after it are the part `speech`.
    pub speech: u64,
}


impl HudLayouts {
    pub fn parse(text: &str) -> HudLayouts {
        let mut layouts = HudLayouts::default();
        for line in text.lines() {
            let mut words = line.split('#').next().unwrap_or("").split_whitespace();
            let first = words.next();
            if first == Some("backdrop") {
                layouts.backdrops.extend(words.filter_map(|word| u64::from_str_radix(word, 16).ok()));
                continue;
            }
            if first == Some("speech") {
                layouts.speech = words.next().and_then(|word| u64::from_str_radix(word, 16).ok()).unwrap_or(0);
                continue;
            }
            let Some(shows) = first.and_then(Shows::from_name) else { continue };
            let words: Vec<&str> = words.collect();
            match words[..] {
                ["split"] => layouts.split.push(shows),
                ["hide"] => layouts.hide.push(shows),
                ["solid"] => layouts.solid.push(shows),
                ["key", colour, ref rows @ ..] => {
                    let band = match rows {
                        [top, bottom] => top.parse().ok().zip(bottom.parse().ok()).map(|(top, bottom): (u32, u32)| (top.min(240), bottom.min(240))),
                        _ => None,
                    };
                    if let Ok(colour) = u32::from_str_radix(colour, 16) {
                        layouts.keys.insert(shows, (colour & 0xFF_FFFF, band));
                    }
                }
                ["backdrop", ref textures @ ..] => {
                    // `-` the draws with no texture (flat or shaded panels),
                    // `fill` only those a picture starts with, all across
                    let texture = |word: &&str| match *word {
                        "-" => Some(0),
                        "fill" => Some(crate::hud::FILL),
                        word => u64::from_str_radix(word, 16).ok(),
                    };
                    layouts.kind_backdrops.entry(shows).or_default().extend(textures.iter().filter_map(texture));
                }
                ["lift", ref textures @ ..] => {
                    layouts.lifts.entry(shows).or_default().extend(textures.iter().filter_map(|word| u64::from_str_radix(word, 16).ok()));
                }
                ["over", "list"] => {
                    layouts.splits.insert(shows, Split::List);
                }
                ["over", top, bottom] | ["over", top, bottom, "light"] => {
                    if words.len() == 4 {
                        layouts.lights.push(shows);
                    }
                    if let Some((top, bottom)) = top.parse().ok().zip(bottom.parse().ok()) {
                        layouts.splits.insert(shows, Split::Bar(top, bottom));
                    }
                }
                ["glow", texture] => {
                    if let Ok(texture) = u64::from_str_radix(texture, 16) {
                        layouts.glows.insert(shows, texture);
                    }
                }
                ["hints", ref textures @ ..] => {
                    if let Some(texture) = textures.first().and_then(|word| u64::from_str_radix(word, 16).ok()) {
                        layouts.hints.insert(shows, texture);
                    }
                }
                ["scene", ref words @ ..] => {
                    let past = words.iter().position(|&word| word == "past");
                    let (words, past) = match past {
                        Some(at) => (&words[..at], words.get(at + 1).and_then(|word| u64::from_str_radix(word, 16).ok()).unwrap_or(0)),
                        None => (words, 0),
                    };
                    let (numbers, painted, sides) = match words.iter().position(|&word| word == "painted") {
                        Some(at) => (&words[..at], words.get(at + 1).and_then(|word| u64::from_str_radix(word, 16).ok()).unwrap_or(0), words.get(at + 2).and_then(|word| word.parse().ok()).unwrap_or(0)),
                        None => (words, 0, 0),
                    };
                    let numbers: Vec<f32> = numbers.iter().filter_map(|word| word.parse().ok()).collect();
                    let number = |at: usize, or: f32| numbers.get(at).copied().unwrap_or(or);
                    layouts.scenes.insert(shows, HudScene {
                        shift: number(0, 0.0).clamp(-400.0, 400.0),
                        bright: number(1, 1.0).clamp(0.0, 2.0),
                        blur: number(2, 0.0).clamp(0.0, 40.0),
                        shade: [number(3, 0.0).clamp(0.0, 1.0), number(4, 200.0).clamp(1.0, 400.0)],
                        painted,
                        past,
                        sides,
                    });
                }
                _ => {
                    let source = match words.first() {
                        Some(&"top") => PieceSource::Top,
                        Some(&"frame") => PieceSource::Frame,
                        Some(&"art") => PieceSource::Art,
                        Some(&"text") => PieceSource::Text,
                        Some(&"speech") => PieceSource::Speech,
                        Some(&"message") => PieceSource::Message,
                        _ => PieceSource::Bottom,
                    };
                    let numbers: Vec<f32> = words.iter().filter_map(|word| word.parse().ok()).collect();
                    let [x, y, width, height, across, down, move_x, move_y, scale] = numbers[..] else { continue };
                    // kept inside its screen
                    let [most_x, most_y] = source.size();
                    let (x, y) = (x.clamp(0.0, most_x - 1.0), y.clamp(0.0, most_y - 1.0));
                    layouts.pieces.entry(shows).or_default().push(HudPiece {
                        source,
                        src: [x, y, width.clamp(1.0, most_x - x), height.clamp(1.0, most_y - y)],
                        align: [across, down],
                        offset: [move_x, move_y],
                        scale: scale.clamp(0.05, 4.0),
                        layer: match () {
                            _ if words.contains(&"under") => 1,
                            _ if words.contains(&"over") => 2,
                            _ => 0,
                        },
                        fit: words.contains(&"fit"),
                        plate: words.contains(&"plate"),
                        clear: words.contains(&"clear"),
                        wide: words.contains(&"wide"),
                        band: words.contains(&"band"),
                        rows: words.contains(&"rows"),
                        narrow: words.contains(&"narrow"),
                        soft: 0.0,
                    });
                }
            }
        }
        layouts
    }

    pub fn pieces(&self, shows: Shows) -> Vec<HudPiece> {
        self.pieces.get(&shows).cloned().unwrap_or_default()
    }
}

/// [MIKADO] HUD: what a rule in config\hud_modes.txt marks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HudMark {
    /// a kind of screen.
    Screen(Shows),
    /// a battle's command menu open; a battle without it plays its attacks.
    Commands,
    /// the field's minimap drawn; the field without it is still loading.
    Minimap,
    /// the title screen's menu drawn; the title without it is still its
    /// intro, the bottom screen black.
    TitleMenu,
    /// a camp menu screen shown like the menu itself, even where code it
    /// shares with the quest list or another screen runs (the Play Log).
    Plain,
    /// a shop's goods listed; a choice to make without them is no part of
    /// the shop's list any more, even while that still slides out.
    Goods,
    /// the list of quests, wherever it opens.
    Quests,
    /// a battle's commands all there, for one to be picked; before that they
    /// are still coming up.
    Ready,
    /// the game's own line of news along the foot of the top screen.
    Info,
}

/// [MIKADO] HUD: which screen shows, told by the game's own code, from
/// config\hud_modes.txt (its lines are explained at its top).
#[derive(Default)]
pub struct HudModes {
    /// what each rule marks, what kind of mark it is (0 a draw callback, 1 a
    /// sprite sheet, 2 a place in the code drawing sprites), and which.
    pub rules: Vec<(HudMark, u8, u32)>,
}


impl HudModes {
    pub fn parse(text: &str) -> HudModes {
        let rules = text
            .lines()
            .filter_map(|line| {
                let mut words = line.split('#').next()?.split_whitespace();
                let mark = match words.next()? {
                    "commands" => HudMark::Commands,
                    "minimap" => HudMark::Minimap,
                    "titlemenu" => HudMark::TitleMenu,
                    "plain" => HudMark::Plain,
                    "goods" => HudMark::Goods,
                    "quests" => HudMark::Quests,
                    "ready" => HudMark::Ready,
                    "info" => HudMark::Info,
                    name => HudMark::Screen(Shows::from_name(name)?),
                };
                let kind = match words.next()? {
                    "task" => 0,
                    "sheet" => 1,
                    "caller" => 2,
                    _ => return None,
                };
                let value = u32::from_str_radix(words.next()?, 16).ok().filter(|value| value & TOP == 0)?;
                // [MIKADO] HUD: a sheet or caller drawn on the top screen
                let top = match words.next() {
                    None => 0,
                    Some("top") if kind != 0 => TOP,
                    Some(_) => return None,
                };
                Some((mark, kind, value | top))
            })
            .collect();
        HudModes { rules }
    }

    /// what a frame that ran these draw callbacks, drew from these sheets and
    /// drew sprites from these places shows (sheets and places with TOP set
    /// drew on the top screen, and count only for rules marked top).
    pub fn sort(&self, tasks: &[u32], sheets: &[u32], callers: &[u32]) -> Shows {
        let marked = |mark: HudMark| self.marks(mark, tasks, sheets, callers);
        let ruled = |mark: HudMark| self.rules.iter().any(|&(what, _, _)| what == mark);
        let screen = |shows: Shows| marked(HudMark::Screen(shows));
        // an explanation lies over whatever screen it is about, and with an
        // answer to choose beside it that is what matters
        if screen(Shows::Explain) && !screen(Shows::Talk) {
            return Shows::Explain;
        }
        // a demon's skills after a battle are drawn by the code the Cathedral
        // and the camp menu have for theirs
        let shows = [Shows::Engage, Shows::Naming, Shows::LevelUp, Shows::Whisper, Shows::Points, Shows::Results, Shows::Cathedral, Shows::Title, Shows::Menu, Shows::NewSkill, Shows::Raised, Shows::Battle, Shows::Shop, Shows::Talk, Shows::Place, Shows::Map]
            .into_iter()
            .find(|&shows| screen(shows))
            .unwrap_or(Shows::Other);
        match shows {
            // a level up asking to proceed, then its Yes or No, and one still
            // coming in
            Shows::LevelUp if screen(Shows::LevelChoice) => Shows::LevelChoice,
            Shows::LevelUp if screen(Shows::LevelAsk) || ruled(HudMark::Ready) && !marked(HudMark::Ready) => Shows::LevelAsk,
            // a demon's skills while the top screen shows its new level
            Shows::NewSkill if screen(Shows::Raised) => Shows::Raised,
            // the title screen's Load list (its routines also run in the camp
            // menu)
            Shows::Title if screen(Shows::Load) && screen(Shows::Empty) => Shows::Empty,
            Shows::Title if screen(Shows::Load) => Shows::Load,
            // its Audio Settings, opened over the title's menu
            Shows::Title if screen(Shows::Sound) => Shows::Sound,
            // the Cathedral's fusion going on, then its pages about a demon
            Shows::Cathedral if screen(Shows::Fusing) => Shows::Fusing,
            Shows::Cathedral if screen(Shows::Demon) => Shows::Demon,
            // a shop's arms and armour, the top screen showing who would wear
            // them as the camp menu's equipment does
            Shows::Shop if screen(Shows::Demon) => Shows::Equip,
            // the quests where they are given, laid out as the camp menu's
            Shows::Other if marked(HudMark::Quests) => Shows::Quest,
            Shows::Shop if screen(Shows::Talk) && ruled(HudMark::Goods) && !marked(HudMark::Goods) => Shows::Talk,
            Shows::Title if ruled(HudMark::TitleMenu) && !marked(HudMark::TitleMenu) => Shows::Intro,
            // the camp menu's skills and status, the top screen showing a
            // demon's stats, and whatever else it has beside those (its
            // profile, which runs the quest list's code too)
            Shows::Menu if screen(Shows::Apps) => Shows::Apps,
            Shows::Menu if marked(HudMark::Plain) => Shows::Menu,
            Shows::Menu if screen(Shows::Skills) => Shows::Skills,
            Shows::Menu if screen(Shows::Status) => Shows::Status,
            // its saves, whose slots are drawn as its equipment is
            Shows::Menu if screen(Shows::Equip) && screen(Shows::Empty) => Shows::Empty,
            Shows::Menu if screen(Shows::Equip) => Shows::Equip,
            Shows::Menu if screen(Shows::Demon) => Shows::Status,
            Shows::Menu if screen(Shows::Quest) => Shows::Quest,
            // a battle stopped for words; its effects looked up, all on the
            // top screen; with its command menu closed it plays its attacks;
            // with it open, it may be choosing a target, or not be there yet
            Shows::Battle if screen(Shows::Parley) => Shows::Parley,
            Shows::Battle if screen(Shows::Effects) => Shows::Effects,
            // choosing whom of the party something is for
            Shows::Battle if screen(Shows::Ally) => Shows::Ally,
            // a level up's page opening or going, its list not on the bottom
            // screen: nothing of that, as for a demon's
            Shows::Battle if screen(Shows::Demon) && ruled(HudMark::Commands) && !marked(HudMark::Commands) => Shows::Raised,
            Shows::Battle if ruled(HudMark::Commands) && !marked(HudMark::Commands) => Shows::Action,
            Shows::Battle if screen(Shows::Target) => Shows::Target,
            Shows::Battle if ruled(HudMark::Ready) && !marked(HudMark::Ready) => Shows::Opening,
            // the field before its minimap is drawn
            Shows::Map if ruled(HudMark::Minimap) && !marked(HudMark::Minimap) => Shows::MapLoading,
            shows => shows,
        }
    }

    /// whether a frame that ran these shows the game's line of news.
    pub fn info(&self, tasks: &[u32], sheets: &[u32], callers: &[u32]) -> bool {
        self.marks(HudMark::Info, tasks, sheets, callers)
    }

    fn marks(&self, mark: HudMark, tasks: &[u32], sheets: &[u32], callers: &[u32]) -> bool {
        self.rules.iter().any(|&(what, kind, value)| what == mark && [tasks, sheets, callers][kind as usize].contains(&value))
    }
}

/// [MIKADO] HUD: how the HUD layout shows a kind of screen, see
/// HudLayouts::plan.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct HudPlan {
    /// the pieces of the bottom screen over the top one; none for the whole
    /// bottom screen in a corner.
    pub pieces: Vec<HudPiece>,
    /// both screens side by side, each whole.
    pub split: bool,
    /// nothing of the bottom screen.
    pub hide: bool,
    /// the pieces float, their backdrops left out.
    pub float: bool,
    /// a flat colour left out of the floating pieces, in these rows only.
    pub key: Option<(u32, Option<(u32, u32)>)>,
    /// what the bottom screen splits at, while its pieces float.
    pub over: Option<Split>,
    /// the textures whose dark text turns light, while the pieces float.
    pub lift: Vec<u64>,
    /// the backdrops left out while the pieces float: everyone's, then the
    /// kind's own.
    pub backdrops: Vec<u64>,
    /// how the top screen's scene shows, while the kind lays the top screen
    /// out anew too, its parts among the pieces.
    pub scene: Option<HudScene>,
    /// the texture of the game's speech bubble, see HudLayouts::speech.
    pub speech: u64,
    /// the texture of its row of buttons, shown as plain hints, and whether
    /// they lie where the game's window for its own messages goes.
    pub hints: Option<u64>,
    pub hints_low: bool,
    /// the texture of the frame around a battle's chosen card, left out.
    pub glow: Option<u64>,
    /// what only adds light after the split shines on what is under it.
    pub light: bool,
}

impl HudPlan {
    /// the top screen's parts the plan needs, see hud::parts::want.
    pub fn parts(&self) -> Option<Wants> {
        let any = |source: PieceSource| self.pieces.iter().any(|piece| piece.source == source);
        let in_place = self.pieces.iter().any(|piece| piece.source == PieceSource::Speech && piece.wide);
        self.scene.map(|scene| Wants { art: any(PieceSource::Art), speech: if any(PieceSource::Speech) { self.speech } else { 0 }, painted: scene.painted, past: scene.past, tail: in_place, sides: scene.sides })
    }

    /// the pieces along the foot of the window put above the game's own line
    /// of news there, unless the top screen is laid out anew itself.
    pub fn above_info(&mut self) {
        /// how high that is, in the top screen's pixels.
        const LINE: f32 = 20.0;
        if self.scene.is_none() {
            for piece in self.pieces.iter_mut().filter(|piece| piece.align[1] == 1.0) {
                piece.offset[1] -= LINE;
            }
        }
    }
}

impl HudLayouts {
    /// [MIKADO] HUD: how a kind shows: whole when F7 asked for the whole
    /// bottom screen, sorted once a screen has been told apart (before that
    /// it shows whole too), in the HUD layout or another one (the pieces
    /// float only in it), the minimap's part the settings' (x, y, width,
    /// height in the console's pixels).
    pub fn plan(&self, shows: Shows, whole: bool, sorted: bool, hud_layout: bool, map: [f32; 4]) -> HudPlan {
        // the field's map asked for whole is big in the middle instead
        let (shows, whole) = match shows {
            Shows::Map if whole && sorted && hud_layout && self.pieces.contains_key(&Shows::BigMap) => (Shows::BigMap, false),
            shows => (shows, whole),
        };
        let mut pieces = if whole || !sorted { Vec::new() } else { self.pieces(shows) };
        // the minimap's part of the bottom screen is the settings'
        if matches!(shows, Shows::Map | Shows::BigMap) {
            for piece in &mut pieces {
                piece.src = map;
            }
        }
        let hide = !whole && self.hide.contains(&shows);
        // with nothing shown it floats too, for the next kind's pieces to be
        // cut from a picture that did
        let float = hud_layout && (!pieces.is_empty() || hide) && !self.solid.contains(&shows);
        // the top screen's parts show only over its scene
        let scene = self.scenes.get(&shows).copied().filter(|_| float);
        /// the game's window for its own messages where the game has it, along
        /// the foot of the screen.
        const WINDOW: [f32; 4] = [0.0, 178.0, 400.0, 62.0];
        // the row of buttons by itself, down where that goes
        let low = pieces.iter().position(|piece| {
            let top = piece.align[1] * (240.0 - piece.src[3] * piece.scale) + piece.offset[1];
            piece.source == PieceSource::Bottom && piece.src[1] >= 215.0 && top >= WINDOW[1]
        });
        if scene.is_none() {
            pieces.retain(|piece| piece.source == PieceSource::Bottom);
        } else if !pieces.iter().any(|piece| piece.source == PieceSource::Message) {
            // over the page, under its buttons
            let window = HudPiece { source: PieceSource::Message, src: WINDOW, align: [0.0, 1.0], scale: 1.0, wide: true, ..HudPiece::default() };
            pieces.insert(low.unwrap_or(pieces.len()), window);
        }
        HudPlan {
            scene,
            speech: self.speech,
            hints: self.hints.get(&shows).copied().filter(|_| float),
            hints_low: scene.is_some() && low.is_some(),
            glow: self.glows.get(&shows).copied().filter(|_| float),
            light: float && self.lights.contains(&shows),
            split: !whole && self.split.contains(&shows),
            hide,
            key: self.keys.get(&shows).copied().filter(|_| float),
            over: self.splits.get(&shows).copied().filter(|_| float),
            lift: self.lifts.get(&shows).cloned().filter(|_| float).unwrap_or_default(),
            backdrops: self.backdrops.iter().chain(self.kind_backdrops.get(&shows).into_iter().flatten().filter(|_| float)).copied().collect(),
            float,
            pieces,
        }
    }
}

/// [MIKADO] HUD: whether a bottom screen drawn from these many textures is
/// blank, next to nothing drawn on it (the plain background during dialogue),
/// so it hides rather than covering the text: at most 3. none at all is the
/// black it shows while the top screen plays a video.
pub fn blank(textures: usize) -> bool {
    textures <= 3
}

/// [MIKADO] HUD: a comma-separated list of hex values as recordings,
/// reports and harvested snapshots write them (`top:` before a sheet or
/// caller drawn on the top screen), what can't be read left out.
pub fn parse_list(text: &str) -> Vec<u32> {
    text.split(',').map(str::trim).filter_map(parse_tagged).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plan_floats_the_kind_s_pieces_only_in_the_hud_layout() {
        let layouts = HudLayouts::parse("battle 0 0 10 10 0 0 0 0 1\nbattle key BDBEBD 148 188\nbattle over 148 188\n");
        let plan = layouts.plan(Shows::Battle, false, true, true, [0.0; 4]);
        assert!(plan.float && plan.pieces.len() == 1);
        assert_eq!(plan.key, Some((0xBDBEBD, Some((148, 188)))));
        assert_eq!(plan.over, Some(Split::Bar(148, 188)));
        let place = HudLayouts::parse("place over list\nplace 0 10 212 178 0 0 6 19.6 0.8 over\n").plan(Shows::Place, false, true, true, [0.0; 4]);
        assert_eq!((place.over, place.pieces.len(), place.pieces[0].layer), (Some(Split::List), 1, 2), "the line that splits is no piece");
        let other = layouts.plan(Shows::Battle, false, true, false, [0.0; 4]);
        assert!(!other.float && other.key.is_none() && other.over.is_none(), "no floating outside the HUD layout");
        assert!(layouts.plan(Shows::Battle, true, true, true, [0.0; 4]).pieces.is_empty(), "whole as F7 asked");
        assert!(layouts.plan(Shows::Battle, false, false, true, [0.0; 4]).pieces.is_empty(), "whole before anything is told apart");
    }

    #[test]
    fn a_plan_gives_the_map_the_settings_part_and_splits_or_hides() {
        let layouts = HudLayouts::parse("map 80 39 160 160 0 1 6 -6 0.5\ncathedral split\nintro hide\nmenu solid\nmenu 0 0 320 240 0.5 0 0 22 0.88\n");
        assert_eq!(layouts.plan(Shows::Map, false, true, true, [1.0, 2.0, 30.0, 40.0]).pieces[0].src, [1.0, 2.0, 30.0, 40.0]);
        assert!(layouts.plan(Shows::Cathedral, false, true, true, [0.0; 4]).split);
        assert!(!layouts.plan(Shows::Cathedral, true, true, true, [0.0; 4]).split, "not while whole");
        let intro = layouts.plan(Shows::Intro, false, false, true, [0.0; 4]);
        assert!(intro.hide && intro.float && intro.pieces.is_empty(), "nothing shown, but afloat for what comes next");
        assert!(!layouts.plan(Shows::Intro, true, true, true, [0.0; 4]).float, "whole as F7 asked");
        let menu = layouts.plan(Shows::Menu, false, true, true, [0.0; 4]);
        assert!(!menu.float && menu.pieces.len() == 1, "a solid kind's pieces as they are drawn");
    }

    #[test]
    fn the_whole_map_is_the_big_one_in_the_middle() {
        let layouts = HudLayouts::parse("map 3 16 292 206 0 1 6 -6 0.5\nbigmap 3 16 292 206 0.5 0.5 0 0 1 plate\nmenu 0 0 320 240 0.5 0 0 22 0.88\n");
        let part = [4.0, 20.0, 280.0, 200.0];
        let big = layouts.plan(Shows::Map, true, true, true, part);
        assert!(big.float && big.pieces.len() == 1 && big.pieces[0].plate);
        assert_eq!((big.pieces[0].align, big.pieces[0].src), ([0.5, 0.5], part), "the settings' part of it, as the small one");
        assert_eq!(layouts.plan(Shows::Map, false, true, true, part).pieces[0].align, [0.0, 1.0], "the small one unasked");
        assert!(layouts.plan(Shows::Menu, true, true, true, part).pieces.is_empty(), "any other screen whole in its corner");
        assert!(layouts.plan(Shows::Map, true, true, false, part).pieces.is_empty(), "as the map's is in another layout");
    }

    #[test]
    fn a_row_of_buttons_at_the_foot_goes_over_the_message_there() {
        let sources = |text: &str| {
            let plan = HudLayouts::parse(text).plan(Shows::Quest, false, true, true, [0.0; 4]);
            (plan.hints_low, plan.pieces.iter().map(|piece| (piece.source, piece.src[1])).collect::<Vec<_>>())
        };
        let (low, pieces) = sources("quest scene\nquest 0 0 320 221 0 0 5 85 0.61\nquest 0 221 320 19 1 0 -2 221 0.8\n");
        assert_eq!(pieces, [(PieceSource::Bottom, 0.0), (PieceSource::Message, 178.0), (PieceSource::Bottom, 221.0)]);
        assert!(low, "its words dark on the message's white");
        let (low, pieces) = sources("quest scene\nquest 0 221 320 19 0 0 4 154 0.7\n");
        assert_eq!(pieces, [(PieceSource::Bottom, 221.0), (PieceSource::Message, 178.0)]);
        assert!(!low, "a row higher up is clear of it");
    }

    #[test]
    fn a_page_past_a_texture_and_a_light_over_the_split_are_read() {
        let layouts = HudLayouts::parse("quest scene 0 0.8 0 past 2C\nquest frame 0 0 400 81 0 0 0 0 1 wide\nally 0 0 10 10 0 0 0 0 1 over\nally over 148 188 light\nbattle 0 0 10 10 0 0 0 0 1 over\nbattle over 148 188\n");
        let plan = |shows| layouts.plan(shows, false, true, true, [0.0; 4]);
        assert_eq!(plan(Shows::Quest).parts(), Some(Wants { past: 0x2C, ..Wants::default() }));
        assert_eq!(plan(Shows::Quest).scene.map(|scene| scene.bright), Some(0.8));
        assert_eq!([Shows::Ally, Shows::Battle].map(|shows| (plan(shows).over, plan(shows).light)), [(Some(Split::Bar(148, 188)), true), (Some(Split::Bar(148, 188)), false)]);
    }

    #[test]
    fn a_kind_with_a_scene_lays_the_top_screen_out_too() {
        let layouts = HudLayouts::parse("speech 4A\nquest scene 10 0.8 6 0.5 120 painted E7\nquest top 390 0 400 238 1 0.5 -4 0 0.6\nquest frame 0 0 400 24 0 0 0 0 1 wide\nquest 0 0 320 188 0 0 0 0 0.556 clear\nmenu top 0 0 10 10 0 0 0 0 1\nmenu 0 0 320 240 0.5 0 0 22 0.88\nstatus scene\nstatus art 0 0 400 240 1 0 0 0 1\nstatus speech 0 0 400 240 1 1 0 0 0.6\n");
        let plan = layouts.plan(Shows::Quest, false, true, true, [0.0; 4]);
        assert_eq!(plan.scene, Some(HudScene { shift: 10.0, bright: 0.8, blur: 6.0, shade: [0.5, 120.0], painted: 0xE7, past: 0, sides: 0 }));
        assert_eq!(plan.parts(), Some(Wants { painted: 0xE7, ..Wants::default() }));
        assert_eq!(plan.pieces.iter().map(|piece| piece.source).collect::<Vec<_>>(), [PieceSource::Top, PieceSource::Frame, PieceSource::Bottom, PieceSource::Message], "the game's own message over the page unasked");
        assert_eq!(plan.pieces[0].src, [390.0, 0.0, 10.0, 238.0], "kept inside the top screen, wider than the bottom one");
        assert!(plan.pieces[1].wide && plan.pieces[2].clear && !plan.pieces[2].wide);
        let menu = layouts.plan(Shows::Menu, false, true, true, [0.0; 4]);
        assert!(menu.scene.is_none() && menu.parts().is_none() && menu.pieces.len() == 1, "no piece of the top screen without its scene");
        let status = layouts.plan(Shows::Status, false, true, true, [0.0; 4]);
        assert_eq!(status.scene, Some(HudScene { shift: 0.0, bright: 1.0, blur: 0.0, shade: [0.0, 200.0], painted: 0, past: 0, sides: 0 }));
        assert_eq!(status.parts(), Some(Wants { art: true, speech: 0x4A, ..Wants::default() }), "its art apart, and what is said");
        let other = layouts.plan(Shows::Quest, false, true, false, [0.0; 4]);
        assert!(other.scene.is_none() && other.pieces.len() == 1, "only in the HUD layout");
        let placed = HudLayouts::parse("quest scene\nquest message 0 100 400 140 1 1 0 0 0.5\n").plan(Shows::Quest, false, true, true, [0.0; 4]);
        assert!(placed.pieces.len() == 1 && placed.pieces[0].scale == 0.5, "its message where the layout says");
    }

    #[test]
    fn a_choice_to_make_is_a_piece_of_rows_over_the_split() {
        let text = "talk scene 56 1 0 painted E7 36\ntalk over 45 163\ntalk speech 0 0 400 240 0 0 0 0 1 wide\ntalk 0 42 320 124 0 1 0 -84 0.85 over rows plate\n";
        let plan = HudLayouts::parse(text).plan(Shows::Talk, false, true, true, [0.0; 4]);
        assert_eq!(plan.over, Some(Split::Bar(45, 163)));
        assert_eq!(plan.parts(), Some(Wants { painted: 0xE7, tail: true, sides: 36, ..Wants::default() }), "the bubble where the game has it, its tail along with the scene");
        let rows: Vec<&HudPiece> = plan.pieces.iter().filter(|piece| piece.rows).collect();
        assert!(rows.len() == 1 && rows[0].plate && rows[0].layer == 2 && !rows[0].clear);
        let moved = HudLayouts::parse("talk scene 56\ntalk speech 0 0 400 240 1 1 0 0 0.66\n").plan(Shows::Talk, false, true, true, [0.0; 4]);
        assert!(!moved.parts().unwrap().tail, "a bubble put elsewhere keeps its own");
    }

    #[test]
    fn a_screen_of_a_few_textures_is_blank() {
        assert!(blank(0), "black, as under a video");
        assert!(blank(1) && blank(3));
        assert!(!blank(4));
    }

    #[test]
    fn lists_read_back_as_they_are_written() {
        assert_eq!(parse_list("1E9414,top:116BDC, 28 ,zz,"), vec![0x1E9414, 0x116BDC | TOP, 0x28]);
        assert!(parse_list("").is_empty());
        let written: Vec<String> = [0x2F159C, 0x116E40 | TOP].iter().map(|&value| super::super::tagged_hex(value)).collect();
        assert_eq!(parse_list(&written.join(",")), vec![0x2F159C, 0x116E40 | TOP]);
    }
}
