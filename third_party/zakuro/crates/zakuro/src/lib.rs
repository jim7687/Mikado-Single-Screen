//! Zakuro's frontend, a window showing the library of games or a game with
//! a menu over it, and the loop that drives the emulated console one frame
//! at a time.

mod audio;
mod camera;
mod cli;
mod gamepad;
mod gui;
mod harvest;
mod input;
mod library;
mod menus;
mod microphone;
mod present;
mod pro_controller;
mod recompile;
mod report;
mod settings;
mod skin;
mod zig;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use winit::application::ApplicationHandler;
use winit::event::{ElementState, KeyEvent, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Fullscreen, Window, WindowId};

use zakuro_common::Screen;
use zakuro_core::{loader, Config, FrameOutcome, System};
use zakuro_gpu::{layout, GpuScreen, Overlay, PresentError, RendererKind, ScreenImage};

use gui::Gui;
use input::Keyboard;
use library::Library;
use menus::{Action, Menus};
use present::Backend;
use recompile::{Job, Stage, Toolchain, Wanted};
use settings::{CameraSource, MicrophoneSource, Renderer, Screens, Settings};

pub use zakuro_core::memory::Memory;
pub use zakuro_gpu::hud::{note_drawing as note_game_drawing, note_sprites as note_game_sprites, note_task as note_game_task}; // [MIKADO] HUD
pub use zakuro_core::recompiled::Linked;

use crate::settings::Orientation;

/// what a program built on Zakuro shows over its game, worked out from the
/// game's memory: a line kept in a corner, and a notice shown for a moment.
/// a recompiled game can show what the game keeps hidden this way, its
/// alignment, a timer, without drawing into the game's own screens.
pub trait GameOverlay {
    /// called after each frame the game runs, with its memory.
    fn frame(&mut self, memory: &mut Memory) -> OverlayText;
}

/// what a GameOverlay shows after a frame.
#[derive(Default, Clone, Debug, PartialEq, Eq)]
pub struct OverlayText {
    /// a line in the bottom right corner while it is some.
    pub corner: Option<String>,
    /// a notice at the top for a moment, as a saved state's.
    pub notice: Option<String>,
}

/// runs the emulator as the command line says, on recompiled code linked
/// into the program when there is some.
pub fn run(linked: Option<Linked>) {
    run_with(linked, None)
}

/// runs the emulator as run does, with an overlay over the game.
pub fn run_with(linked: Option<Linked>, overlay: Option<Box<dyn GameOverlay>>) {
    report::init();

    let options = match cli::parse() {
        Ok(options) => options,
        Err(message) => {
            eprintln!("zakuro: {message}");
            std::process::exit(2);
        }
    };
    let mut settings = Settings::load();
    // the console's own number, made the first time and kept, which tells
    // it apart from others over local wireless
    if settings.console_id == 0 {
        use std::hash::{BuildHasher, Hasher};
        let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
        hasher.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |time| time.as_nanos()));
        settings.console_id = hasher.finish() | 1;
        settings.save();
    }

    let data_dir = options.data.clone().map(PathBuf::from).or_else(default_data_dir);
    if let Some(dir) = &data_dir {
        report::to_file(dir);
        bring_saves(dir);
    }

    let mut app = App {
        keyboard: Keyboard::new(settings.keys.clone()),
        gamepads: gamepad::Gamepads::new(settings.pad.clone()),
        scale: options.scale.unwrap_or(settings.scale).max(1),
        layout: settings.layout,
        orientation: settings.orientation,
        top_shape: settings.top_shape,
        options,
        active: settings.clone(),
        settings,
        linked,
        overlay,
        overlay_corner: None,
        skin: Skin::default(),
        hud: Hud::load(),
        library: Library::new(data_dir.clone()),
        data_dir,
        game: None,
        menus: {
            let mut menus = Menus::default();
            menus.slot = 1;
            menus
        },
        jobs: Vec::new(),
        waiting: Vec::new(),
        download_compiler: false,
        gui: None,
        backend: None,
        window: None,
        audio: None,
        mouse_down: false,
        tilting_from: None,
        cursor: (0.0, 0.0),
        cursor_moved: Instant::now(),
        cursor_hidden: false,
        icon_set: false,
        last_title_update: Instant::now(),
        next_frame: Instant::now(),
        skipped: 0,
        shown: 0,
        spent: Spent::default(),
        paused: false,
        fast_forward_key: false,
        fast_forwarding: false,
        next_shown: Instant::now(),
        warned_slow_display: false,
        slow_display_steps: 0,
        stop: false,
        camera: None,
        microphone: None,
        blowing: std::sync::Arc::default(),
        room_server: None,
        room: None,
        dlp_guest: None,
        dlp_own: None,
        wireless_reboot: None,
        maximized_before_full_screen: false,
        resize_after_full_screen: false,
    };

    if let Some(frames) = app.options.headless {
        app.run_headless(frames);
        return;
    }

    if let Some(folder) = app.settings.games.clone() {
        app.library.scan(&folder);
    }
    app.audio = if app.options.mute {
        None
    } else {
        audio::Audio::open(zakuro_core::AUDIO_SAMPLE_RATE).inspect_err(|error| log::warn!("no sound, {error}")).ok()
    };
    app.apply_volume();

    let event_loop = EventLoop::new().expect("create an event loop");
    event_loop.set_control_flow(ControlFlow::Poll);
    if let Err(error) = event_loop.run_app(&mut app) {
        eprintln!("zakuro: {error}");
    }
    // [MIKADO] HUD: what the single-screen layout saw last, before it closes
    zakuro_gpu::hud::save_seen();
}

/// opens a folder in the system's file manager.
fn show_folder(folder: &Path) {
    let program = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    match std::process::Command::new(program).arg(folder).spawn() {
        // waited for so it leaves nothing behind when it closes
        Ok(mut child) => drop(std::thread::spawn(move || child.wait())),
        Err(error) => log::warn!("showing {}: {error}", folder.display()),
    }
}

/// the system's place for a program's data.
fn default_data_dir() -> Option<PathBuf> {
    // [MIKADO] T070: the portable install's save folder
    if let Some(save) = zakuro_common::portable::save() {
        return Some(save);
    }
    let var = |name: &str| std::env::var_os(name).filter(|value| !value.is_empty()).map(PathBuf::from);
    let dir = if cfg!(windows) {
        var("APPDATA")
    } else if cfg!(target_os = "macos") {
        var("HOME").map(|home| home.join("Library/Application Support"))
    } else {
        var("XDG_DATA_HOME").or_else(|| var("HOME").map(|home| home.join(".local/share")))
    };
    dir.map(|dir| dir.join("zakuro"))
}

/// how long ago a state was saved, as a person would say it.
fn ago(time: std::time::SystemTime) -> String {
    let seconds = time.elapsed().map_or(0, |elapsed| elapsed.as_secs());
    match seconds {
        0..60 => "saved just now".into(),
        60..120 => "saved a minute ago".into(),
        120..3600 => format!("saved {} minutes ago", seconds / 60),
        3600..7200 => "saved an hour ago".into(),
        7200..86400 => format!("saved {} hours ago", seconds / 3600),
        86400..172800 => "saved yesterday".into(),
        _ => format!("saved {} days ago", seconds / 86400),
    }
}

/// saves Zakuro kept in the working directory before it had a place for
/// them, copied there the first time. the old ones stay as they were.
fn bring_saves(data: &Path) {
    let (old, new) = (Path::new("user"), data.join("user"));
    if new.exists() || !old.is_dir() {
        return;
    }
    // a copy cut short is left under another name, and tried again
    let partial = data.join("user.copying");
    let copied = std::fs::remove_dir_all(&partial)
        .or_else(|error| if error.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(error) })
        .and_then(|()| copy_dir(old, &partial))
        .and_then(|()| std::fs::rename(&partial, &new));
    match copied {
        Ok(()) => log::info!("copied the saves in ./user to {}, the old ones stay as they were", new.display()),
        Err(error) => log::warn!("could not copy the saves in ./user to {}, {error}", new.display()),
    }
}

fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

/// builds a System with no title loaded and both screens filled with a
/// solid color, to check the presentation path (framebuffer config -> guest
/// memory -> window) in isolation from any title's boot logic, and that the
/// GPU starts, which a packed release is tried with.
fn paint_test_pattern(config: Config) -> System {
    use zakuro_core::memory::{MemoryRegion, MemoryState, Permission};

    let mut system = System::new(config);
    if system.config.hardware_renderer {
        match system.gpu.enable_hardware_renderer(system.config.resolution, system.config.device.clone(), None) {
            Ok(name) => log::info!("the 3D draws on {name}"),
            Err(error) => log::warn!("the 3D can't draw on the GPU, {error}"),
        }
    }

    // ABGR in memory for format 0 (Rgba8), red = 00 00 00 FF?
    let paint = |system: &mut System, screen: Screen, rgba: [u8; 4]| {
        let width = screen.width();
        let height = screen.height();
        let stride = height * 4;
        let size = stride * width;

        let block = system
            .memory
            .phys
            .allocate(MemoryRegion::Base, size)
            .expect("allocate test pattern framebuffer");

        let vaddr = zakuro_core::services::gsp::physical_to_virtual(system, block.addr);
        system.memory.map(
            vaddr,
            block.addr,
            size,
            Permission::READ | Permission::WRITE,
            MemoryState::Shared,
        );

        let mut pixel = [0u8; 4];
        pixel[3] = rgba[0]; // r
        pixel[2] = rgba[1]; // g
        pixel[1] = rgba[2]; // b
        pixel[0] = rgba[3]; // a
        let mut data = Vec::with_capacity(size as usize);
        for _ in 0..(size / 4) {
            data.extend_from_slice(&pixel);
        }
        system.memory.write_physical(block.addr, &data);

        let index = match screen {
            Screen::Top => 0,
            Screen::Bottom => 1,
        };
        system.set_framebuffer(index, 0, block.addr, block.addr, stride, 0);
    };

    paint(&mut system, Screen::Top, [220, 40, 40, 255]); // red
    paint(&mut system, Screen::Bottom, [40, 90, 220, 255]); // blue
    system
}

/// [MIKADO] HUD: one step of a headless script.
enum ScriptStep {
    /// buttons held for so many frames.
    Press(zakuro_core::services::hid::PadState, u64, (f32, f32)),
    /// F7 pressed: all of the bottom screen, or back to the layout.
    Whole,
    /// both screens saved as <name>-top.png and <name>-bottom.png in shots
    /// under the Mikado folder (MIKADO_ROOT), at twice the console's size.
    Shot(String),
    /// the bottom screen drawn bare from here on, as its pieces would float
    /// for a kind: config\hud_layouts.txt's backdrops left out, the kind's
    /// lifted text lifted; `bare off` draws it whole again.
    Bare(Option<String>),
    /// the next bottom screen's draws and textures written to shots/<name>-probe.
    Probe(String),
    ProbeTop(String),
    /// what the window would show now, saved as shots/<name>.png, for so
    /// many frames running (<name>-000.png on) when it's more than one.
    Final(String, u64),
    /// the window's size from here on, 1920x1080 before.
    Window(u32, u32),
    /// a save state, as shots/<name>.state, for MIKADO_STATE.
    State(String),
    /// other layouts from here on, from a file under the Mikado folder
    /// written like config\hud_layouts.txt, to compare some in one run.
    Layouts(String),
    /// a stretch of the game's memory, as shots/<name>.bin.
    Dump(String, u32, u32),
    /// bytes written into the game's memory.
    Poke(u32, Vec<u8>),
}

/// [MIKADO] HUD: a headless script's steps, a line each, `#` starting a note:
///   <frame> press <button>... [hold <frames>]   (a b x y l r up down left right
///                                                start select zl zr; held 6 frames)
///   <frame> shot <name>             both screens, <name>-top.png and -bottom.png
///   <frame> final <name> [<frames>] what the window would show
///   <frame> window <width> <height>
///   <frame> state <name>
///   <frame> layouts <file>
///   <frame> dump <name> <from> <length>   the game's memory, both in hex
///   <frame> poke <address> <byte>...       writes into it, all in hex
///   <frame> f7                      what F7 does
/// so screens can be reached and looked at without a window or anyone playing.
fn headless_script(text: &str) -> Vec<(u64, ScriptStep)> {
    use zakuro_core::services::hid::PadState;
    let mut steps = Vec::new();
    for line in text.lines() {
        let words: Vec<&str> = line.split('#').next().unwrap_or("").split_whitespace().collect();
        let Some(frame) = words.first().and_then(|word| word.parse::<u64>().ok()) else { continue };
        match words.get(1).copied() {
            Some("bare") => steps.push((frame, ScriptStep::Bare(words.get(2).filter(|&&kind| kind != "off").map(|kind| (*kind).to_owned())))),
            Some("f7") => steps.push((frame, ScriptStep::Whole)),
            Some("probetop") => {
                if let Some(name) = words.get(2) {
                    steps.push((frame, ScriptStep::ProbeTop((*name).to_owned())));
                }
            }
            Some("probe") => {
                if let Some(name) = words.get(2) {
                    steps.push((frame, ScriptStep::Probe((*name).to_owned())));
                }
            }
            Some("shot") => {
                if let Some(name) = words.get(2) {
                    steps.push((frame, ScriptStep::Shot((*name).to_owned())));
                }
            }
            Some("final") => {
                if let Some(name) = words.get(2) {
                    let count = words.get(3).and_then(|word| word.parse().ok()).unwrap_or(1);
                    steps.push((frame, ScriptStep::Final((*name).to_owned(), count)));
                }
            }
            Some("window") => {
                if let (Some(width), Some(height)) = (words.get(2).and_then(|word| word.parse().ok()), words.get(3).and_then(|word| word.parse().ok())) {
                    steps.push((frame, ScriptStep::Window(width, height)));
                }
            }
            Some("state") => {
                if let Some(name) = words.get(2) {
                    steps.push((frame, ScriptStep::State((*name).to_owned())));
                }
            }
            Some("layouts") => {
                if let Some(name) = words.get(2) {
                    steps.push((frame, ScriptStep::Layouts((*name).to_owned())));
                }
            }
            Some("dump") => {
                let hex = |at: usize| words.get(at).and_then(|word| u32::from_str_radix(word, 16).ok());
                if let (Some(name), Some(from), Some(length)) = (words.get(2), hex(3), hex(4)) {
                    steps.push((frame, ScriptStep::Dump((*name).to_owned(), from, length)));
                }
            }
            Some("poke") => {
                let hex = |word: &&str| u32::from_str_radix(word, 16).ok();
                if let Some(to) = words.get(2).and_then(hex) {
                    steps.push((frame, ScriptStep::Poke(to, words[3..].iter().filter_map(hex).map(|byte| byte as u8).collect())));
                }
            }
            Some("press") => {
                let mut buttons = PadState::empty();
                let mut circle = (0.0f32, 0.0f32);
                let mut hold = 6;
                let mut rest = words[2..].iter();
                while let Some(&word) = rest.next() {
                    buttons |= match word.to_ascii_lowercase().as_str() {
                        "a" => PadState::A,
                        "b" => PadState::B,
                        "x" => PadState::X,
                        "y" => PadState::Y,
                        "l" => PadState::L,
                        "r" => PadState::R,
                        "zl" => PadState::ZL,
                        "zr" => PadState::ZR,
                        "start" => PadState::START,
                        "select" => PadState::SELECT,
                        "up" => PadState::UP,
                        "down" => PadState::DOWN,
                        "left" => PadState::LEFT,
                        "right" => PadState::RIGHT,
                        "cup" => { circle.1 = 1.0; PadState::empty() }
                        "cdown" => { circle.1 = -1.0; PadState::empty() }
                        "cleft" => { circle.0 = -1.0; PadState::empty() }
                        "cright" => { circle.0 = 1.0; PadState::empty() }
                        "hold" => {
                            hold = rest.next().and_then(|word| word.parse().ok()).unwrap_or(hold);
                            PadState::empty()
                        }
                        _ => PadState::empty(),
                    };
                }
                steps.push((frame, ScriptStep::Press(buttons, hold.max(1), circle)));
            }
            _ => {}
        }
    }
    steps
}

/// [MIKADO] HUD: a headless script's bottom screen drawn bare for a kind, or
/// whole again.
fn headless_bare(kind: Option<&str>) {
    let layouts = zakuro_common::portable::config()
        .and_then(|config| std::fs::read_to_string(config.join("hud_layouts.txt")).ok())
        .map(|text| HudLayouts::parse(&text))
        .unwrap_or_else(|| HudLayouts::parse(HUD_LAYOUTS));
    let shows = kind.and_then(zakuro_gpu::hud::Shows::from_name);
    let own = shows.and_then(|shows| layouts.kind_backdrops.get(&shows).cloned()).unwrap_or_default();
    zakuro_gpu::hud::set_backdrops(layouts.backdrops.iter().copied().chain(own).collect());
    zakuro_gpu::hud::set_lifts(shows.and_then(|shows| layouts.lifts.get(&shows).cloned()).unwrap_or_default());
    zakuro_gpu::hud::set_bare(kind.is_some());
}

/// [MIKADO] HUD: saves both screens for a headless script's shot.
fn headless_shot(system: &mut System, name: &str) {
    let Some(dir) = zakuro_common::portable::config().and_then(|config| config.parent().map(|root| root.join("shots"))) else { return };
    let scale = system.gpu.scale();
    for (screen, side) in [(Screen::Top, "top"), (Screen::Bottom, "bottom")] {
        let picture = system.read_screen_scaled(screen);
        let written = std::fs::create_dir_all(&dir)
            .map_err(|error| error.to_string())
            .and_then(|()| harvest::shrunk(&picture, scale))
            .and_then(|image| image.save(dir.join(format!("{name}-{side}.png"))).map_err(|error| error.to_string()));
        match written {
            Ok(()) => println!("shot {name}-{side}"),
            Err(error) => println!("shot {name}-{side} failed, {error}"),
        }
    }
    // what ran in the picture, as hudatlas reads a harvested meta.txt
    let (_, tasks, groups, callers) = zakuro_gpu::hud::signals();
    let list = |values: &[u32]| values.iter().map(|value| format!("{value:X}")).collect::<Vec<_>>().join(",");
    let meta = format!("tasks={}\ngroups={}\ncallers={}\n", list(&tasks), list(&groups), list(&callers));
    let _ = std::fs::write(dir.join(format!("{name}-meta.txt")), meta);
}

impl App {
    /// a run without a window, [MIKADO] HUD: as MIKADO_SCRIPT says, the
    /// single-screen layout followed as in the window, and drawn when the script
    /// asks for what the window would show.
    fn run_headless(&mut self, frames: u64) {
        // [MIKADO] HUD: MIKADO_SCRIPT, presses and pictures at given frames, see
        // headless_script
        let script = std::env::var("MIKADO_SCRIPT").ok().map(|path| headless_script(&std::fs::read_to_string(&path).unwrap_or_default()));
        if script.iter().flatten().any(|step| matches!(step.1, ScriptStep::Final(..))) {
            match Backend::offscreen(1920, 1080) {
                Ok(mut backend) => {
                    backend.set_layout(self.layout.screens());
                    backend.set_orientation(self.orientation.screen_orientation());
                    backend.set_top_width(self.active.top_shape.width());
                    backend.set_scaling(self.active.filter.screens(), self.active.integer_scale);
                    self.backend = Some(backend);
                }
                Err(error) => println!("no pictures of the window, {error}"),
            }
        }
        self.start();
        if self.game.is_none() {
            return;
        }
        let start = Instant::now();
        let mut outcome = FrameOutcome::Completed;
        let mut ran = 0;
        let mut held: Vec<(u64, zakuro_core::services::hid::PadState, (f32, f32))> = Vec::new();
        let mut skin_list: Option<skin::AppList> = None;
        let mut films: Vec<(String, u64, u64)> = Vec::new();
        // [MIKADO] HUD: MIKADO_STATE, a save state (an F12 report's game.state) to start from
        if let (Some(path), Some(game)) = (std::env::var_os("MIKADO_STATE"), &mut self.game) {
            match std::fs::read(&path).map_err(|error| error.to_string()).and_then(|bytes| game.system.load_state(&bytes).map_err(|error| format!("{error}"))) {
                Ok(()) => println!("loaded the state {}", Path::new(&path).display()),
                Err(error) => println!("the state could not be loaded: {error}"),
            }
        }
        let shots = zakuro_common::portable::config().and_then(|config| config.parent().map(|root| root.join("shots")));
        for frame in 0..frames {
            // the layouts go by the frames run, not by how fast they ran
            zakuro_gpu::hud::set_clock(Some(start + FRAME_TIME * frame as u32));
            if let Some(script) = &script {
                for step in script.iter().filter(|step| step.0 == frame) {
                    if let ScriptStep::Final(name, count) = &step.1 {
                        films.push((name.clone(), frame, *count));
                    }
                    if let ScriptStep::Whole = &step.1 {
                        self.toggle_bottom_screen();
                    }
                    if let ScriptStep::Layouts(name) = &step.1 {
                        let text = zakuro_common::portable::config().and_then(|config| std::fs::read_to_string(config.parent()?.join(name)).ok());
                        match text {
                            Some(text) => {
                                self.hud.layouts = HudLayouts::parse(&text);
                                self.apply_hud();
                            }
                            None => println!("no layouts in {name}"),
                        }
                    }
                    let Some(system) = self.game.as_mut().map(|game| &mut game.system) else { break };
                    match &step.1 {
                        ScriptStep::Final(..) | ScriptStep::Layouts(_) | ScriptStep::Whole => {}
                        ScriptStep::Window(width, height) => {
                            if let Some(backend) = &mut self.backend {
                                backend.resize(*width, *height);
                            }
                        }
                        ScriptStep::State(name) => {
                            let saved = system.save_state().and_then(|bytes| {
                                let dir = shots.as_ref().ok_or("no folder for it")?;
                                std::fs::create_dir_all(dir).and_then(|()| std::fs::write(dir.join(format!("{name}.state")), bytes)).map_err(|error| error.to_string())
                            });
                            println!("state {name} {}", saved.err().unwrap_or_else(|| "saved".into()));
                        }
                        ScriptStep::Dump(name, from, length) => {
                            let mut bytes = vec![0u8; *length as usize];
                            system.memory.read_bytes(*from, &mut bytes);
                            let written = shots.as_ref().ok_or_else(|| "no folder for it".to_owned()).and_then(|dir| std::fs::write(dir.join(format!("{name}.bin")), bytes).map_err(|error| error.to_string()));
                            println!("dump {name} {}", written.err().unwrap_or_else(|| "written".into()));
                        }
                        ScriptStep::Poke(to, bytes) => system.memory.write_bytes(*to, bytes),
                        ScriptStep::Press(buttons, hold, circle) => held.push((frame + hold, *buttons, *circle)),
                        ScriptStep::Shot(name) => {
                            headless_shot(system, name);
                            if let (Some(list), Some(dir)) = (&skin_list, zakuro_common::portable::config().and_then(|config| config.parent().map(|root| root.join("shots")))) {
                                if let Some(picture) = skin::render(list).and_then(|pixels| image::RgbaImage::from_raw(skin::WIDTH, skin::HEIGHT, pixels)) {
                                    let _ = picture.save(dir.join(format!("{name}-skin.png")));
                                }
                            }
                        }
                        ScriptStep::Bare(kind) => headless_bare(kind.as_deref()),
                        ScriptStep::ProbeTop(name) => {
                            if let Some(root) = zakuro_common::portable::config().and_then(|config| config.parent().map(Path::to_path_buf)) {
                                zakuro_gpu::hud::request_probe_top(root.join("shots").join(format!("{name}-probe")));
                            }
                        }
                        ScriptStep::Probe(name) => {
                            if let Some(root) = zakuro_common::portable::config().and_then(|config| config.parent().map(Path::to_path_buf)) {
                                zakuro_gpu::hud::request_probe(root.join("shots").join(format!("{name}-probe")));
                            }
                        }
                    }
                }
                films.retain(|&(_, from, count)| from + count > frame);
                for (name, from, count) in &films {
                    let file = if *count == 1 { format!("{name}.png") } else { format!("{name}-{:03}.png", frame - from) };
                    let drawn = self.draw_offscreen().and_then(|(pixels, width, height)| {
                        let dir = shots.as_ref().ok_or("no folder for it")?;
                        std::fs::create_dir_all(dir).map_err(|error| error.to_string())?;
                        image::RgbaImage::from_raw(width, height, pixels).ok_or("no picture")?.save(dir.join(&file)).map_err(|error| error.to_string())
                    });
                    let kind = self.hud.showing.map_or("-", zakuro_gpu::hud::Shows::name);
                    println!("final {file} at {frame}: {kind}{}", drawn.err().map_or(String::new(), |error| format!(", failed, {error}")));
                }
                held.retain(|&(until, _, _)| until > frame);
                let mut input = zakuro_core::services::hid::InputState::default();
                for &(_, buttons, (x, y)) in &held {
                    input.buttons |= buttons;
                    if (x, y) != (0.0, 0.0) {
                        (input.circle_x, input.circle_y) = (x, y);
                    }
                }
                let choosing = self.choosing_ally();
                if let Some(game) = &mut self.game {
                    let input = self.hud.upright.turned(input, choosing);
                    game.system.set_input(touched_by_button(input, &self.hud.modes));
                }
            }
            let Some(system) = self.game.as_mut().map(|game| &mut game.system) else { break };
            outcome = system.run_frame();
            // [MIKADO] the native Burroughs App list (skin.rs), its panel kept
            // with each shot as <name>-skin.png
            if skin::wanted() {
                let (_, _, _, callers) = zakuro_gpu::hud::signals();
                skin_list = skin::read(&mut system.memory, &callers);
            }
            // [MIKADO] HUD: before the picture shows, as in a window
            if self.backend.is_some() {
                self.follow_bottom_screen();
            }
            ran += 1;
            if outcome != FrameOutcome::Completed {
                break;
            }
        }
        let Some(system) = self.game.as_mut().map(|game| &mut game.system) else { return };
        let elapsed = start.elapsed();
        println!("{outcome:?} after {ran} frames in {elapsed:.2?}");
        println!(
            "{:.1} MIPS, {}",
            system.cpu.cycles as f64 / elapsed.as_secs_f64() / 1e6,
            system.status_line()
        );
        if !system.fatal_errors.is_empty() {
            println!("fatal errors: {}", system.fatal_errors.join("; "));
        }
        for (thread, pc, hits) in system.hot_spots(10) {
            println!("  hot {thread:<8} 0x{pc:08X} {hits}");
        }
    }

    /// [MIKADO] HUD: what the window would show now, drawn with none, RGBA.
    fn draw_offscreen(&mut self) -> Result<(Vec<u8>, u32, u32), String> {
        let Some(game) = &mut self.game else { return Err("no game".into()) };
        let Some(backend) = &mut self.backend else { return Err("no presenter".into()) };
        let (((top, top_width, top_height), top_gpu), ((bottom, bottom_width, bottom_height), bottom_gpu)) =
            (shown(&mut game.system, Screen::Top), shown(&mut game.system, Screen::Bottom));
        // a new size takes a turn to come
        for _ in 0..3 {
            let result = backend.present(
                ScreenImage { width: top_width, height: top_height, pixels: &top, gpu: top_gpu },
                ScreenImage { width: bottom_width, height: bottom_height, pixels: &bottom, gpu: bottom_gpu },
                ScreenImage { width: 400, height: 240, pixels: &[], gpu: None },
                &Overlay::default(),
            );
            match result {
                Ok(()) => return backend.picture().ok_or_else(|| "the picture could not be read".into()),
                Err(PresentError::OutOfDate) => {}
                Err(error) => return Err(error.to_string()),
            }
        }
        Err("the size never came".into())
    }
}

/// [MIKADO] HUD: what a game with its update says in place of the single screen.
const NO_SINGLE_SCREEN: &str = "The single screen needs the game without the v1.2.0 update: showing both screens";

/// [MIKADO] HUD: the layout a game gets for the one chosen, see in_force.
fn layout_for(chosen: Screens, updated: bool) -> Screens {
    match chosen {
        Screens::Hud if updated => Screens::Overlay,
        chosen => chosen,
    }
}

/// a game being played.
struct Running {
    system: System,
    path: PathBuf,
    name: String,
    /// the inputs written down, ZAKURO_RECORD=file, for playing the run
    /// back.
    recorder: Option<zakuro_core::replay::Recorder>,
    /// the inputs a recording wrote down, ZAKURO_REPLAY=file, played back in
    /// place of the keyboard's and the controllers', and the frames run.
    replay: Option<zakuro_core::replay::Replay>,
    frame: u64,
    /// frames run since counting_since, for the frame rate.
    frames: u32,
    counting_since: Instant,
    fps: f32,
}

impl Running {
    fn new(system: System, path: PathBuf, name: String) -> Running {
        Running {
            system,
            path,
            name,
            recorder: None,
            replay: None,
            frame: 0,
            frames: 0,
            counting_since: Instant::now(),
            fps: 0.0,
        }
    }

    fn count_frame(&mut self) {
        self.frames += 1;
        let elapsed = self.counting_since.elapsed();
        if elapsed >= Duration::from_millis(500) {
            self.fps = self.frames as f32 / elapsed.as_secs_f32();
            self.frames = 0;
            self.counting_since = Instant::now();
        }
    }
}

/// [MIKADO] the native Burroughs App list (skin.rs): what it shows, its
/// picture when it changed, and the picture on the GPU.
#[derive(Default)]
struct Skin {
    list: Option<skin::AppList>,
    showing: bool,
    picture: Option<Vec<u8>>,
    texture: Option<egui::TextureHandle>,
}

struct App {
    options: cli::Options,
    /// the settings as the user left them, which get saved.
    settings: Settings,
    /// the settings in force, what the running game has of its own over
    /// the general ones, which is all there is without a game.
    active: Settings,
    linked: Option<Linked>,
    /// what the program built on Zakuro shows over the game, and the line it
    /// keeps in the corner now.
    overlay: Option<Box<dyn GameOverlay>>,
    overlay_corner: Option<String>,
    /// [MIKADO] the native Burroughs App list, see skin.rs
    skin: Skin,
    /// [MIKADO] HUD: which screen the bottom one shows and how it is laid
    /// out on the single screen.
    hud: Hud,
    data_dir: Option<PathBuf>,
    game: Option<Running>,
    library: Library,
    menus: Menus,
    jobs: Vec<Job>,
    /// the games waiting for their turn to recompile, the next one first.
    waiting: Vec<Wanted>,
    /// the player said yes to downloading a compiler for the next recompile.
    download_compiler: bool,
    gui: Option<Gui>,
    // backend must be declared (and therefore dropped) before window, Rust
    // drops struct fields in declaration order, and the GL surface's Drop
    // calls eglDestroySurface, which on Wayland does a protocol round-trip
    // against the window's wl_surface.
    backend: Option<Backend>,
    window: Option<Window>,
    keyboard: Keyboard,
    gamepads: gamepad::Gamepads,
    audio: Option<audio::Audio>,
    /// the window's size, times the console's.
    scale: u32,
    /// how the screens are arranged.
    layout: Screens,
    orientation: Orientation,
    /// how wide the top screen shows.
    top_shape: settings::TopShape,
    /// the left button is down, and where the pointer is, in window pixels.
    mouse_down: bool,
    /// where the pointer was when the right button went down, which tilts
    /// the console while held.
    tilting_from: Option<(f32, f32)>,
    cursor: (f32, f32),
    /// [MIKADO] when it last moved, and whether it is hidden since.
    cursor_moved: Instant,
    cursor_hidden: bool,
    /// [MIKADO] the window has the game's icon, or it has none.
    icon_set: bool,
    last_title_update: Instant,
    /// when the next frame is due. frames run to a schedule rather than one
    /// after another, so that a slow one is made up by those after it and
    /// the sound, made as the console runs, keeps up.
    next_frame: Instant,
    /// frames in a row not shown while catching up.
    skipped: u32,
    /// frames shown since the title was last updated.
    shown: u32,
    /// how long emulating and showing frames took since the title was last
    /// updated, for the frame rate's log.
    spent: Spent,
    /// stopped with F1, without the menu.
    paused: bool,
    /// Tab is held down, for fast forward.
    fast_forward_key: bool,
    /// the game runs as fast as it can, its sound left out.
    fast_forwarding: bool,
    /// when fast forward shows its next frame, on a grid at the console's
    /// frame rate.
    next_shown: Instant,
    /// [MIKADO] T022: 120 FPS was asked of a display too slow for it.
    warned_slow_display: bool,
    slow_display_steps: u32,
    stop: bool,
    /// what the running game's cameras were given to see, to give them
    /// another only when the settings change it.
    camera: Option<(CameraSource, Option<PathBuf>)>,
    /// what the running game's microphone was given to hear, the same way.
    microphone: Option<MicrophoneSource>,
    /// set while the blowing key is held, which the microphone hears.
    blowing: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// the room this program holds open, and the one it is in.
    room_server: Option<zakuro_core::room::Server>,
    room: Option<zakuro_core::room::Connection>,
    /// Download Play as a guest, while in a room with no game running.
    dlp_guest: Option<zakuro_core::download_play::Guest>,
    /// the player's own copy of the child joined for, played in place of
    /// one sent.
    dlp_own: Option<PathBuf>,
    /// the network the next game joins as it starts, the host's of a
    /// Download Play child.
    wireless_reboot: Option<[u8; 16]>,
    /// the window was maximized when it went full screen, which leaving
    /// full screen brings back.
    maximized_before_full_screen: bool,
    /// the layout or the scale changed while the window was full screen,
    /// which kept its size, so leaving full screen fits the window to them.
    resize_after_full_screen: bool,
}

/// how long each step of the loop took, its mean and its longest.
#[derive(Default)]
struct Spent {
    emulating: Times,
    showing: Times,
}

#[derive(Default)]
struct Times {
    total: Duration,
    longest: Duration,
    count: u32,
}

impl Times {
    fn add(&mut self, time: Duration) {
        self.total += time;
        self.longest = self.longest.max(time);
        self.count += 1;
    }
}

impl std::fmt::Display for Times {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mean = self.total.as_secs_f64() * 1e3 / self.count.max(1) as f64;
        write!(f, "{mean:.1} ms, at most {:.1}", self.longest.as_secs_f64() * 1e3)
    }
}

/// one 3DS frame, about 16.71 ms.
const FRAME_TIME: Duration =
    Duration::from_nanos(zakuro_core::CYCLES_PER_FRAME * 1_000_000_000 / zakuro_core::kernel::thread::CPU_CLOCK_HZ);
/// how far behind the schedule may fall before it starts over instead of
/// running fast to catch up, after a pause say.
const CATCH_UP_LIMIT: Duration = Duration::from_millis(200);
/// frames that may go unshown in a row while catching up.
const MAX_SKIPPED: u32 = 4;

/// whether a frame goes unshown, the game running behind the schedule with
/// a presenter that waits for the display, and fewer than MAX_SKIPPED
/// unshown before it.
fn skips_showing(playing: bool, behind: bool, waits: bool, skipped: u32) -> bool {
    playing && behind && waits && skipped < MAX_SKIPPED
}

/// [MIKADO] T140: set when the game's "Exit Game" is chosen.
static EXIT_REQUESTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// [MIKADO] T140: closes the game at the next turn of the event loop, as the
/// window's close button does (for the game's own "Exit Game").
/// [MIKADO] T152: whether the port's "Exit Game" items are in the game's menus.
pub fn exit_game() -> bool {
    zakuro_core::mods::exit_game()
}

pub fn request_exit() {
    EXIT_REQUESTED.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// what the player is told when the 3D can't be drawn on the GPU.
const GPU_FALLBACK: &str = "The 3D can't be drawn on the GPU, as Vulkan isn't working on this computer, so it's drawn in software. \
Games run much slower that way, and texture packs are left out. Updating the graphics driver usually fixes it; the log says \
what went wrong. To draw in software without this message, turn off \"Draw the 3D on the GPU\" in Settings, Graphics.";

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        // [MIKADO] T120: DLSS is asked for before the window's device is made
        zakuro_gpu::dlss::want(
            self.settings.upscaler == settings::Upscaler::Dlss,
            self.settings.dlss_mode.mode(),
            self.settings.dlss_model.preset(),
        );
        if self.window.is_some() {
            return;
        }

        let size = self.window_size();
        let attributes = Window::default_attributes().with_title(self.window_title()).with_inner_size(size);
        let renderer = self.options.renderer.unwrap_or(match self.settings.renderer {
            Renderer::Vulkan => RendererKind::Vulkan,
            Renderer::OpenGl => RendererKind::OpenGl,
        });

        let backend = Backend::create(event_loop, attributes.clone(), renderer).or_else(|error| {
            if renderer != RendererKind::Vulkan {
                return Err(error);
            }
            // a machine without a working Vulkan driver still gets a window
            log::warn!("could not start the Vulkan backend, {error}, presenting with OpenGL instead");
            Backend::create(event_loop, attributes, RendererKind::OpenGl)
        });
        match backend {
            Ok((window, mut backend)) => {
                log::info!("presenting with the {} backend", backend.name());
                // [MIKADO] T122: whether DLSS runs here, for the launcher to show
                if zakuro_gpu::dlss::wanted() {
                    if let Some(root) = zakuro_common::portable::root() {
                        let status = if zakuro_gpu::dlss::available() { "ready" } else { "unsupported" };
                        let _ = std::fs::create_dir_all(root.join("cache"));
                        let _ = std::fs::write(root.join("cache").join("dlss_status"), status);
                    }
                }
                backend.set_layout(self.layout.screens());
                backend.set_orientation(self.orientation.screen_orientation());
                backend.set_top_width(self.active.top_shape.width());
                backend.set_scaling(self.active.filter.screens(), self.active.integer_scale);
                backend.set_stereo(self.active.stereo());
                // [MIKADO] T021, T030
                backend.set_vsync(self.active.vsync);
                zakuro_gpu::set_small_screen(self.active.small_screen_size, self.active.small_screen_place.screens());
        { let [x, y, width, height] = self.active.hud_map; zakuro_gpu::set_hud_map(x, y, width, height); zakuro_gpu::set_hud_panel(self.active.hud_panel_size); } // [MIKADO] HUD
                self.gui = Some(Gui::new(&window));
                self.window = Some(window);
                // [MIKADO] T090: full screen from the start, as the launcher sets
                if self.settings.fullscreen {
                    self.toggle_fullscreen();
                }
                self.backend = Some(backend);
                // the game the command line names starts on the device the
                // presenter may lend the renderer, once there is one
                self.start();
            }
            Err(error) => {
                eprintln!("zakuro: could not start the {renderer:?} backend: {error}");
                event_loop.exit();
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        // Tab is fast forward while a game runs, not a key for moving the
        // interface's focus around
        let (tab, repeat) = match &event {
            WindowEvent::KeyboardInput { event, .. } => (event.physical_key == PhysicalKey::Code(KeyCode::Tab), event.repeat),
            _ => (false, false),
        };
        let in_game = self.game.as_ref().is_some_and(|game| game.system.keyboard_request().is_none())
            && !self.menus.over_game();
        // a Tab held down keeps repeating over a message too
        let withheld = tab && (in_game || (repeat && self.game.is_some()));
        let consumed = match (&mut self.gui, &self.window) {
            (Some(gui), Some(window)) if !withheld => gui.event(window, &event),
            _ => false,
        };
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            // keys let go while another window has the keyboard never come
            WindowEvent::Focused(false) => {
                self.fast_forward_key = false;
                self.blow(false);
                self.keyboard.release();
            }
            WindowEvent::Resized(size) => {
                if let Some(backend) = &mut self.backend {
                    backend.resize(size.width, size.height);
                }
            }
            WindowEvent::KeyboardInput { event, .. } => self.key(event, consumed),
            WindowEvent::MouseInput { state, button, .. } => {
                if button == MouseButton::Left {
                    self.mouse_down = state == ElementState::Pressed && !self.pointer_taken(consumed);
                    self.touch();
                }
                if button == MouseButton::Right {
                    let pressed = state == ElementState::Pressed && !self.pointer_taken(consumed);
                    self.tilting_from = pressed.then_some(self.cursor);
                    self.tilt();
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let cursor = (position.x as f32, position.y as f32);
                if std::mem::replace(&mut self.cursor, cursor) != cursor {
                    self.cursor_moved = Instant::now();
                }
                self.touch();
                self.tilt();
            }
            WindowEvent::RedrawRequested => self.step(event_loop),
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        // [MIKADO] T140: the game's own "Exit Game" closes the window as its
        // close button does
        if EXIT_REQUESTED.swap(false, std::sync::atomic::Ordering::Relaxed) {
            log::info!("the game asked to close");
            event_loop.exit();
            return;
        }
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }
}

impl App {
    /// the id of the running game, none without one, or with the test
    /// pattern.
    fn program_id(&self) -> Option<u64> {
        Some(self.game.as_ref()?.system.title.as_ref()?.program_id())
    }

    /// the console's settings for a game, from the command line and the
    /// settings it plays with.
    fn config(&self, settings: &Settings) -> Config {
        let interpret = self.options.interpreter || !settings.recompiled;
        // [MIKADO] T130: the translation, when its folder is there
        let translation = zakuro_common::portable::translations()
            .filter(|_| !settings.translation.is_empty())
            .map(|dir| dir.join(&settings.translation))
            .filter(|dir| dir.is_dir());
        if !settings.translation.is_empty() && translation.is_none() {
            log::warn!("translation {:?} isn't in the translations folder, the game runs in English", settings.translation);
        }
        zakuro_core::mods::set_translation(translation);
        // [MIKADO] T152: the port's Exit Game items, or none
        zakuro_core::mods::set_exit_game(settings.exit_game);
        Config {
            new3ds: self.options.new3ds,
            data_dir: self.data_dir.clone(),
            language: settings.language.code(),
            recompiled: self.options.recompiled.clone().filter(|_| !interpret).map(Into::into),
            linked: self.linked.filter(|_| !interpret),
            find_recompiled: !interpret,
            hardware_renderer: self.options.hardware_rasterizer.unwrap_or(settings.hardware_rasterizer),
            texture_packs: settings.texture_packs,
            // [MIKADO] T041: the icons of the controller connected now
            button_icons: settings.button_icons.folder(self.gamepads.kind()).map(str::to_owned),
            interpolate: settings.frame_interpolation,
            // [MIKADO] T020: three pictures in between at 120
            between: settings.fps.between().max(1),
            enhancements: settings
                .enhancements
                .iter()
                .filter_map(|(id, names)| Some((u64::from_str_radix(id, 16).ok()?, names.clone())))
                .collect(),
            // [MIKADO] T120: with DLSS, the mode's share of the window
            resolution: if zakuro_gpu::dlss::wanted() { self.dlss_scale(settings) } else { settings.resolution },
            device: self.backend.as_ref().and_then(Backend::shared_device),
            username: self.nickname(),
            console_id: settings.console_id,
            slider_3d: settings.slider_3d(),
            ..Config::default()
        }
    }

    /// [MIKADO] T120: the scale DLSS draws the top screen at: its mode's share
    /// of the height the window shows it at.
    fn dlss_scale(&self, settings: &Settings) -> u32 {
        if let Some(window) = &self.window {
            let size = window.inner_size();
            let (top, _) = layout(size.width, size.height, settings.layout.screens(), settings.orientation.screen_orientation(), settings.top_shape.width(), settings.integer_scale);
            if let Some(top) = top {
                zakuro_gpu::dlss::set_output(top.width.round() as u32, top.height.round() as u32);
            }
        }
        let scale = zakuro_gpu::dlss::render_scale(settings.resolution);
        log::info!("DLSS {:?}: the top screen drawn at {scale}x", settings.dlss_mode);
        scale
    }

    /// starts what the command line asks for, the test pattern or a game.
    fn start(&mut self) {
        if self.options.test_pattern {
            // the test pattern has no CPU program to run, paused keeps just
            // presenting what is there
            let system = paint_test_pattern(self.config(&self.settings));
            self.game = Some(Running::new(system, PathBuf::new(), "test pattern".to_owned()));
            self.paused = true;
        } else if let Some(rom) = self.options.rom.clone() {
            if let Err(error) = self.play(Path::new(&rom)) {
                eprintln!("zakuro: {error}");
                std::process::exit(1);
            }
        }
        if self.options.profile {
            if let Some(game) = &mut self.game {
                game.system.enable_profiler();
            }
        }
    }

    /// starts the game at path, in place of any other, with what it has of
    /// its own in the settings.
    fn play(&mut self, path: &Path) -> Result<(), String> {
        // the old game and what it holds on the GPU go first, its sound too,
        // and the overlay's line about it
        self.game = None;
        self.overlay_corner = None;
        if let Some(audio) = &self.audio {
            audio.clear();
        }
        // a Download Play guest goes with the game
        self.dlp_guest = None;
        // one from the command line isn't in the library, or not yet, and
        // a Download Play child listed apart from its game is there with no id
        let known = self.library.games.iter().find(|game| game.path == path && game.problem.is_none()).map(|game| game.program_id);
        let program_id = known.or_else(|| Some(zakuro_fs::Title::load(path).ok()?.program_id()));
        self.active = self.settings.for_game(program_id);
        let started = self.start_game(path);
        if started.is_err() {
            self.active = self.settings.clone();
        } else {
            // [MIKADO] HUD: known once the game is loaded, its update too
            let wanted = self.active.layout;
            self.active = self.in_force();
            if self.active.layout != wanted {
                log::info!("the game runs with its update: {:?} in place of {wanted:?}", self.active.layout);
                self.menus.toast = Some((NO_SINGLE_SCREEN.to_owned(), Instant::now()));
            }
        }
        self.apply_layout();
        started
    }

    /// loads the game at path, which the settings in force are for.
    fn start_game(&mut self, path: &Path) -> Result<(), String> {
        let mut config = self.config(&self.active);
        config.wireless_reboot = self.wireless_reboot.take();
        // the update, DLC and Download Play child found with the game in
        // the library
        if let Some(game) = self.library.games.iter().find(|game| game.path == path) {
            config.update = game.update.as_ref().map(|update| update.path.clone());
            config.dlc = game.dlc.iter().map(|dlc| dlc.path.clone()).collect();
            config.dlp_child = game.dlp_child.as_ref().map(|child| child.path.clone());
        } else if let Some((update, dlc, dlp_child)) = library::addons_beside(path) {
            // one from the command line starts before the library's scan is
            // in, or isn't in its folder: what's next to it goes with it
            config.update = update.map(|update| update.path);
            config.dlc = dlc.into_iter().map(|dlc| dlc.path).collect();
            config.dlp_child = dlp_child.map(|child| child.path);
        }
        // a recording starts the clock at a known time, for playing it back
        let record = std::env::var_os("ZAKURO_RECORD").map(PathBuf::from);
        let clock = zakuro_core::memory::config::host_clock();
        if record.is_some() {
            config.clock = Some(clock);
        }
        // and plays back from the clock it was made at
        let replay = match std::env::var_os("ZAKURO_REPLAY").map(PathBuf::from) {
            Some(file) => {
                let replay = zakuro_core::replay::Replay::open(&file).map_err(|error| format!("could not read {}, {error}", file.display()))?;
                log::info!("playing back the inputs in {}", file.display());
                config.clock = Some(replay.clock());
                Some(replay)
            }
            None => None,
        };
        let mut system = loader::load(path, config).map_err(|error| format!("could not open {}, {error}", path.display()))?;
        // [MIKADO] T080: --precompile compiles the pipelines of earlier runs
        // into the cache, with progress in cache/precompile_progress.txt
        // ("done all"), cache/precompile_done.txt at the end, and quits
        if self.options.precompile {
            let dir = zakuro_common::portable::cache().unwrap_or_else(|| PathBuf::from("."));
            let _ = std::fs::create_dir_all(&dir);
            let progress_file = dir.join("precompile_progress.txt");
            let mut last = std::time::Instant::now();
            let compiled = system.gpu.precompile(&mut |done, all| {
                if done == all || last.elapsed().as_millis() > 200 {
                    last = std::time::Instant::now();
                    let _ = std::fs::write(&progress_file, format!("{done} {all}\n"));
                }
            });
            log::info!("precompiled {compiled} pipelines");
            let exe = std::env::current_exe().ok().and_then(|exe| std::fs::metadata(exe).ok());
            let stamp = exe.map_or(0, |meta| meta.len());
            let _ = std::fs::write(dir.join("precompile_done.txt"), format!("{stamp}\n"));
            std::process::exit(0);
        }
        let outdated = system.recompiled.as_ref().is_some_and(|code| code.outdated());
        // the settings ask for the 3D on the GPU, but Vulkan didn't start:
        // only the log said so, while the game ran slowly
        let in_software = system.config.hardware_renderer && !system.gpu.draws_on_gpu();
        let name = self
            .library
            .games
            .iter()
            .find(|game| game.path == path)
            .map(|game| game.name.clone())
            .or_else(|| Some(library::Smdh::parse(system.title.as_ref()?.exefs_file("icon")?)?.name).filter(|name| !name.is_empty()))
            .or_else(|| path.file_stem().map(|stem| stem.to_string_lossy().into_owned()))
            .unwrap_or_default();
        let mut game = Running::new(system, path.to_owned(), name);
        game.replay = replay;
        if let Some(record) = record {
            match zakuro_core::replay::Recorder::create(&record, clock) {
                Ok(recorder) => {
                    log::info!("recording the inputs to {}", record.display());
                    game.recorder = Some(recorder);
                }
                Err(error) => log::warn!("could not record to {}, {error}", record.display()),
            }
        }
        // both can be so, and the GPU's is what explains a slow game
        let notes: Vec<String> = [
            in_software.then(|| GPU_FALLBACK.to_owned()),
            outdated.then(|| {
                format!(
                    "{} was recompiled by an older version of Zakuro. Recompile it again from the library to get the newest improvements.",
                    game.name
                )
            }),
        ]
        .into_iter()
        .flatten()
        .collect();
        if !notes.is_empty() {
            self.menus.message = Some(notes.join("\n\n"));
        }
        self.game = Some(game);
        // the new game's cameras see what the settings say, and it plays
        // in the room the player is in
        self.camera = None;
        self.apply_camera();
        self.microphone = None;
        self.apply_microphone();
        self.link_room();
        // nothing left open holds the game back
        self.menus.menu_open = false;
        self.menus.settings_open = false;
        self.menus.game_settings = None;
        self.keyboard.release();
        self.paused = false;
        self.next_frame = Instant::now();
        Ok(())
    }

    fn back_to_library(&mut self) {
        self.game = None;
        self.overlay_corner = None;
        if let Some(room) = &self.room {
            room.playing("");
        }
        if let Some(audio) = &self.audio {
            audio.clear();
        }
        self.menus.menu_open = false;
        self.keyboard.release();
        // what the game had of its own goes with it
        self.active = self.settings.clone();
        self.apply_layout();
    }

    /// [MIKADO] HUD: the settings in force for the running game. the single
    /// screen tells the game's screens apart by places in the v1.0.0 code
    /// (config\\hud_modes.txt, tools/build's HUD_PATCHES). a game with its
    /// update runs other code, so it gets the layout with both screens that
    /// is made for a PC too, rather than all of the bottom one in the middle.
    fn in_force(&self) -> Settings {
        let mut active = self.settings.for_game(self.program_id());
        active.layout = layout_for(active.layout, self.updated());
        active
    }

    /// [MIKADO] HUD: whether the running game has its update.
    fn updated(&self) -> bool {
        self.game.as_ref().and_then(|game| game.system.title.as_ref()).is_some_and(|title| title.update().is_some())
    }

    /// arranges the screens another way, for the running game alone when it
    /// has an arrangement of its own.
    fn set_layout(&mut self, layout: Screens) {
        let own = self.program_id().and_then(|id| self.settings.per_game.get_mut(&settings::game_key(id)));
        match own.filter(|own| own.layout.is_some()) {
            Some(own) => own.layout = Some(layout),
            None => self.settings.layout = layout,
        }
        self.settings.save();
        self.active = self.in_force();
        self.apply_layout();
    }

    fn key(&mut self, event: KeyEvent, consumed: bool) {
        let pressed = event.state == ElementState::Pressed;
        let PhysicalKey::Code(code) = event.physical_key else { return };
        // Escape leaves a controller binding waiting for a button as it was
        if pressed && code == KeyCode::Escape && self.menus.rebinding_pad.take().is_some() {
            return;
        }
        // a binding waiting for a key takes it, Escape leaves it as it was
        if let (true, Some(index)) = (pressed, self.menus.rebinding) {
            self.menus.rebinding = None;
            if code != KeyCode::Escape {
                if let Some((_, key)) = self.settings.keys.all_mut().into_iter().nth(index) {
                    *key = code;
                }
                self.apply_settings();
            }
            return;
        }
        if code == KeyCode::Tab && !event.repeat && !self.settings.keys.binds(KeyCode::Tab) {
            // fast forward while it is held
            self.fast_forward_key = pressed && self.game.is_some();
        }
        if pressed && !event.repeat {
            match code {
                KeyCode::Escape if self.game.is_some() => {
                    self.menus.menu_open = !self.menus.menu_open;
                    self.keyboard.release();
                    return;
                }
                KeyCode::F1 => {
                    self.paused = !self.paused;
                    log::info!("{}", if self.paused { "paused" } else { "resumed" });
                }
                KeyCode::F9 => {
                    // [MIKADO] HUD: past the single screen where it can't be
                    let next = self.active.layout.next();
                    self.set_layout(if layout_for(next, self.updated()) == next { next } else { next.next() });
                }
                KeyCode::F10 if self.active.layout.other_screen() != self.active.layout => self.set_layout(self.active.layout.other_screen()),
                KeyCode::F11 => self.toggle_fullscreen(),
                // [MIKADO] T030
                KeyCode::F7 => self.toggle_bottom_screen(),
                KeyCode::F12 => self.capture_bottom_screen(), // [MIKADO] HUD
                KeyCode::F5 if self.game.is_some() => self.save_state(),
                KeyCode::F8 if self.game.is_some() => self.load_state(),
                _ => {}
            }
        }
        let to_game = self.game.is_some()
            && !self.menus.over_game()
            && !consumed
            && !self.gui.as_ref().is_some_and(Gui::wants_keyboard);
        // blowing into the microphone while M is held
        if code == KeyCode::KeyM && !event.repeat && !self.settings.keys.binds(KeyCode::KeyM) && (to_game || !pressed) {
            self.blow(pressed);
        }
        // letting go always gets through, so that no button stays held
        if to_game || !pressed {
            self.keyboard.key(event.physical_key, pressed);
        }
    }

    /// takes in the controllers' buttons, a binding waiting for one takes
    /// it, and Home opens and closes the menu over the game.
    fn poll_gamepads(&mut self) {
        for button in self.gamepads.poll() {
            if let Some(index) = self.menus.rebinding_pad.take() {
                if let Some((_, bound)) = self.settings.pad.all_mut().into_iter().nth(index) {
                    *bound = button;
                }
                self.apply_settings();
            } else if button == gilrs::Button::Mode && self.game.is_some() {
                self.menus.menu_open = !self.menus.menu_open;
                self.keyboard.release();
            } else if button == gilrs::Button::LeftThumb
                && self.game.is_some()
                && self.settings.pad.map().iter().all(|&(_, bound)| bound != gilrs::Button::LeftThumb)
            {
                // [MIKADO] T030: the left stick's click, when no button of
                // the console's is on it, as F7
                self.toggle_bottom_screen();
            }
        }
    }

    /// [MIKADO] T030: hides or shows the bottom screen of the overlay layout,
    /// or, in the others, switches between the top screen alone and the
    /// layout set.
    fn toggle_bottom_screen(&mut self) {
        if self.active.layout == Screens::Overlay {
            let hidden = !zakuro_gpu::overlay_hidden();
            zakuro_gpu::set_overlay_hidden(hidden);
            let text = if hidden { "Bottom screen hidden (F7 / L3 shows it)" } else { "Bottom screen shown" };
            self.menus.toast = Some((text.to_owned(), Instant::now()));
        } else if self.active.layout == Screens::Hud {
            // [MIKADO] HUD: the screen's layout or the whole bottom screen;
            // switching by hand holds until the bottom screen changes
            self.hud.whole = !self.hud.whole;
            self.hud.manual = Some(self.hud.showing);
            if self.hud.blank {
                self.hud.blank = false;
                zakuro_gpu::set_overlay_hidden(false);
            }
            self.apply_hud();
            // the field's map just grows and shrinks
            if self.hud.showing == Some(zakuro_gpu::hud::Shows::Map) {
                return;
            }
            let text = if self.hud.whole { "Whole bottom screen (F7 / L3: back to the layout)" } else { "Single-screen layout (F7 / L3: whole bottom screen)" };
            self.menus.toast = Some((text.to_owned(), Instant::now()));
        }
    }

    /// [MIKADO] HUD: F12 saves a report of the screen in a folder of its own,
    /// config\\hud_captures\\report-<stamp>: both screens as the game drew
    /// them at the internal resolution (bottom.png, top.png), what the HUD
    /// went by (meta.txt), the next bottom picture's draws and textures
    /// (draws.txt, tex-*.png) and a saved state (game.state), to see and
    /// reproduce the screen without playing to it. only the reads and the
    /// state are taken here; the files are written off the game's thread.
    fn capture_bottom_screen(&mut self) {
        // [MIKADO] HUD: nothing to report, and no empty folder, with no game
        if self.game.is_none() {
            return;
        }
        let Some(captures) = zakuro_common::portable::config().map(|config| config.join("hud_captures")) else { return };
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |time| time.as_secs());
        let dir = free_report_dir(&captures, stamp);
        // made now, so a second press within the second finds it taken
        let _ = std::fs::create_dir_all(&dir);
        let meta = self.hud_report_meta(&dir, stamp);
        let Some(game) = &mut self.game else { return };
        let bottom = game.system.read_screen_scaled(Screen::Bottom);
        let top = game.system.read_screen_scaled(Screen::Top);
        // the same bytes as a slot's file, none of the slots touched
        let state = game.system.save_state();
        zakuro_gpu::hud::record_mark(&format!("F12 {stamp}"));
        zakuro_gpu::hud::request_probe(dir.clone()); // [MIKADO] HUD: the draws and textures too, to find backdrops
        let (done, report) = std::sync::mpsc::channel();
        self.hud.report = Some(report);
        let shown = dir.display().to_string();
        let spawned = std::thread::Builder::new().name("hud report".into()).spawn(move || {
            let text = match write_hud_report(&dir, &bottom, &top, state, &meta) {
                Ok(()) => format!("Report saved in {}", dir.display()),
                Err(error) => format!("Could not save the report in {}: {error}", dir.display()),
            };
            log::info!("{text}");
            let _ = done.send(text);
        });
        let text = match spawned {
            Ok(_) => format!("Saving a report in {shown}"),
            Err(error) => format!("Could not save the report: {error}"),
        };
        self.menus.toast = Some((text, Instant::now()));
        // the time it took is not the game's to make up
        self.next_frame = Instant::now();
    }

    /// [MIKADO] HUD: meta.txt of F12's report: what the HUD went by and
    /// showed, and the settings it went by, a `key=value` line each.
    fn hud_report_meta(&self, dir: &Path, stamp: u64) -> String {
        use std::fmt::Write as _;
        use zakuro_gpu::hud::{tagged_hex, Shows};
        let name = |shows: Option<Shows>| shows.map_or("-", Shows::name);
        let hex = |list: &[u32]| list.iter().map(|&value| tagged_hex(value)).collect::<Vec<_>>().join(",");
        let (frames, tasks, groups, callers) = zakuro_gpu::hud::signals();
        let (copy, textures) = zakuro_gpu::hud::bottom_textures();
        let settings = &self.active;
        let mut out = String::new();
        let mut line = |key: &str, value: &dyn std::fmt::Display| {
            let _ = writeln!(out, "{key}={value}");
        };
        line("folder", &dir.display());
        line("stamp", &stamp);
        line("program_id", &self.program_id().map_or("-".into(), |id| format!("{id:016X}")));
        line("zakuro", &env!("CARGO_PKG_VERSION"));
        // what the HUD went by
        line("kind", &name(self.hud.showing));
        line("sorted", &name(Some(self.hud.modes.sort(&tasks, &groups, &callers))));
        line("pending", &self.hud.pending.map_or("-".into(), |(shows, count, since)| format!("{} x{count} for {:.2}s", shows.name(), since.elapsed().as_secs_f32())));
        line("manual", &self.hud.manual.map_or("-".into(), |manual| name(manual).to_owned()));
        line("whole", &self.hud.whole);
        line("blank", &self.hud.blank);
        line("hide", &self.hud.hide);
        line("float", &zakuro_gpu::hud::floating());
        line("split", &(!self.hud.whole && self.hud.layouts.split.contains(&self.hud.showing.unwrap_or(Shows::Other))));
        line("expanded", &zakuro_gpu::hud_expanded());
        line("overlay_hidden", &zakuro_gpu::overlay_hidden());
        line("signal_frames", &frames);
        line("tasks", &hex(&tasks));
        line("groups", &hex(&groups));
        line("callers", &hex(&callers));
        line("bottom_copy", &copy);
        line("textures", &textures.iter().map(|texture| format!("{texture:016X}")).collect::<Vec<_>>().join(","));
        // the pieces in use, and where they went in the window
        let pieces = zakuro_gpu::current_hud_pieces();
        line("pieces", &pieces.len());
        for piece in &pieces {
            line("piece", &format!("{piece:?}"));
        }
        let size = self.window.as_ref().map(Window::inner_size);
        if let Some(size) = size {
            line("window", &format!("{}x{}", size.width, size.height));
            line("window_scale", &self.window.as_ref().map_or(1.0, |window| window.scale_factor()));
            line("fullscreen", &self.window.as_ref().is_some_and(|window| window.fullscreen().is_some()));
            let places = zakuro_gpu::hud_piece_places(size.width, size.height, self.layout.screens(), self.orientation.screen_orientation(), self.top_shape.width(), settings.integer_scale);
            for (place, part) in places {
                line("placed", &format!("x={:.1} y={:.1} w={:.1} h={:.1} part={part:?}", place.x, place.y, place.width, place.height));
            }
        } else {
            line("window", &"-");
        }
        // the settings the HUD goes by
        line("internal_scale", &self.game.as_ref().map_or(0, |game| game.system.gpu.scale()));
        line("resolution", &settings.resolution);
        line("layout", &format!("{:?}", self.layout));
        line("layout_set", &format!("{:?}", settings.layout));
        line("orientation", &format!("{:?}", self.orientation));
        line("top_shape", &format!("{:?}", self.top_shape));
        line("integer_scale", &settings.integer_scale);
        line("filter", &format!("{:?}", settings.filter));
        line("upscaler", &format!("{:?}", settings.upscaler));
        line("frame_interpolation", &settings.frame_interpolation);
        line("hud_auto", &settings.hud_auto);
        line("hud_map", &format!("{:?}", settings.hud_map));
        line("hud_panel_size", &settings.hud_panel_size);
        line("small_screen_size", &settings.small_screen_size);
        line("small_screen_place", &format!("{:?}", settings.small_screen_place));
        line("translation", &settings.translation);
        out.push_str(
            "\n# bottom.png and top.png: both screens at the internal resolution when F12 was pressed.\n\
             # draws.txt and tex-*.png: the next bottom picture's draws and textures, written once it is drawn.\n\
             # game.state: a saved state, the bytes of a slot's file; to load it, copy it to\n\
             # save\\states\\<program_id>\\<slot>.state and press F8 with that slot chosen.\n",
        );
        if let Some(game) = &self.game {
            out.push('\n');
            out.push_str(&report::text(&game.name, &game.system));
        }
        out
    }

    /// [MIKADO] HUD: lays the bottom screen out for what it shows: the map as
    /// a minimap, a big menu in the middle, a battle in a column, a screen no
    /// rule knows floating in the middle on a plate, or whole in a corner
    /// when F7 asked or before anything is told apart.
    fn apply_hud(&mut self) {
        let plan = self.plan_hud(self.hud.showing);
        self.prepare_hud(&plan);
        // the screens where both carry what's needed: side by side, whole
        zakuro_gpu::set_hud_split(plan.split);
        // the screens where nothing of the bottom screen is needed hide, and
        // a blank one; only in the HUD layout (a hidden overlay is F7's)
        if self.active.layout == Screens::Hud {
            self.hud.hide = plan.hide;
            self.hud.laid_out = plan.scene.is_some();
            zakuro_gpu::set_overlay_hidden(self.hud.hidden() || self.skin.showing);
        } else if self.hud.hide || self.hud.blank {
            // the HUD layout left: what it hid shows again
            self.hud.hide = false;
            self.hud.blank = false;
            zakuro_gpu::set_overlay_hidden(false);
        }
        zakuro_gpu::set_hud_expanded(plan.pieces.is_empty());
        zakuro_gpu::hud::parts::set_lens(plan.scene.map_or(0.0, |scene| scene.shift));
        zakuro_gpu::set_hud_scene(plan.scene);
        zakuro_gpu::set_hud_pieces(plan.pieces);
        zakuro_gpu::keep_pages(self.active.layout == Screens::Hud && self.active.hud_auto && !self.hud.layouts.scenes.is_empty());
    }

    /// [MIKADO] HUD: how a kind of screen is laid out, as things are set.
    fn plan_hud(&self, shows: Option<zakuro_gpu::hud::Shows>) -> zakuro_gpu::hud::config::HudPlan {
        // [MIKADO] HUD: worked out in zakuro_gpu::hud::config, as hudatlas does
        let map = self.active.hud_map.map(|value| value as f32);
        // [MIKADO] HUD: other's layout only once a screen has been told
        // apart, so with the screens not laid out by themselves it shows whole
        let mut plan = self.hud.layouts.plan(shows.unwrap_or(zakuro_gpu::hud::Shows::Other), self.hud.whole, shows.is_some(), self.active.layout == Screens::Hud, map);
        if self.hud.info {
            plan.above_info();
        }
        plan
    }

    /// [MIKADO] HUD: has the game's next pictures drawn the way a layout
    /// needs them.
    fn prepare_hud(&mut self, plan: &zakuro_gpu::hud::config::HudPlan) {
        // the pieces float over the top screen, their backdrops left out,
        // unless the layout keeps the kind solid
        zakuro_gpu::hud::set_backdrops(plan.backdrops.clone());
        zakuro_gpu::hud::set_key(plan.key.map(|(colour, _)| colour));
        zakuro_gpu::hud::set_key_band(plan.key.and_then(|(_, band)| band));
        zakuro_gpu::hud::set_split(plan.over);
        zakuro_gpu::hud::set_light(plan.light);
        // a choice to make on bars of its own, rather than its white panel
        let rows = plan.pieces.iter().find(|piece| piece.rows);
        zakuro_gpu::hud::set_choice(rows.is_some(), rows.is_some_and(|piece| piece.plate));
        zakuro_gpu::hud::set_lifts(plan.lift.clone());
        zakuro_gpu::hud::set_float(plan.float);
        // the top screen laid out anew too, taken apart into its parts
        zakuro_gpu::hud::parts::want(plan.parts());
        zakuro_gpu::hud::set_hints(plan.hints, plan.hints_low);
        zakuro_gpu::hud::set_glow(plan.glow);
    }

    /// [MIKADO] HUD: whether whom of the party something is for is being
    /// chosen, on the single screen with its cards in a column.
    fn choosing_ally(&self) -> bool {
        self.layout == Screens::Hud && self.active.hud_auto && !self.hud.whole && self.hud.showing == Some(zakuro_gpu::hud::Shows::Ally)
            && stacked(&self.hud.layouts.pieces(zakuro_gpu::hud::Shows::Ally))
    }

    /// [MIKADO] HUD: lays the bottom screen out by what a new picture of it
    /// shows, once it has shown it for a few pictures running (a battle's
    /// steps at once), unless F7 switched by hand since.
    fn follow_bottom_screen(&mut self) {
        /// frames that have to agree, so a fade between two screens doesn't
        /// switch back and forth.
        const STEADY: u32 = 3;
        /// how long the field goes without its minimap before its map shows
        /// anyway: after a battle or a load the minimap starts within about a
        /// second, and a field that draws it some other way still shows it.
        const MAP_LOADING: std::time::Duration = std::time::Duration::from_secs(2);
        if self.game.is_none() || self.layout != Screens::Hud || !self.active.hud_auto {
            return;
        }
        let (copy, textures) = zakuro_gpu::hud::bottom_textures();
        if copy == self.hud.seen {
            return;
        }
        self.hud.seen = copy;
        // a bottom screen with next to nothing drawn on it (the plain
        // background during dialogue, the black under a video) hides rather
        // than covering the text. between two screens, the last one's pieces
        // gone and the next one's not there yet, it stays hidden
        let blank = zakuro_gpu::hud::config::blank(textures.len());
        if blank != self.hud.blank {
            self.hud.blank = blank;
            let between = self.hud.thinned && zakuro_gpu::current_hud_pieces().is_empty();
            zakuro_gpu::set_overlay_hidden(self.hud.hidden() || between || self.skin.showing);
        }
        // what shows, from the game's own code: which draw routines ran
        let (_, tasks, groups, callers) = zakuro_gpu::hud::signals();
        let sorted = self.hud.modes.sort(&tasks, &groups, &callers);
        // [MIKADO] HUD: kept across runs, to tell what has never been seen
        zakuro_gpu::hud::note_seen(sorted.name(), &tasks, &groups, &callers);
        // the game's line of news along the foot of the top screen: what lies
        // there makes room for it while it shows
        let info = self.hud.modes.info(&tasks, &groups, &callers);
        if std::mem::replace(&mut self.hud.info, info) != info && !self.hud.turning {
            self.apply_hud();
        }
        let (count, since) = match self.hud.pending {
            Some((pending, count, since)) if pending == sorted => (count + 1, since),
            _ => {
                log::debug!("HUD: picture {copy} shows {}{}", sorted.name(), if info { ", info" } else { "" });
                (1, zakuro_gpu::hud::now())
            }
        };
        self.hud.pending = Some((sorted, count, since));
        let shows = match sorted {
            zakuro_gpu::hud::Shows::MapLoading if zakuro_gpu::hud::now().saturating_duration_since(since) > MAP_LOADING => zakuro_gpu::hud::Shows::Map,
            shows => shows,
        };
        // [MIKADO] HUD: from or to a page whose top screen is laid out anew,
        // the window keeps the old page until the new one is, and the game's
        // pictures come drawn for the new one from now on
        if self.hud.showing == Some(shows) {
            if std::mem::take(&mut self.hud.turning) {
                let plan = self.plan_hud(self.hud.showing);
                self.prepare_hud(&plan);
                zakuro_gpu::turn_page();
            } else if std::mem::take(&mut self.hud.thinned) {
                self.apply_hud();
            }
            return;
        }
        let laid_out = |shows: zakuro_gpu::hud::Shows| self.hud.layouts.scenes.contains_key(&shows);
        if count == 1 && self.hud.showing.is_some_and(|showing| laid_out(showing) || laid_out(shows)) {
            self.hud.turning = true;
            zakuro_gpu::hold_page();
            let plan = self.plan_hud(Some(shows));
            self.prepare_hud(&plan);
        } else if count == 1 && shows != zakuro_gpu::hud::Shows::MapLoading {
            // pieces alone: the old ones would show the next screen's
            // picture, the ones they share stay (the minimap misses a
            // picture now and then without going)
            self.hud.thinned = true;
            if !zakuro_gpu::keep_hud_pieces(&self.plan_hud(Some(shows)).pieces) {
                zakuro_gpu::set_overlay_hidden(true);
            }
        }
        // a battle's steps come one after another without a fade between them
        let battle = shows.battles() && self.hud.showing.is_some_and(|showing| showing.battles());
        if count < STEADY && !battle {
            return;
        }
        self.hud.thinned = false;
        self.hud.showing = Some(shows);
        match self.hud.manual {
            // what showed when switched by hand still shows
            Some(manual) if manual == Some(shows) => {
                self.turned_page();
                return;
            }
            _ => {
                self.hud.manual = None;
                self.hud.whole = false;
            }
        }
        self.apply_hud();
        self.turned_page();
    }

    fn turned_page(&mut self) {
        if std::mem::take(&mut self.hud.turning) {
            zakuro_gpu::turn_page();
        }
    }

    /// [MIKADO] HUD: keeps a picture of each screen not seen before in
    /// config\\hud_harvest (see harvest.rs): on each new picture of the
    /// bottom screen, what ran within the last ones gives the signature, and
    /// once a new one stayed a second both screens are read here, the rest
    /// done off the game's thread.
    fn harvest_tick(&mut self) {
        if !self.active.hud_harvest || !harvest::allowed() || self.game.is_none() {
            return;
        }
        let (frames, tasks, groups, callers) = zakuro_gpu::hud::signals();
        let hud = &mut self.hud;
        if frames == hud.harvest.seen {
            return;
        }
        hud.harvest.seen = frames;
        // the kind and the signature only change with what ran in the window
        if hud.harvest.signer.push(&tasks, &groups, &callers) || hud.harvest.signature.is_none() {
            let [tasks, groups, callers] = hud.harvest.signer.lists();
            let kind = hud.modes.sort(&tasks, &groups, &callers);
            hud.harvest.signature = Some((kind, harvest::signature(kind, hud.harvest.signer.hash())));
        }
        let Some((kind, signature)) = hud.harvest.signature.clone() else { return };
        let kept = || harvest::root().map_or(harvest::MOST, |root| harvest::kept_in(&root.join(&signature)));
        let Some(number) = hud.harvest.due(Instant::now(), &signature, kept) else { return };
        let Some(dir) = harvest::root().map(|root| root.join(&signature)) else { return };
        let meta = self.harvest_meta(&signature, kind, number, (&tasks, &groups, &callers));
        let Some(game) = &mut self.game else { return };
        let scale = game.system.gpu.scale();
        let bottom = game.system.read_screen_scaled(Screen::Bottom);
        let top = game.system.read_screen_scaled(Screen::Top);
        let first = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |time| time.as_secs());
        let index = (number == 1).then(|| format!("{signature} {first} {}", kind.name()));
        self.hud.harvest.keep(harvest::Snapshot { dir, number, bottom, top, scale, meta, index });
        // the time it took is not the game's to make up
        self.next_frame = Instant::now();
    }

    /// [MIKADO] HUD: meta.txt of a screen kept by the harvest: its signature
    /// and what it is made of, what ran in the last picture, and how the HUD
    /// lays it out, a `key=value` line each.
    fn harvest_meta(&self, signature: &str, kind: zakuro_gpu::hud::Shows, number: u32, last: (&[u32], &[u32], &[u32])) -> String {
        use std::fmt::Write as _;
        use zakuro_gpu::hud::tagged_hex;
        let hex = |list: &[u32]| list.iter().map(|&value| tagged_hex(value)).collect::<Vec<_>>().join(",");
        let tasks = |list: &[u32]| hex(&list.iter().copied().filter(|task| !harvest::AMBIENT.contains(task)).collect::<Vec<_>>());
        let [window_tasks, window_groups, window_callers] = self.hud.harvest.signer.lists();
        let (_, textures) = zakuro_gpu::hud::bottom_textures();
        let unix = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |time| time.as_secs());
        let mut out = String::new();
        let mut line = |key: &str, value: &dyn std::fmt::Display| {
            let _ = writeln!(out, "{key}={value}");
        };
        line("signature", &signature);
        line("kind", &kind.name());
        line("picture", &number);
        line("unix", &unix);
        line("program_id", &self.program_id().map_or("-".into(), |id| format!("{id:016X}")));
        line("zakuro", &env!("CARGO_PKG_VERSION"));
        // what the signature is made of: what ran within the window, the
        // ambient draw callbacks left out
        line("tasks", &tasks(&window_tasks));
        line("groups", &hex(&window_groups));
        line("callers", &hex(&window_callers));
        // what ran in the last picture alone
        line("last_tasks", &tasks(last.0));
        line("last_groups", &hex(last.1));
        line("last_callers", &hex(last.2));
        line("textures", &textures.iter().map(|texture| format!("{texture:016X}")).collect::<Vec<_>>().join(","));
        // how the HUD lays it out: the kind's pieces, and what it showed
        line("showing", &self.hud.showing.map_or("-", zakuro_gpu::hud::Shows::name));
        line("whole", &self.hud.whole);
        line("layout", &format!("{:?}", self.layout));
        let layouts = &self.hud.layouts;
        line("split", &layouts.split.contains(&kind));
        line("hide", &layouts.hide.contains(&kind));
        line("solid", &layouts.solid.contains(&kind));
        line("key", &layouts.keys.get(&kind).map_or("-".into(), |(colour, band)| format!("{colour:06X} {band:?}")));
        line("over", &layouts.splits.get(&kind).map_or("-".into(), |split| match split {
            zakuro_gpu::hud::Split::Bar(top, bottom) => format!("{top} {bottom}"),
            zakuro_gpu::hud::Split::List => "list".into(),
        }));
        let pieces = layouts.pieces(kind);
        line("pieces", &pieces.len());
        for piece in &pieces {
            line("piece", &format!("{piece:?}"));
        }
        for piece in zakuro_gpu::current_hud_pieces() {
            line("shown", &format!("{piece:?}"));
        }
        line("internal_scale", &self.game.as_ref().map_or(0, |game| game.system.gpu.scale()));
        line("saved_scale", &self.game.as_ref().map_or(0, |game| game.system.gpu.scale().min(harvest::SAVED_SCALE)));
        out
    }

    /// whether the pointer is busy with something other than the game.
    fn pointer_taken(&self, consumed: bool) -> bool {
        consumed || self.game.is_none() || self.menus.menu_open || self.gui.as_ref().is_some_and(Gui::wants_pointer)
    }

    /// touches the bottom screen while the button is down over it.
    fn touch(&mut self) {
        let Some(window) = &self.window else { return };
        let size = window.inner_size();
        let (_, bottom) = layout(size.width, size.height, self.layout.screens(), self.orientation.screen_orientation(), self.top_shape.width(), self.active.integer_scale);
        // [MIKADO] HUD: in pieces, a touch on one lands in its part
        let pieces = zakuro_gpu::hud_piece_places(size.width, size.height, self.layout.screens(), self.orientation.screen_orientation(), self.top_shape.width(), self.active.integer_scale);
        if !pieces.is_empty() {
            let (cx, cy) = self.cursor;
            let touched = pieces.iter().rev().find_map(|(place, [left, top, width, height])| {
                let (u, v) = ((cx - place.x) / place.width, (cy - place.y) / place.height);
                ((0.0..1.0).contains(&u) && (0.0..1.0).contains(&v)).then(|| (left + u * width, top + v * height))
            });
            let at = touched.filter(|_| self.mouse_down).map(|(u, v)| (((u * 320.0) as u16).min(319), ((v * 240.0) as u16).min(239)));
            self.keyboard.touch(at);
            return;
        }
        // with the top screen alone there is nothing to touch
        let Some(bottom) = bottom else {
            self.keyboard.touch(None);
            return;
        };
        let x = self.cursor.0 - bottom.x;
        let y = self.cursor.1 - bottom.y;
        let inside = x >= 0.0 && y >= 0.0 && x < bottom.width && y < bottom.height;
        self.keyboard.touch((self.mouse_down && inside).then(|| {
            let (u, v) = (x / bottom.width, y / bottom.height);
            let (u, v) = match self.orientation {
                Orientation::North => (u, v),
                Orientation::East => (v, 1.0 - u),
                Orientation::South => (1.0 - u, 1.0 - v),
                Orientation::West => (1.0 - v, u),
            };
            // [MIKADO] HUD: the minimap shows only a part of the bottom
            // screen, so a touch on it lands in that part
            let [left, top, width, height] = zakuro_gpu::bottom_crop(self.layout.screens());
            let (u, v) = (left + u * width, top + v * height);
            (((u * 320.0) as u16).min(319), ((v * 240.0) as u16).min(239))
        }));
    }

    /// tilts the console while the right button is held, toward where the
    /// pointer went and by how far, as Citra's motion emulation does,
    /// which titles were tried with. letting go stands it upright again.
    fn tilt(&mut self) {
        // radians a pixel, and the furthest it goes, a quarter turn
        const PER_PIXEL: f32 = 0.01;
        let tilt = match (self.tilting_from, &self.window) {
            (Some((x, y)), Some(window)) => {
                let scale = window.scale_factor() as f32;
                let (dx, dy) = ((self.cursor.0 - x) / scale, (self.cursor.1 - y) / scale);
                let distance = dx.hypot(dy);
                let angle = (distance * PER_PIXEL).min(std::f32::consts::FRAC_PI_2);
                if distance > 0.0 { [dx / distance * angle, dy / distance * angle] } else { [0.0; 2] }
            }
            _ => [0.0; 2],
        };
        self.keyboard.tilt(tilt);
    }

    fn toggle_fullscreen(&mut self) {
        if let Some(window) = &self.window {
            let full = window.fullscreen().is_some();
            if !full {
                self.maximized_before_full_screen = window.is_maximized();
                self.resize_after_full_screen = false;
            }
            window.set_fullscreen((!full).then_some(Fullscreen::Borderless(None)));
            // the layout may have changed meanwhile, which full screen kept
            // the window's size through. a window maximized before comes
            // back maximized, resizing it would take it out of that
            if full && self.resize_after_full_screen && !self.maximized_before_full_screen {
                let _ = window.request_inner_size(self.window_size());
            }
        }
    }

    fn apply_volume(&self) {
        if let Some(audio) = &self.audio {
            audio.set_volume(if self.settings.mute { 0.0 } else { self.settings.volume });
        }
    }

    /// saves the settings and puts to use what can change right away.
    fn apply_settings(&mut self) {
        self.settings.save();
        self.active = self.in_force();
        // [MIKADO] T120: DLSS's mode and model change at once; turning it on
        // or off takes a restart (the device is made with it)
        zakuro_gpu::dlss::want(zakuro_gpu::dlss::wanted(), self.active.dlss_mode.mode(), self.active.dlss_model.preset());
        if let Some(game) = &mut self.game {
            // [MIKADO] T022: 1 or 3 pictures in between
            game.system.set_between(self.active.fps.between());
            if game.system.gpu.interpolates() != self.active.frame_interpolation {
                let on = game.system.set_interpolation(self.active.frame_interpolation);
                log::info!("frame interpolation {}", if on { "on" } else { "off" });
            }
            // games read the 3D slider every frame
            let slider = self.active.slider_3d();
            if game.system.config.slider_3d != slider {
                game.system.set_slider_3d(slider);
            }
        }
        self.apply_camera();
        self.apply_microphone();
        self.keyboard.set_keys(self.settings.keys.clone());
        self.gamepads.set_buttons(self.settings.pad.clone());
        self.apply_volume();
        self.apply_layout();
    }

    /// gives the running game's cameras what the settings say they see,
    /// when it is not what they have.
    fn apply_camera(&mut self) {
        let wanted = (self.settings.camera, self.settings.camera_picture.clone());
        let Some(game) = &mut self.game else { return };
        if self.camera.as_ref() == Some(&wanted) {
            return;
        }
        game.system.camera = match &wanted {
            (CameraSource::Webcam, _) => Some(Box::new(camera::Webcam::default())),
            (CameraSource::Picture, Some(path)) => match camera::picture(path) {
                Ok(picture) => {
                    log::info!("the cameras see {}", path.display());
                    Some(Box::new(picture))
                }
                Err(error) => {
                    self.menus.message = Some(error);
                    None
                }
            },
            _ => None,
        };
        self.camera = Some(wanted);
    }

    /// gives the running game's microphone what the settings say it hears,
    /// when it is not what it has.
    fn apply_microphone(&mut self) {
        let wanted = self.settings.microphone;
        let Some(game) = &mut self.game else { return };
        if self.microphone == Some(wanted) {
            return;
        }
        let device = wanted == MicrophoneSource::Computer;
        let mut microphone = microphone::HostMicrophone::new(device, self.blowing.clone());
        // a game listening already goes on listening to the new one
        if game.system.services.mic.is_sampling() {
            zakuro_core::microphone::Microphone::sampling(&mut microphone, true);
        }
        game.system.microphone = Some(Box::new(microphone));
        self.microphone = Some(wanted);
    }

    /// starts or stops blowing into the microphone.
    fn blow(&mut self, on: bool) {
        if self.blowing.swap(on, std::sync::atomic::Ordering::Relaxed) != on {
            log::debug!("{} into the microphone", if on { "blowing" } else { "no longer blowing" });
        }
    }

    /// puts the screens' arrangement and the window scale to use, sizing
    /// the window to them.
    fn apply_layout(&mut self) {
        // [MIKADO] T030: the small bottom screen, for the presenter and the
        // touch screen's mouse alike
        zakuro_gpu::set_small_screen(self.active.small_screen_size, self.active.small_screen_place.screens());
        { let [x, y, width, height] = self.active.hud_map; zakuro_gpu::set_hud_map(x, y, width, height); zakuro_gpu::set_hud_panel(self.active.hud_panel_size); } // [MIKADO] HUD
        self.apply_hud(); // [MIKADO] HUD: the minimap's part may have changed
        if let Some(backend) = &mut self.backend {
            backend.set_vsync(self.active.vsync); // [MIKADO] T021
            backend.set_top_width(self.active.top_shape.width());
            backend.set_scaling(self.active.filter.screens(), self.active.integer_scale);
            backend.set_stereo(self.active.stereo());
        }
        let scale = if self.options.scale.is_none() { self.active.scale.max(1) } else { self.scale };
        if scale != self.scale || self.active.layout != self.layout || self.active.orientation != self.orientation || self.active.top_shape != self.top_shape {
            self.scale = scale;
            self.layout = self.active.layout;
            self.orientation = self.active.orientation;
            self.top_shape = self.active.top_shape;
            if let Some(backend) = &mut self.backend {
                backend.set_layout(self.layout.screens());
                backend.set_orientation(self.orientation.screen_orientation());
            }
            // a full screen or maximized window keeps its size, resizing
            // it would take it out of that, full screen fits it on leaving
            match &self.window {
                Some(window) if window.fullscreen().is_some() => self.resize_after_full_screen = true,
                Some(window) if !window.is_maximized() => {
                    let _ = window.request_inner_size(self.window_size());
                }
                _ => {}
            }
        }
    }

    /// the window size that fits the screens at the chosen scale.
    fn window_size(&self) -> winit::dpi::Size {
        // [MIKADO] T100: a size of its own, 1280x720 to 3840x2160
        if let Some((width, height)) = self.active.window.split_once('x').and_then(|(w, h)| Some((w.trim().parse::<u32>().ok()?, h.trim().parse::<u32>().ok()?))) {
            if width >= 320 && height >= 240 {
                return winit::dpi::PhysicalSize::new(width, height).into();
            }
        }
        let (width, height) = self.layout.screens().size(self.top_shape.width());
        let (width, height) = match self.orientation.screen_orientation().is_portrait() {
            true => (height, width),
            false => (width, height)
        };
        // scaled by whole numbers, a desktop scaled by 125% say would leave a
        // border, so the window gets whole multiples of the screens' pixels
        if let (true, Some(window)) = (self.active.integer_scale, &self.window) {
            let times = (self.scale as f64 * window.scale_factor()).round().max(1.0) as u32;
            return winit::dpi::PhysicalSize::new(width * times, height * times).into();
        }
        winit::dpi::LogicalSize::new(width * self.scale, height * self.scale).into()
    }

    /// what to recompile with: the computer's C compiler, or the Zig Zakuro
    /// downloaded, or else, when the player said yes to it, Zig downloaded
    /// first. with none of those there is none, it asks whether to download
    /// Zig for games, or says what is missing.
    fn toolchain(&mut self, games: &[Wanted]) -> Option<Toolchain> {
        let tools = zig::tools_dir(self.data_dir.as_deref());
        let error = match recomp3ds::compile::check(None) {
            Ok(compiler) => return Some(Toolchain::Ready(compiler)),
            Err(error) => error,
        };
        if let Some(compiler) = tools.as_deref().and_then(zig::installed) {
            return Some(Toolchain::Ready(compiler));
        }
        match tools {
            Some(tools) if self.download_compiler && zig::download_size().is_some() && zig::can_download() => return Some(Toolchain::Download(tools)),
            Some(_) if zig::download_size().is_some() && zig::can_download() => self.menus.compiler_offer = Some(games.to_vec()),
            Some(_) if zig::download_size().is_some() => {
                self.menus.message = Some(format!("Recompiling needs a C compiler, gcc or clang, or curl or wget for Zakuro to download one: {error}."));
            }
            _ => self.menus.message = Some(format!("Recompiling needs a C compiler: {error}.")),
        }
        None
    }

    /// puts games in line to recompile, after those there are, each with
    /// its turn once the one before it is done. download says the player
    /// agreed to download a compiler should there be none.
    fn recompile(&mut self, games: Vec<Wanted>, download: bool) {
        self.download_compiler = download;
        if self.toolchain(&games).is_none() {
            return;
        }
        for game in games {
            let running = self.jobs.iter().any(|job| job.program_id == game.program_id && !job.stage().finished());
            if !running && !self.waiting.iter().any(|waiting| waiting.program_id == game.program_id) {
                self.waiting.push(game);
            }
        }
        self.next_recompile();
    }

    /// starts the game next in line, when none is recompiling.
    fn next_recompile(&mut self) {
        if self.waiting.is_empty() || self.jobs.iter().any(|job| !job.stage().finished()) {
            return;
        }
        // a compiler can have stopped being there, its download failing or
        // being cancelled, and it asks again for those left
        let Some(toolchain) = self.toolchain(&self.waiting.clone()) else {
            self.waiting.clear();
            return;
        };
        self.download_compiler = false;
        let wanted = self.waiting.remove(0);
        self.jobs.retain(|job| job.program_id != wanted.program_id);
        // a scan may have taken it out of the library meanwhile
        if let Some(game) = self.library.games.iter().find(|game| game.path == wanted.path) {
            let update = game.update.as_ref().map(|update| update.path.as_path());
            self.jobs.push(Job::start(&game.path, update, game.program_id, &game.name, self.data_dir.as_deref(), toolchain));
        }
    }

    /// tells about recompiles as they finish, and starts the next.
    fn poll_jobs(&mut self) {
        let mut finished = Vec::new();
        for job in &mut self.jobs {
            if !job.announced && job.stage().finished() {
                job.announced = true;
                finished.push((job.program_id, job.name.clone(), job.stage()));
            }
        }
        for (program_id, name, stage) in finished {
            match stage {
                Stage::Done => {
                    self.library.recompiled(program_id);
                    // a game told to run on the interpreter stays on it
                    let playing = self.game.as_ref().is_some_and(|game| {
                        game.system.config.find_recompiled && game.system.title.as_ref().is_some_and(|title| title.program_id() == program_id)
                    });
                    let installed = zakuro_core::recompiled::installed(program_id);
                    if let (true, Some(game), Some(path)) = (playing, self.game.as_mut(), installed) {
                        // from here on the game runs on the new code, no reset needed
                        match zakuro_core::loader::swap_recompiled(&mut game.system, &path) {
                            Ok(()) => self.menus.message = Some(format!("{name} is recompiled, and it runs on the new code now.")),
                            Err(error) => {
                                log::warn!("could not switch {name} to its new code, {error}");
                                self.menus.message = Some(format!("{name} is recompiled. Reset it from the menu, Esc, to run it on the new code."));
                            }
                        }
                    }
                }
                // others can fail before anyone reads this, in a long line
                Stage::Failed(error) if error != "cancelled" => {
                    let failed = format!("Recompiling {name} failed, {error}");
                    self.menus.message = Some(self.menus.message.take().map_or(failed.clone(), |earlier| format!("{earlier}\n\n{failed}")));
                }
                _ => {}
            }
        }
        self.next_recompile();
    }

    fn act(&mut self, action: Action, event_loop: &ActiveEventLoop) {
        match action {
            Action::Play(path) => {
                if let Err(error) = self.play(&path) {
                    self.menus.message = Some(error);
                }
            }
            Action::Recompile(games) => self.recompile(games, false),
            Action::DownloadCompiler(games) => self.recompile(games, true),
            Action::Mods(program_id) => {
                if let Some(data_dir) = &self.data_dir {
                    let folder = zakuro_core::mods::dir(data_dir, program_id);
                    let made = std::fs::create_dir_all(folder.join("romfs")).and_then(|()| std::fs::create_dir_all(folder.join("textures")));
                    match made {
                        Ok(()) => show_folder(&folder),
                        Err(error) => self.menus.message = Some(format!("The mods folder can't be made: {error}")),
                    }
                }
            }
            Action::CancelRecompile(program_id) => {
                self.waiting.retain(|waiting| waiting.program_id != program_id);
                for job in self.jobs.iter().filter(|job| job.program_id == program_id) {
                    job.cancel();
                }
            }
            Action::CancelWaiting => self.waiting.clear(),
            Action::ChooseFolder => {
                if let Some(folder) = rfd::FileDialog::new().set_title("Where your games are").pick_folder() {
                    self.settings.games = Some(folder.clone());
                    self.settings.save();
                    self.library.scan(&folder);
                }
            }
            Action::SaveState => self.save_state(),
            Action::LoadState => self.load_state(),
            Action::HostRoom => self.host_room(),
            Action::JoinRoom => {
                let address = self.settings.room_address.clone();
                self.join_room(&address);
            }
            Action::LeaveRoom => self.leave_room(),
            Action::DlpJoin(index) => self.join_download_play(index),
            Action::DlpLeave => {
                if let Some(guest) = &mut self.dlp_guest {
                    guest.leave();
                }
                self.dlp_own = None;
            }
            Action::ChooseCameraPicture => {
                let picked = rfd::FileDialog::new()
                    .set_title("A picture for the cameras")
                    .add_filter("Pictures", &["png", "jpg", "jpeg", "webp", "bmp"])
                    .pick_file();
                if let Some(file) = picked {
                    self.settings.camera = CameraSource::Picture;
                    self.settings.camera_picture = Some(file);
                    self.apply_settings();
                }
            }
            Action::ChooseBackground => {
                let picked = rfd::FileDialog::new()
                    .set_title("A picture for the library")
                    .add_filter("Pictures", &["png", "jpg", "jpeg", "webp", "bmp"])
                    .pick_file();
                if let Some(file) = picked {
                    self.settings.background = Some(file);
                    self.settings.save();
                }
            }
            Action::Rescan => {
                if let Some(folder) = self.settings.games.clone() {
                    self.library.scan(&folder);
                }
            }
            Action::Resume => {
                self.menus.menu_open = false;
                self.keyboard.release();
            }
            Action::Reset => {
                if let Some(path) = self.game.as_ref().map(|game| game.path.clone()) {
                    if let Err(error) = self.play(&path) {
                        self.menus.message = Some(error);
                    }
                }
            }
            Action::Library => self.back_to_library(),
            Action::Fullscreen => self.toggle_fullscreen(),
            Action::CopyReport => {
                if let (Some(game), Some(gui)) = (&self.game, &self.gui) {
                    gui.ctx.copy_text(report::text(&game.name, &game.system));
                    self.menus.message = Some("The game's details and the end of the log are copied. Paste them in your report and fill in what happens.".into());
                }
            }
            Action::Cheat(index, on) => {
                let Some(game) = &mut self.game else { return };
                let program_id = game.system.title.as_ref().map_or(0, |title| title.program_id());
                let Some(cheat) = game.system.cheats.get_mut(index) else { return };
                cheat.enabled = on;
                log::info!("{} {} {}", if cheat.builtin { "enhancement" } else { "cheat" }, cheat.name, if on { "on" } else { "off" });
                if cheat.builtin {
                    // an enhancement stays on for the game in the settings
                    let names = self.settings.enhancements.entry(format!("{program_id:016X}")).or_default();
                    names.retain(|name| *name != cheat.name);
                    if on {
                        names.push(cheat.name.clone());
                    }
                    self.settings.save();
                } else {
                    self.save_cheats();
                }
            }
            Action::AddCheat(name, code) => {
                let lines: Vec<String> = code.lines().map(str::trim).filter(|line| !line.is_empty()).map(str::to_owned).collect();
                if lines.iter().any(|line| !zakuro_core::cheats::is_code(line)) {
                    self.menus.message = Some("Some of those lines aren't codes like 00000000 00000000, the cheat skips them.".into());
                }
                if let Some(game) = &mut self.game {
                    let name = match name.trim() {
                        "" => format!("Cheat {}", game.system.cheats.len() + 1),
                        name => name.to_owned(),
                    };
                    let mut cheat = zakuro_core::cheats::Cheat::new(&name, lines, Vec::new());
                    cheat.enabled = true;
                    game.system.cheats.push(cheat);
                }
                self.save_cheats();
            }
            Action::ReloadCheats => {
                if let (Some(path), Some(game)) = (self.cheats_path(), &mut self.game) {
                    let enhancements: Vec<_> = game.system.cheats.drain(..).filter(|cheat| cheat.builtin).collect();
                    game.system.cheats = zakuro_core::cheats::load(&path);
                    game.system.cheats.extend(enhancements);
                }
            }
            Action::CheatsFolder => {
                if let Some(folder) = self.cheats_path().and_then(|path| path.parent().map(Path::to_owned)) {
                    match std::fs::create_dir_all(&folder) {
                        Ok(()) => show_folder(&folder),
                        Err(error) => self.menus.message = Some(format!("The cheats folder can't be made: {error}")),
                    }
                }
            }
            Action::Quit => event_loop.exit(),
            Action::Settings => self.apply_settings(),
            Action::Keyboard(text, button) => {
                if let Some(game) = &mut self.game {
                    game.system.answer_keyboard(&text, button);
                }
            }
        }
    }

    fn step(&mut self, event_loop: &ActiveEventLoop) {
        if self.stop {
            event_loop.exit();
            return;
        }
        let now = Instant::now();
        if now > self.next_frame + CATCH_UP_LIMIT {
            self.next_frame = now;
        }
        self.library.poll();
        self.poll_jobs();
        self.poll_gamepads();
        // a room that went away takes the game's local wireless with it
        if self.room.as_ref().is_some_and(|room| !room.open()) {
            self.leave_room();
            self.menus.message = Some("The room closed, or the connection to it was lost.".into());
        }
        self.download_play();

        // a game waiting on its keyboard waits for the user, not running
        let typing = self.game.as_ref().is_some_and(|game| game.system.keyboard_request().is_some());
        let playing = self.game.is_some() && !self.paused && !self.menus.over_game() && !typing;
        // Tab or a controller's right trigger, or the right stick's click
        // while ZR has the trigger, whichever no button of the console's is on
        let free = |button: gilrs::Button| self.settings.pad.map().iter().all(|&(_, bound)| bound != button);
        let trigger = [gilrs::Button::RightTrigger2, gilrs::Button::RightThumb].into_iter().find(|&button| free(button));
        let fast = playing && (self.fast_forward_key || trigger.is_some_and(|trigger| self.gamepads.holding(trigger)));
        if fast {
            // the output waits out fast forward rather than run dry
            if let Some(audio) = &self.audio {
                audio.hold();
            }
        }
        if fast != self.fast_forwarding {
            self.fast_forwarding = fast;
            if !fast {
                // back at the console's pace, with no sound piled up
                if let Some(audio) = &self.audio {
                    audio.clear();
                }
                self.next_frame = Instant::now();
            }
        }
        if playing {
            let start = Instant::now();
            self.emulate();
            self.spent.emulating.add(start.elapsed());
        } else if let Some(audio) = &self.audio {
            // the sound stops with the game, which is not falling behind
            audio.hold();
        }

        self.next_frame += FRAME_TIME;
        if fast {
            // nothing to wait for
            self.next_frame = Instant::now();
        }
        // behind the schedule, showing the frame would wait on the display,
        // so it goes unshown, a few at most. a presenter that does not wait,
        // in mailbox mode, shows them all, a game that could not keep up
        // showed a fifth of its frames. fast forward shows them at the
        // console's frame rate, waiting on the display for no more
        let behind = Instant::now() > self.next_frame;
        let waits = self.backend.as_ref().is_some_and(Backend::waits_for_display);
        let unshown = if fast { Instant::now() < self.next_shown } else { skips_showing(playing, behind, waits, self.skipped) };
        if unshown {
            self.skipped += 1;
        } else {
            self.skipped = 0;
            let start = Instant::now();
            // [MIKADO] T022: at 120 FPS two pictures a refresh, the second
            // halfway through it
            // With V-Sync on, a display slower than 120 Hz would make each
            // picture wait for its refresh and the game run at half speed:
            // it stays at 60 then
            let hz = self.window.as_ref().and_then(|w| w.current_monitor()).and_then(|m| m.refresh_rate_millihertz()).map_or(60, |mhz| mhz / 1000);
            let fast_enough = hz >= 110 || !self.backend.as_ref().is_some_and(Backend::waits_for_display);
            let wants = self.active.fps.shown_per_refresh() == 2;
            // for 3 seconds in a row, past the presenter's first frames in
            // the mode it starts in
            self.slow_display_steps = if wants && !fast_enough && playing { self.slow_display_steps + 1 } else { 0 };
            if self.slow_display_steps > 180 && !self.warned_slow_display {
                self.warned_slow_display = true;
                log::warn!("120 FPS with V-Sync takes a display of 120 Hz or more, this one is {hz} Hz: showing 60. Turn V-Sync off for 120");
                self.menus.toast = Some((format!("120 FPS needs a 120 Hz display with V-Sync on (this one is {hz} Hz): showing 60"), Instant::now()));
            }
            let halves = match &self.game {
                Some(game) if playing && wants && fast_enough && game.system.gpu.between_count() == 3 => 2,
                _ => 1,
            };
            for half in 0..halves {
                if half == 1 {
                    let middle = self.next_frame - FRAME_TIME / 2;
                    let now = Instant::now();
                    if now < middle {
                        std::thread::sleep(middle - now);
                    }
                }
                if let Some(game) = &mut self.game {
                    game.system.set_half(half);
                }
                self.present(event_loop);
                // [MIKADO] T022: each picture counts in the frame rate shown
                self.shown += 1;
            }
            self.shown -= 1;
            if let Some(game) = &mut self.game {
                game.system.set_half(0);
            }
            // the next one a frame later, or right away after falling
            // behind, at the console's rate on average
            self.next_shown = (self.next_shown + FRAME_TIME).max(Instant::now() - FRAME_TIME);
            self.spent.showing.add(start.elapsed());
            self.shown += 1;
        }

        if self.last_title_update.elapsed() >= Duration::from_millis(500) {
            let shown = self.shown as f32 / self.last_title_update.elapsed().as_secs_f32();
            self.shown = 0;
            self.last_title_update = Instant::now();
            if let Some(game) = &self.game {
                let Spent { emulating, showing } = std::mem::take(&mut self.spent);
                log::debug!(
                    target: "zakuro::fps",
                    "{:.1} frames emulated and {shown:.1} shown a second, emulating took {emulating}, showing {showing}",
                    game.fps
                );
            }
            if let Some(window) = &self.window {
                window.set_title(&self.window_title());
                // [MIKADO] the game's own icon for its window
                if let Some(title) = self.game.as_ref().filter(|_| !std::mem::replace(&mut self.icon_set, true)).and_then(|game| game.system.title.as_ref()) {
                    let icon = title.exefs_file("icon").and_then(library::Smdh::parse).map(|smdh| smdh.icon);
                    let side = library::ICON_SIZE as u32;
                    window.set_window_icon(icon.and_then(|icon| winit::window::Icon::from_rgba(icon, side, side).ok()));
                }
            }
            let underruns = self.audio.as_ref().map_or(0, |audio| audio.take_underruns());
            if underruns > 0 && playing {
                log::warn!("the sound ran dry {underruns} times, the emulation is falling behind");
            }
        }

        // [MIKADO] the pointer goes away over the game once it rests
        let rests = playing && self.cursor_moved.elapsed() > Duration::from_secs(2);
        if rests != self.cursor_hidden {
            self.cursor_hidden = rests;
            if let Some(window) = &self.window {
                window.set_cursor_visible(!rests);
            }
        }

        let now = Instant::now();
        if now < self.next_frame {
            std::thread::sleep(self.next_frame - now);
        }
    }

    /// [MIKADO] the window goes by the game's name when the program is one
    /// game's port.
    fn window_title(&self) -> String {
        match &self.game {
            _ if self.linked.is_some() => "Shin Megami Tensei IV".to_owned(),
            Some(game) => format!("Zakuro - {} - {}", game.name, game.system.status_line()),
            None => "Zakuro".to_owned(),
        }
    }

    /// runs one frame of the game.
    fn emulate(&mut self) {
        let choosing = self.choosing_ally();
        let Some(game) = &mut self.game else { return };
        let input = match &mut game.replay {
            Some(replay) => replay.input(game.frame),
            None => {
                let input = self.hud.upright.turned(self.gamepads.apply(self.keyboard.state()), choosing);
                touched_by_button(input, &self.hud.modes)
            }
        };
        game.frame += 1;
        if let Some(recorder) = &mut game.recorder {
            recorder.record(input);
        }
        game.system.set_input(input);
        let outcome = game.system.run_frame();
        // the overlay reads the game the program was built on, not another
        // one its library opened
        let ours = self.linked.as_ref().is_none_or(|linked| game.system.title.as_ref().is_some_and(|title| title.program_id() == linked.program_id()));
        if let Some(overlay) = self.overlay.as_mut().filter(|_| ours) {
            let text = overlay.frame(&mut game.system.memory);
            self.overlay_corner = text.corner;
            if let Some(notice) = text.notice {
                self.menus.toast = Some((notice, Instant::now()));
            }
        }
        // [MIKADO] the native Burroughs App list: read on the game's thread
        // after its frame, the bottom screen hidden while it shows
        if skin::wanted() {
            let (_, _, _, callers) = zakuro_gpu::hud::signals();
            let list = (self.active.layout == Screens::Hud).then(|| skin::read(&mut game.system.memory, &callers)).flatten();
            if list != self.skin.list {
                self.skin.picture = list.as_ref().and_then(skin::render);
                self.skin.list = list;
                let showing = self.skin.list.is_some();
                if showing != self.skin.showing {
                    self.skin.showing = showing;
                    zakuro_gpu::set_overlay_hidden(self.hud.hidden() || showing);
                }
            }
        }
        game.count_frame();
        let sound = game.system.take_audio();
        // fast forward plays no sound, there is too much of it too soon
        if let (Some(audio), false) = (&self.audio, self.fast_forwarding) {
            audio.push(&sound);
        }
        match outcome {
            FrameOutcome::Completed => {}
            FrameOutcome::Exited => {
                log::info!("the title exited");
                self.back_to_library();
            }
            FrameOutcome::Faulted => {
                log::error!("the title stopped on a fault");
                let errors = game.system.fatal_errors.join("; ");
                if !errors.is_empty() {
                    log::error!("{errors}");
                }
                let message = format!("The game stopped on a fault. {errors}");
                self.menus.report = Some((message.clone(), report::text(&game.name, &game.system)));
                self.menus.message = Some(message);
                self.back_to_library();
            }
        }
    }

    /// the name the player goes by, the console's too.
    fn nickname(&self) -> String {
        match self.settings.nickname.trim() {
            "" => "Player".into(),
            name => name.chars().take(10).collect(),
        }
    }

    /// gives the running game the room the player is in, and tells the room
    /// the game.
    fn link_room(&mut self) {
        let Some(game) = &mut self.game else { return };
        game.system.room = self.room.as_ref().map(|room| room.link());
        if let Some(room) = &self.room {
            room.playing(&game.name);
        }
    }

    /// opens a room on the port chosen, and joins it.
    fn host_room(&mut self) {
        let name = match self.settings.room_name.trim() {
            "" => format!("{}'s room", self.nickname()),
            name => name.to_owned(),
        };
        let password = self.menus.room_password.clone();
        match zakuro_core::room::Server::start(self.settings.room_port, &name, &password, 16) {
            Ok(server) => {
                let address = format!("127.0.0.1:{}", server.port());
                self.room_server = Some(server);
                self.join_room(&address);
                if self.room.is_none() {
                    self.room_server = None;
                }
            }
            Err(error) => self.menus.message = Some(format!("The room could not be opened on port {}, {error}", self.settings.room_port)),
        }
    }

    /// joins the room at address.
    fn join_room(&mut self, address: &str) {
        let password = self.menus.room_password.clone();
        match zakuro_core::room::Connection::join(address.trim(), &self.nickname(), &password) {
            Ok(room) => {
                self.room = Some(room);
                self.link_room();
            }
            Err(error) => self.menus.message = Some(format!("Could not join the room, {error}.")),
        }
    }

    /// leaves the room, and closes it when it is this program's.
    fn leave_room(&mut self) {
        self.dlp_guest = None;
        self.room = None;
        self.room_server = None;
        if let Some(game) = &mut self.game {
            game.system.room = None;
        }
    }

    /// Download Play as a guest: hears the offers in the room while no game
    /// runs, and starts the child once the host's game begins.
    fn download_play(&mut self) {
        let Some(room) = self.room.as_ref().filter(|_| self.game.is_none()) else {
            self.dlp_guest = None;
            return;
        };
        let guest = self.dlp_guest.get_or_insert_with(|| zakuro_core::download_play::Guest::new(room.link()));
        guest.poll();
        match guest.end() {
            Some(zakuro_core::download_play::Phase::Begun { child, reboot }) => {
                let own = self.dlp_own.take();
                let path = match child {
                    Some(child) => self.keep_child(&child),
                    None => own.ok_or_else(|| "the game to download went missing".to_owned()),
                };
                let started = path.and_then(|path| {
                    self.wireless_reboot = Some(reboot);
                    self.play(&path)
                });
                if let Err(error) = started {
                    self.wireless_reboot = None;
                    self.menus.message = Some(format!("Download Play could not start the game, {error}."));
                }
            }
            Some(zakuro_core::download_play::Phase::Failed(why)) => {
                self.dlp_own = None;
                self.menus.message = Some(format!("Download Play stopped, {why}."));
            }
            _ => {}
        }
    }

    /// takes part in the Download Play offer at index, with the player's own
    /// copy of the child when the folder has one.
    fn join_download_play(&mut self, index: usize) {
        let node = zakuro_core::download_play::node(self.settings.console_id, &self.nickname());
        let Some(guest) = &mut self.dlp_guest else { return };
        let Some(heard) = guest.offers().get(index) else { return };
        let (host, child) = (heard.host, heard.offer.child);
        self.dlp_own = self.library.children.iter().find(|own| own.title_id == child).map(|own| own.path.clone());
        guest.join(host, node, self.dlp_own.is_some());
    }

    /// keeps a child the host sent, for it to run from.
    fn keep_child(&self, child: &[u8]) -> Result<PathBuf, String> {
        let cia = zakuro_fs::Cia::read(child).map_err(|_| "the host sent something that isn't a game".to_owned())?;
        let folder = self.data_dir.clone().unwrap_or_else(std::env::temp_dir).join("dlp");
        let path = folder.join(format!("{:016X}.cia", cia.title_id));
        std::fs::create_dir_all(&folder).and_then(|()| std::fs::write(&path, child)).map_err(|error| error.to_string())?;
        Ok(path)
    }

    /// the file of a slot of the running game's saved states.
    fn state_path(&self, slot: u8) -> Option<PathBuf> {
        let program_id = self.game.as_ref()?.system.title.as_ref()?.program_id();
        Some(self.data_dir.as_ref()?.join("states").join(format!("{program_id:016X}")).join(format!("{slot}.state")))
    }

    /// saves the running game's state to the slot chosen.
    fn save_state(&mut self) {
        let slot = self.menus.slot;
        let Some(path) = self.state_path(slot) else { return };
        let Some(game) = &mut self.game else { return };
        let started = Instant::now();
        let saved = game.system.save_state().and_then(|bytes| {
            let parent = path.parent().expect("a state's file is in a folder");
            std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
            // written beside it first, a state cut short never takes the
            // place of a whole one
            let partial = path.with_extension("state.new");
            std::fs::write(&partial, &bytes).and_then(|()| std::fs::rename(&partial, &path)).map_err(|error| error.to_string())
        });
        match saved {
            Ok(()) => {
                log::info!("saved the state to {} in {:?}", path.display(), started.elapsed());
                self.menus.toast = Some((format!("Saved to slot {slot}"), Instant::now()));
            }
            Err(error) => self.menus.message = Some(format!("The state could not be saved, {error}")),
        }
        // the time it took is not the game's to make up
        self.next_frame = Instant::now();
    }

    /// loads the running game's state from the slot chosen.
    fn load_state(&mut self) {
        let slot = self.menus.slot;
        let Some(path) = self.state_path(slot) else { return };
        let Some(game) = &mut self.game else { return };
        let loaded = std::fs::read(&path)
            .map_err(|error| match error.kind() {
                std::io::ErrorKind::NotFound => format!("Slot {slot} has no state saved."),
                _ => format!("The state could not be read, {error}"),
            })
            .and_then(|bytes| game.system.load_state(&bytes).map_err(|error| format!("The state could not be loaded, {error}.")));
        match loaded {
            Ok(()) => {
                log::info!("loaded the state from {}", path.display());
                self.menus.toast = Some((format!("Loaded slot {slot}"), Instant::now()));
                self.menus.menu_open = false;
                // the overlay's line was about the memory before, the next
                // frame gives the one about the state
                self.overlay_corner = None;
                if let Some(audio) = &self.audio {
                    audio.clear();
                }
            }
            Err(error) => self.menus.message = Some(error),
        }
        self.next_frame = Instant::now();
    }

    /// the file of the running game's cheats.
    fn cheats_path(&self) -> Option<PathBuf> {
        let program_id = self.game.as_ref()?.system.title.as_ref()?.program_id();
        Some(zakuro_core::cheats::path(self.data_dir.as_ref()?, program_id))
    }

    /// writes the running game's cheats to their file.
    fn save_cheats(&mut self) {
        let (Some(path), Some(game)) = (self.cheats_path(), &self.game) else { return };
        if let Err(error) = zakuro_core::cheats::save(&path, &game.system.cheats) {
            self.menus.message = Some(format!("The cheats can't be saved: {error}"));
        }
    }

    /// the menus, and the actions they asked for, done.
    fn interface(&mut self, event_loop: &ActiveEventLoop) -> Overlay {
        self.follow_bottom_screen(); // [MIKADO] HUD
        self.harvest_tick(); // [MIKADO] HUD
        // [MIKADO] HUD: F12's report, once written, says where it went
        if let Some(report) = &self.hud.report {
            match report.try_recv() {
                Ok(text) => {
                    self.menus.toast = Some((text, Instant::now()));
                    self.hud.report = None;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.hud.report = None,
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }
        // when the slot chosen was saved to, while the menu shows it
        let saved = self
            .menus
            .menu_open
            .then(|| self.state_path(self.menus.slot))
            .flatten()
            .and_then(|path| std::fs::metadata(path).ok()?.modified().ok())
            .map(ago);
        let program_id = self.program_id();
        // [MIKADO] HUD: with the whole bottom screen shown over the top one,
        // the top one is dimmed around it, the way menus are in the console
        // games with one screen
        let dim = self.window.as_ref().filter(|_| false).and_then(|window| {
            let size = window.inner_size();
            let (top, bottom) = layout(size.width, size.height, self.layout.screens(), self.orientation.screen_orientation(), self.top_shape.width(), self.active.integer_scale);
            Some((top?, bottom?))
        });
        let (Some(gui), Some(window)) = (&mut self.gui, &self.window) else { return Overlay::default() };
        let show_fps = self.settings.show_fps;
        let game = self.game.as_ref().map(|game| (game.name.clone(), game.fps, game.system.recompiled.is_some()));
        let fast = self.fast_forwarding;
        let keyboard = self.game.as_ref().and_then(|game| game.system.keyboard_request().cloned());
        let room = self.room.as_ref().filter(|_| self.menus.multiplayer_open).map(|connection| {
            let members = connection.members();
            menus::RoomView {
                name: connection.room().to_owned(),
                download_play: self.dlp_guest.as_ref().map(|guest| download_play_view(guest, &members, &self.library)),
                members: members.into_iter().map(|member| (member.nickname, member.game)).collect(),
                port: self.room_server.as_ref().map(|server| server.port()),
            }
        });
        let cheats = self.game.as_ref().filter(|_| self.menus.cheats_open).map(|game| {
            game.system.cheats.iter().map(|cheat| (cheat.name.clone(), cheat.enabled, cheat.notes.join("\n"), cheat.builtin)).collect::<Vec<_>>()
        });
        let corner = self.overlay_corner.clone().filter(|_| game.is_some());
        // [MIKADO] the native Burroughs App list over the top screen
        let skin_top = self.window.as_ref().filter(|_| self.skin.showing).and_then(|window| {
            let size = window.inner_size();
            layout(size.width, size.height, self.layout.screens(), self.orientation.screen_orientation(), self.top_shape.width(), self.active.integer_scale).0
        });
        let mut skin_picture = self.skin.picture.take();
        let skin_texture = &mut self.skin.texture;
        let (menus, library, settings, jobs, waiting) = (&mut self.menus, &self.library, &mut self.settings, &self.jobs, &self.waiting);
        let mut actions = Vec::new();
        let overlay = gui.frame(window, |ui| {
            if let Some(pixels) = skin_picture.take() {
                let image = egui::ColorImage::from_rgba_unmultiplied([skin::WIDTH as usize, skin::HEIGHT as usize], &pixels);
                match skin_texture {
                    Some(texture) => texture.set(image, egui::TextureOptions::LINEAR),
                    None => *skin_texture = Some(ui.ctx().load_texture("native apps", image, egui::TextureOptions::LINEAR)),
                }
            }
            if let (Some(top), Some(texture)) = (skin_top, skin_texture.as_ref()) {
                let points = ui.ctx().pixels_per_point();
                let area = egui::Rect::from_min_size(egui::pos2(top.x / points, top.y / points), egui::vec2(top.width / points, top.height / points));
                let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                ui.ctx().layer_painter(egui::LayerId::background()).image(texture.id(), area, uv, egui::Color32::WHITE);
            }
            if let Some((top, bottom)) = dim {
                let points = ui.ctx().pixels_per_point();
                let rect = |x0: f32, y0: f32, x1: f32, y1: f32| egui::Rect::from_min_max(egui::pos2(x0 / points, y0 / points), egui::pos2(x1 / points, y1 / points));
                let (left, right) = (top.x, top.x + top.width);
                let (above, below) = (top.y, top.y + top.height);
                let (bx0, by0, bx1, by1) = (bottom.x, bottom.y, bottom.x + bottom.width, bottom.y + bottom.height);
                let painter = ui.ctx().layer_painter(egui::LayerId::background());
                let shade = egui::Color32::from_black_alpha(150);
                for area in [rect(left, above, right, by0), rect(left, by1, right, below), rect(left, by0, bx0, by1), rect(bx1, by0, right, by1)] {
                    painter.rect_filled(area, 0.0, shade);
                }
            }
            match &game {
                Some((name, fps, recompiled)) => {
                    actions.extend(menus.game(ui, name, program_id, show_fps.then_some(*fps), *recompiled, fast, jobs, waiting.len(), saved.as_deref()));
                    if let Some(text) = &corner {
                        menus::corner(ui.ctx(), text);
                    }
                }
                None => actions.extend(menus.library(ui, library, settings, jobs, waiting)),
            }
            let own = program_id.is_some_and(|id| settings.has_own(id));
            actions.extend(menus.settings(ui.ctx(), settings, own));
            actions.extend(menus.game_settings(ui.ctx(), settings));
            if menus.multiplayer_open {
                actions.extend(menus.multiplayer(ui.ctx(), settings, room.as_ref()));
            }
            if let Some(cheats) = &cheats {
                actions.extend(menus.cheats(ui.ctx(), cheats));
            }
            if let Some(request) = &keyboard {
                actions.extend(menus.keyboard(ui.ctx(), request));
            }
            actions.extend(menus.compiler_offer(ui.ctx()));
            menus.message(ui.ctx());
        });
        self.library.changed = false;
        for action in actions {
            self.act(action, event_loop);
        }
        overlay
    }

    fn present(&mut self, event_loop: &ActiveEventLoop) {
        // [MIKADO] T120: the top screen's size in the window, DLSS's output
        if let Some(window) = &self.window {
            let size = window.inner_size();
            let (top, _) = layout(size.width, size.height, self.layout.screens(), self.orientation.screen_orientation(), self.top_shape.width(), self.active.integer_scale);
            if let Some(top) = top {
                zakuro_gpu::dlss::set_output(top.width.round() as u32, top.height.round() as u32);
            }
        }
        let overlay = self.interface(event_loop);
        let blank = |screen: Screen| ((std::sync::Arc::new(Vec::new()), screen.width(), screen.height()), None);
        // the right eye's picture only while the 3D shows
        let stereo = self.active.stereo != settings::Stereo3d::Off;
        let (top, bottom, right) = match &mut self.game {
            Some(game) => (
                shown(&mut game.system, Screen::Top),
                shown(&mut game.system, Screen::Bottom),
                stereo.then(|| shown_right(&mut game.system)).flatten(),
            ),
            None => (blank(Screen::Top), blank(Screen::Bottom), None),
        };
        let right = right.unwrap_or_else(|| blank(Screen::Top));
        let Some(backend) = &mut self.backend else { return };
        let (((top, top_width, top_height), top_gpu), ((bottom, bottom_width, bottom_height), bottom_gpu)) = (top, bottom);
        let ((right, right_width, right_height), right_gpu) = right;
        let result = backend.present(
            ScreenImage { width: top_width, height: top_height, pixels: &top, gpu: top_gpu },
            ScreenImage { width: bottom_width, height: bottom_height, pixels: &bottom, gpu: bottom_gpu },
            ScreenImage { width: right_width, height: right_height, pixels: &right, gpu: right_gpu },
            &overlay,
        );
        match result {
            Ok(()) | Err(PresentError::OutOfDate) => {}
            Err(error) => {
                log::error!("presentation failed: {error}");
                event_loop.exit();
            }
        }
    }
}

/// what the multiplayer window shows of Download Play: the offers in the
/// room, and where the guest is.
fn download_play_view(guest: &zakuro_core::download_play::Guest, members: &[zakuro_core::room::Member], library: &Library) -> menus::DlpView {
    use zakuro_core::download_play::Phase;
    let offers = guest
        .offers()
        .iter()
        .map(|heard| {
            let offer = &heard.offer;
            let smdh = library::Smdh::parse(&offer.smdh);
            let own = library.children.iter().any(|own| own.title_id == offer.child);
            let blocked = if offer.guests >= offer.most {
                Some("The host's game takes no more guests.".to_owned())
            } else if !offer.sends_child && !own {
                Some(
                    "The game to download is encrypted on the card, so either player needs a decrypted copy of it: \
                     decrypt the .cia in the card's Download Play partition with GodMode9 and put it in the games folder."
                        .to_owned(),
                )
            } else {
                None
            };
            menus::OfferView {
                child: offer.child,
                title: smdh.as_ref().map(|smdh| smdh.name.clone()).filter(|name| !name.is_empty()).unwrap_or_else(|| format!("{:016X}", offer.child)),
                host: members.iter().find(|member| member.mac == heard.host).map(|member| member.nickname.clone()).unwrap_or_default(),
                icon: smdh.map(|smdh| smdh.icon),
                guests: offer.guests,
                most: offer.most,
                blocked,
            }
        })
        .collect();
    let doing = guest.phase().map(|phase| match phase {
        Phase::Asking => ("Asking the host to join.".to_owned(), None),
        Phase::Waiting => ("Joined. The game downloads once the host starts it.".to_owned(), None),
        Phase::Receiving { got, total } => ("Downloading the game.".to_owned(), Some(*got as f32 / (*total).max(1) as f32)),
        Phase::Ready => ("Ready. Waiting for the host to start the game.".to_owned(), None),
        Phase::Begun { .. } => ("Starting the game.".to_owned(), None),
        Phase::Failed(why) => (why.clone(), None),
    });
    menus::DlpView { offers, doing }
}

/// a screen as the presenter takes it, straight from the GPU when it shares
/// the renderer's device and the GPU drew what the screen shows, else its
/// pixels.
fn shown(system: &mut System, screen: Screen) -> (zakuro_core::Screen, Option<GpuScreen>) {
    if let Some(gpu) = system.gpu_screen(screen) {
        let scale = system.gpu.scale();
        return ((std::sync::Arc::new(Vec::new()), screen.width() * scale, screen.height() * scale), Some(gpu));
    }
    (system.read_screen_scaled(screen), None)
}

/// the top screen's picture for the right eye, as shown gives the screens,
/// when the game draws in 3D.
fn shown_right(system: &mut System) -> Option<(zakuro_core::Screen, Option<GpuScreen>)> {
    if let Some(gpu) = system.gpu_right_eye() {
        let scale = system.gpu.scale();
        return Some(((std::sync::Arc::new(Vec::new()), Screen::Top.width() * scale, Screen::Top.height() * scale), Some(gpu)));
    }
    system.read_right_eye_scaled().map(|screen| (screen, None))
}

/// keeps the renderer kind referenced even when a backend feature is off.
const _: RendererKind = RendererKind::Software;

#[cfg(test)]
mod tests {
    use super::*;

    /// a frame goes unshown only while the game runs behind with a
    /// presenter that waits for the display, a few in a row at most.
    #[test]
    fn frames_go_unshown_only_when_showing_would_wait() {
        assert!(skips_showing(true, true, true, 0));
        assert!(skips_showing(true, true, true, MAX_SKIPPED - 1));
        assert!(!skips_showing(true, true, true, MAX_SKIPPED), "a few in a row at most");
        assert!(!skips_showing(true, true, false, 0), "mailbox shows every frame");
        assert!(!skips_showing(true, false, true, 0), "on time");
        assert!(!skips_showing(false, true, true, 0), "paused");
    }

    /// [MIKADO] HUD: with the game's update both screens show, and going
    /// round the layouts passes the single screen rather than stopping there.
    #[test]
    fn the_single_screen_is_for_the_game_without_its_update() {
        assert_eq!(layout_for(Screens::Hud, false), Screens::Hud);
        assert_eq!(layout_for(Screens::Hud, true), Screens::Overlay);
        for layout in Screens::ALL.into_iter().filter(|&layout| layout != Screens::Hud) {
            assert_eq!(layout_for(layout, true), layout);
            assert_eq!(layout_for(layout, false), layout);
        }
        assert_ne!(Screens::Hud.next(), Screens::Overlay, "F9 goes on from both screens to another layout");
    }

    #[test]
    fn up_and_down_choose_whom_of_the_party_something_is_for() {
        use zakuro_core::services::hid::{InputState, PadState};
        let held = |buttons| InputState { buttons, ..InputState::default() };
        let leaning = |circle_x, circle_y| InputState { circle_x, circle_y, ..InputState::default() };
        let row = HudLayouts::parse(HUD_LAYOUTS);
        assert!(!stacked(&row.pieces(zakuro_gpu::hud::Shows::Ally)), "a row, as on the console");
        let column = HudLayouts::parse("ally 3 2 76 37 0 0 4 52 0.9 under\nally 82 2 76 37 0 0 4 86 0.9 under\n");
        assert!(stacked(&column.pieces(zakuro_gpu::hud::Shows::Ally)));
        let mut upright = Upright::default();
        for input in [held(PadState::UP), held(PadState::DOWN | PadState::A), leaning(0.2, -1.0)] {
            assert_eq!(upright.turned(input, false), input, "nothing changes anywhere else");
        }
        upright.turned(held(PadState::A), true);
        assert_eq!(upright.turned(held(PadState::UP), true), held(PadState::LEFT));
        assert_eq!(upright.turned(held(PadState::DOWN | PadState::A), true), held(PadState::RIGHT | PadState::A));
        assert_eq!(upright.turned(held(PadState::LEFT), true), held(PadState::LEFT));
        assert_eq!(upright.turned(leaning(0.2, 1.0), true), leaning(-1.0, 0.0));
        assert_eq!(upright.turned(leaning(0.0, -0.8), true), leaning(0.8, 0.0));
        assert_eq!(upright.turned(leaning(1.0, 0.3), true), leaning(1.0, 0.3));
        // held while the choice ends, then while the next one begins
        assert_eq!(upright.turned(held(PadState::DOWN), false), held(PadState::empty()));
        assert_eq!(upright.turned(held(PadState::empty()), false), held(PadState::empty()));
        assert_eq!(upright.turned(held(PadState::DOWN), false), held(PadState::DOWN));
        assert_eq!(upright.turned(held(PadState::DOWN), true), held(PadState::empty()));
        assert_eq!(upright.turned(leaning(0.0, 1.0), true), leaning(0.0, 0.0));
        upright.turned(held(PadState::empty()), true);
        assert_eq!(upright.turned(held(PadState::DOWN), true), held(PadState::RIGHT));
    }

    #[test]
    fn a_touches_the_gauntlet_while_it_asks_to_be_touched() {
        use zakuro_core::services::hid::{InputState, PadState};
        let held = |buttons| InputState { buttons, ..InputState::default() };
        assert_eq!(touched_while(held(PadState::A), || true).touch, Some((160, 120)));
        assert!(touched_while(held(PadState::A), || true).buttons.contains(PadState::A), "the button goes on to the game too");
        assert_eq!(touched_while(held(PadState::A), || false).touch, None, "no other screen is touched");
        assert_eq!(touched_while(held(PadState::B), || unreachable!("asked without A")).touch, None);
        let mouse = InputState { touch: Some((1, 2)), ..held(PadState::A) };
        assert_eq!(touched_while(mouse, || true).touch, Some((1, 2)), "the mouse's own touch stays");
    }
}

/// [MIKADO] HUD: the game's one page where only a touch of the bottom screen
/// helps (the Gauntlet's icon, as the story begins): A touches it too, from
/// the keyboard or a controller. The page is looked for only while A is held.
fn touched_by_button(input: zakuro_core::services::hid::InputState, modes: &HudModes) -> zakuro_core::services::hid::InputState {
    touched_while(input, || {
        let (_, tasks, sheets, callers) = zakuro_gpu::hud::signals();
        modes.sort(&tasks, &sheets, &callers) == zakuro_gpu::hud::Shows::Engage
    })
}

/// the input with that touch while the page is up, asked only with A held.
fn touched_while(mut input: zakuro_core::services::hid::InputState, up: impl FnOnce() -> bool) -> zakuro_core::services::hid::InputState {
    /// where the icon is, in the bottom screen's pixels.
    const ICON: (u16, u16) = (160, 120);
    if input.touch.is_none() && input.buttons.contains(zakuro_core::services::hid::PadState::A) && up() {
        input.touch = Some(ICON);
    }
    input
}

/// whether a layout has the party's cards, its first pieces, one under the
/// other rather than in a row.
fn stacked(pieces: &[zakuro_gpu::HudPiece]) -> bool {
    matches!(pieces, [first, second, ..] if first.align == second.align && first.offset[1] != second.offset[1])
}

/// [MIKADO] HUD: whom of the party something is for is chosen among cards in
/// a row on the console, by left and right; where the layout has them in a
/// column, up and down go to the one before and after (left and right still
/// do).
#[derive(Default)]
struct Upright {
    choosing: bool,
    /// a direction held since the choice began or ended, which counts for
    /// neither side of that until it is let go.
    held: bool,
}

impl Upright {
    /// the input the game gets, `choosing` while the column shows.
    fn turned(&mut self, mut input: zakuro_core::services::hid::InputState, choosing: bool) -> zakuro_core::services::hid::InputState {
        use zakuro_core::services::hid::PadState;
        let upright = PadState::UP | PadState::DOWN;
        let leans = input.circle_y != 0.0 && input.circle_y.abs() >= input.circle_x.abs();
        let held = leans || input.buttons.intersects(upright);
        if std::mem::replace(&mut self.choosing, choosing) != choosing {
            self.held = held;
        }
        self.held &= held;
        if !choosing && !self.held {
            return input;
        }
        let (up, down) = (input.buttons.contains(PadState::UP), input.buttons.contains(PadState::DOWN));
        input.buttons.remove(upright);
        if !self.held {
            input.buttons.set(PadState::LEFT, input.buttons.contains(PadState::LEFT) || up);
            input.buttons.set(PadState::RIGHT, input.buttons.contains(PadState::RIGHT) || down);
        }
        if leans {
            input.circle_x = if self.held { 0.0 } else { -input.circle_y };
            input.circle_y = 0.0;
        }
        input
    }
}

/// [MIKADO] HUD: what the single-screen layout knows of the bottom screen,
/// see follow_bottom_screen.
#[derive(Default)]
struct Hud {
    /// the copy of the bottom screen looked at last.
    seen: u64,
    /// what the pictures since a change showed, how many, and since when.
    pending: Option<(zakuro_gpu::hud::Shows, u32, std::time::Instant)>,
    /// what it shows, as far as the HUD went by.
    showing: Option<zakuro_gpu::hud::Shows>,
    /// what showed when F7 last switched by hand, until it changes.
    manual: Option<Option<zakuro_gpu::hud::Shows>>,
    /// the whole bottom screen, as F7 asked, rather than the layout.
    whole: bool,
    /// up and down choose among the party while its cards stand in a column.
    upright: Upright,
    /// the bottom screen shows next to nothing, so it hides.
    blank: bool,
    /// the layout hides the bottom screen (a line `<kind> hide`).
    hide: bool,
    /// the top screen is laid out anew as well (a line `<kind> scene ...`).
    laid_out: bool,
    /// the window keeps the last page while the next one comes, see
    /// follow_bottom_screen.
    turning: bool,
    /// the last screen's pieces the next one doesn't have are gone already.
    thinned: bool,
    /// the game's line of news shows along the foot of the top screen.
    info: bool,
    /// which of the game's draw routines mark which screen.
    modes: HudModes,
    /// how each kind of screen is laid out, from config\hud_layouts.txt.
    layouts: HudLayouts,
    /// F12's report being written, which says where it went once it is.
    report: Option<std::sync::mpsc::Receiver<String>>,
    /// a picture of each screen not seen before, see harvest_tick.
    harvest: harvest::Harvest,
}

impl Hud {
    fn load() -> Hud {
        Hud { layouts: hud_layouts(), modes: hud_modes(), ..Hud::default() }
    }

    /// whether nothing of the bottom screen shows; a page with pieces of the
    /// top screen too keeps them while the bottom one is blank.
    fn hidden(&self) -> bool {
        self.blank && !self.laid_out || self.hide
    }
}

/// [MIKADO] HUD: the folder of F12's report pressed at this time, a number
/// after it when one pressed within the same second has it already.
fn free_report_dir(captures: &Path, stamp: u64) -> PathBuf {
    std::iter::once(captures.join(format!("report-{stamp}")))
        .chain((2..).map(|n| captures.join(format!("report-{stamp}-{n}"))))
        .find(|dir| !dir.exists())
        .expect("a number not taken")
}

/// [MIKADO] HUD: writes F12's report: the two screens, the state (or what
/// went wrong with it, in meta.txt) and meta.txt last.
fn write_hud_report(dir: &Path, bottom: &zakuro_core::Screen, top: &zakuro_core::Screen, state: Result<Vec<u8>, String>, meta: &str) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|error| error.to_string())?;
    for (file, (pixels, width, height)) in [("bottom.png", bottom), ("top.png", top)] {
        let image = image::RgbaImage::from_raw(*width, *height, pixels.to_vec()).ok_or("the picture's size doesn't match")?;
        image.save(dir.join(file)).map_err(|error| format!("{file}: {error}"))?;
    }
    let state = match state {
        Ok(bytes) => std::fs::write(dir.join("game.state"), &bytes).map_err(|error| error.to_string()).map(|()| format!("game.state, {} bytes", bytes.len())),
        Err(error) => Err(error),
    };
    let state = state.unwrap_or_else(|error| format!("not saved: {error}"));
    let sizes = format!("bottom={}x{}\ntop={}x{}\nstate={state}\n", bottom.1, bottom.2, top.1, top.2);
    std::fs::write(dir.join("meta.txt"), format!("{sizes}{meta}")).map_err(|error| error.to_string())
}

/// [MIKADO] HUD: a config file's text, written with the defaults the first
/// time so it can be tuned.
fn hud_config(name: &str, default: &str) -> String {
    match zakuro_common::portable::config().map(|config| config.join(name)) {
        Some(path) => std::fs::read_to_string(&path).unwrap_or_else(|_| {
            let _ = std::fs::write(&path, default);
            default.to_owned()
        }),
        None => default.to_owned(),
    }
}

// [MIKADO] HUD: how each kind of screen is laid out, from config\hud_layouts.txt, and which
// screen shows, from config\hud_modes.txt: read and sorted in zakuro_gpu::hud::config, which
// hudatlas shares, with the defaults below.
use zakuro_gpu::hud::config::{HudLayouts, HudModes};

const HUD_LAYOUTS: &str = "\
# [MIKADO] HUD: the single-screen layouts, a line each:
#   <kind> <x> <y> <width> <height> <across> <down> <move-x> <move-y> <scale> [words]
#     a piece of the bottom screen (x y width height, in its 320x240 pixels, measured on F12
#     captures) put on the top screen: across/down 0 = left/top, 0.5 = centre, 1 = right/bottom,
#     then moved by move-x/move-y top-screen pixels, at scale times its size. the words after it:
#       clear      shows the game's panels as see-through as the game draws them, with no shadow
#                  of its own
#       plate      puts a dark plate under it, its edges feathered, so what it shows reads over a
#                  bright scene once its backdrop is left out
#       under      shows only what is drawn before the split of an `over` line, `over` only what is
#                  drawn from it on; `fit` too cuts it down to what is drawn in its part, wherever
#                  the game puts it there, kept in its place by its own corner
#       narrow     shrinks with a top screen narrower than 16:9, so that pieces side by side there
#                  stay side by side
#       rows       a choice to make, wherever in its part the game puts it: a bar for each row from the
#                  screen's side on, which fades out past the words, the chosen one's darker; with
#                  `plate` dark ones, its words light, or with `clear` white as the game's own
#   <kind> split   both screens side by side, each whole
#   <kind> hide    nothing of the bottom screen
#   <kind> solid   its pieces as the game draws them, backdrop and all; without this
#                  they float over the top screen, the backdrops below left out
#   <kind> key <RRGGBB> [<top> <bottom>]  a flat colour of the game's panels left out of its
#                  floating pieces, in the rows from top to bottom only if they are given
#   <kind> over <top> <bottom>  splits its bottom screen at a menu the game draws over its own
#                  pictures, which starts with a plain bar as wide as the screen in the rows from top
#                  to bottom; `over list` at the first row of a list of places instead. with `light`
#                  after the rows what only adds light from there on covers nothing: it shines on what
#                  the piece lies over
#   <kind> backdrop <texture>...  more textures left out while the kind's pieces float: the
#                  panels its menu is drawn on, which over the scene only box it in; - stands for
#                  the draws with no texture, fill for the plain areas all across the screen a
#                  picture starts with
#   <kind> hints <texture>  the row of buttons along the bottom, drawn from the texture, as plain
#                  hints: their boxes left out, the empty ones too, their labels light, or as dark
#                  as the game's own where they lie on its message window
#   <kind> glow <texture>  the frame drawn from the texture that pulses around a battle's chosen card,
#                  left out, and the plain line around whoever acts: a card cut into pieces only
#                  shows slivers of them
#   <kind> lift <texture>...  the near-black text drawn from these textures (the game's font)
#                  turns light while its pieces float, readable over a dark scene with the grey
#                  backdrop it was drawn for left out; coloured text stays as it is
#   <kind> scene <shift> <bright> <blur> [<shade> <reach>] [painted <texture> [<sides>] | past <texture>]
#                  the top screen laid out anew as well: its scene (the room, the shop) goes all
#                  over the window, <shift> pixels further to the right, <bright> times as bright,
#                  blurred by <blur> pixels, its left edge darker by <shade> as far as <reach>; and
#                  what the game draws over the scene only shows where these pieces put it. a scene
#                  painted flat (a shop) ends at the speech bubble, at a message or at the first
#                  draw from the texture given; one built in 3D goes on for <sides> pixels past the
#                  sides of the screen. where a scene ends, it is mirrored.
#                  past a texture (the grid a menu lies on), what comes after that is the
#                  page's where the scene is only a painting, a town's; over 3D nothing changes
#   <kind> top|frame|art|text|speech|message <x> <y> <width> <height> ... <scale> [words]
#                  a piece of the top screen (of its 400x240 pixels): all over its scene (top); on a
#                  page with a demon's art its sheet and bands (frame), the art, what else is on it
#                  (text); a speech bubble and what comes after it (speech); the window along the
#                  foot the game asks and tells things in (message), which goes there without a
#                  line of its own. `wide` puts it right where the top screen has it, stretched with
#                  it, `band` the same but all across the window
#   speech <texture>  the game's speech bubble
#   backdrop <texture>  a texture of the bottom screen's backdrops (F12 writes each
#                  picture's draws and textures to config\\hud_captures)
# a kind with no line shows the whole bottom screen in a corner, as F7 / L3 does. The kinds, which
# config\\hud_modes.txt tells apart: map maploading bigmap menu empty apps skills status quest equip
# cathedral demon fusing shop place talk explain battle opening action target ally parley effects results
# levelup levelask levelchoice points raised newskill whisper title intro load sound naming engage
# other
# the bottom screen's cloudy backdrop, on the field, in menus and on the title screen (its texture
# holds the grey stripes too; the other textures the F12 captures draw are fonts, sprite sheets and
# portraits, none of them a backdrop)
backdrop 6C4E5237A71752C1
# its speech bubble
speech DD2EB446ED1BD22F
# the map: all of it, its zoom buttons at the right left out, bottom left (its part is the
# settings' Minimap one)
map     3 16 292 206    0 1     6 -6     0.5
# its panel's dark overlay (darkening the map's edges), its frame and the name's band left out:
# draws with no texture
map     backdrop -
# asked for with F7 or L3: the same, big in the middle
bigmap  3 16 292 206    0.5 0.5 0 0     1 plate
bigmap  backdrop -
# the field before its minimap is drawn (about a second after a battle or a load): nothing,
# rather than an empty grey square
maploading hide
# Burroughs and other big menus: big in the middle, under the Macca box
menu    0 0 320 240     0.5 0   0 22     0.88
menu    hints 955D7158A86EF9A9
# the Burroughs App list as the menu, its grey panel kept: the names of apps not bought are grey
apps    0 0 320 240     0.5 0   0 22     0.88
apps    solid
# a screen no rule tells apart: the same, a little smaller, on a dark plate so its lists and text
# read over the scene with its backdrop left out
other   0 0 320 240     0.5 0   0 22     0.8    plate
other   hints 955D7158A86EF9A9
# a battle, kept low and small so the demons stay in view: the party in a row along the foot, under
# the demons' feet and the enemy names, all through it, each one's HP panel with its portrait beside
# it (one under the other, up and down choose an ally instead of left and right). the game draws its menus over the portraits, from a grey bar the commands
# lie on (left out, the buttons floating by themselves; only its rows: the description box's stripes
# have the same grey), so the party is what is drawn under that and the menus what is drawn over it
# who fights along with the party (Jonathan, Walter) has a small bar of their own above the row, which
# the game draws under the cards, from row 172 on, or from 131 on while there are commands
action  3 2 76 37       0.5 1  -155.0 -1    0.85   under
action  82 2 76 37      0.5 1  -60.6 -1     0.85   under
action  161 2 76 37     0.5 1  33.8 -1      0.85   under
action  240 2 76 37     0.5 1  128.2 -1     0.85   under
action  3 39 77 92      0.5 1  -109.1 -1    0.342  under
action  82 39 77 92     0.5 1  -14.7 -1     0.342  under
action  161 39 77 92    0.5 1  79.8 -1      0.342  under
action  240 39 77 92    0.5 1  174.2 -1     0.342  under
action  54 172 212 16       0.5 1  -121.6 -56        0.62   under
action  key BDBEBD 148 188
action  over 148 188
action  glow 0C217706F1577E5A
# the commands coming up at the right above the party, the skill list over them (next to whoever acts, which
# the fitted piece follows)
opening 3 2 76 37       0.5 1  -155.0 -1    0.85   under
opening 82 2 76 37      0.5 1  -60.6 -1     0.85   under
opening 161 2 76 37     0.5 1  33.8 -1      0.85   under
opening 240 2 76 37     0.5 1  128.2 -1     0.85   under
opening 3 39 77 92      0.5 1  -109.1 -1    0.342  under
opening 82 39 77 92     0.5 1  -14.7 -1     0.342  under
opening 161 39 77 92    0.5 1  79.8 -1      0.342  under
opening 240 39 77 92    0.5 1  174.2 -1     0.342  under
opening 54 131 212 16       0.5 1  -121.6 -56        0.62   under
opening 0 133 320 55    1 1    -4 -38       0.45   over
opening 0 39 320 103    1 1    -4 -67       0.8    over fit
opening key BDBEBD 148 188
opening over 148 188
opening glow 0C217706F1577E5A
# and there: what the highlighted command or skill does beside them, and what else the buttons do, at
# the left
battle  3 2 76 37       0.5 1  -155.0 -1    0.85   under
battle  82 2 76 37      0.5 1  -60.6 -1     0.85   under
battle  161 2 76 37     0.5 1  33.8 -1      0.85   under
battle  240 2 76 37     0.5 1  128.2 -1     0.85   under
battle  3 39 77 92      0.5 1  -109.1 -1    0.342  under
battle  82 39 77 92     0.5 1  -14.7 -1     0.342  under
battle  161 39 77 92    0.5 1  79.8 -1      0.342  under
battle  240 39 77 92    0.5 1  174.2 -1     0.342  under
battle  54 131 212 16       0.5 1  -121.6 -56        0.62   under
battle  0 133 320 55    1 1    -4 -38       0.45   over
battle  0 39 320 103    1 1    -4 -67       0.8    over fit
battle  4 189 312 33    1 1    -150 -38     0.5
battle  53 221 54 19    0 1    8 -40        0.7
battle  160 221 53 19   0 1    48 -40       0.7
battle  hints 955D7158A86EF9A9
battle  key BDBEBD 148 188
battle  over 148 188
battle  glow 0C217706F1577E5A
# the target choice: the top screen shows the target, its line and name, so only the skill's bar on
# top and what it does right under it
target  3 2 76 37       0.5 1  -155.0 -1    0.85   under
target  82 2 76 37      0.5 1  -60.6 -1     0.85   under
target  161 2 76 37     0.5 1  33.8 -1      0.85   under
target  240 2 76 37     0.5 1  128.2 -1     0.85   under
target  3 39 77 92      0.5 1  -109.1 -1    0.342  under
target  82 39 77 92     0.5 1  -14.7 -1     0.342  under
target  161 39 77 92    0.5 1  79.8 -1      0.342  under
target  240 39 77 92    0.5 1  174.2 -1     0.342  under
target  54 131 212 16       0.5 1  -121.6 -56        0.62   under
target  30 29 260 20    0.5 0   0 4      0.94   over
target  4 189 312 33    0.5 0  0 26         0.5
target  key BDBEBD 148 188
target  over 148 188
target  glow 0C217706F1577E5A
# whom of the party an item or a skill is for: the party, the chosen one's card green, as the game
# lights it up (its frame left out), and what it does: its light is drawn after the commands' bar
ally    3 2 76 37       0.5 1  -155.0 -1    0.85   under
ally    82 2 76 37      0.5 1  -60.6 -1     0.85   under
ally    161 2 76 37     0.5 1  33.8 -1      0.85   under
ally    240 2 76 37     0.5 1  128.2 -1     0.85   under
ally    3 39 77 92      0.5 1  -109.1 -1    0.342  under
ally    82 39 77 92     0.5 1  -14.7 -1     0.342  under
ally    161 39 77 92    0.5 1  79.8 -1      0.342  under
ally    240 39 77 92    0.5 1  174.2 -1     0.342  under
ally    54 131 212 16       0.5 1  -121.6 -56        0.62   under
ally    3 2 76 37       0.5 1  -155.0 -1    0.85   over
ally    82 2 76 37      0.5 1  -60.6 -1     0.85   over
ally    161 2 76 37     0.5 1  33.8 -1      0.85   over
ally    240 2 76 37     0.5 1  128.2 -1     0.85   over
ally    3 39 77 92      0.5 1  -109.1 -1    0.342  over
ally    82 39 77 92     0.5 1  -14.7 -1     0.342  over
ally    161 39 77 92    0.5 1  79.8 -1      0.342  over
ally    240 39 77 92    0.5 1  174.2 -1     0.342  over
ally    0 133 320 55    1 1    -4 -38       0.45   over
ally    4 189 312 33    1 1    -150 -38     0.5
ally    key BDBEBD 148 188
ally    over 148 188 light
ally    glow 0C217706F1577E5A
# a demon talked over, or anything said in a battle: the party up out of the speech bubble's way, and
# what to answer above it at the right, a bar for each as on the field
parley  3 2 76 37              0 0    4 24       0.9    under
parley  82 2 76 37             0 0    4 58       0.9    under
parley  161 2 76 37            0 0    4 92       0.9    under
parley  240 2 76 37            0 0    4 126      0.9    under
parley  3 39 77 92             0 0    74 24      0.362  under
parley  82 39 77 92            0 0    74 58      0.362  under
parley  161 39 77 92           0 0    74 92      0.362  under
parley  240 39 77 92           0 0    74 126     0.362  under
parley  54 172 212 16           0 0    4 10       0.6    under
parley  over 45 163
parley  glow 0C217706F1577E5A
parley  0 42 320 124           1 1    0 -84      0.75   over rows plate
# who is under what effect: all of it on the top screen
effects hide
# the game explaining something in a window of its own, in a battle or anywhere else: nothing over it,
# nor over the list of relics found
explain hide
# a page about one demon: its name on the band across the top, its art at the right in full, and in
# a column left of it its level, HP and MP, what it resists, its five stats side by side (under each
# other on the console), then the list to choose from and what the choice does, the buttons under
# it. the Cathedral's pages about a demon, its room blurred behind them, the camera moved so that
# Mido's bubble has its place at the bottom right
demon   scene 110 1 16
demon   hints 955D7158A86EF9A9
demon   frame  0 0 400 219     0 0    0 0        1      wide
demon   frame  100 219 60 17   0 0    0 0        1      band
demon   art    0 0 400 240     1 0    0 0        1
demon   text   0 0 255 35      0 0    0 0        1
demon   text   6 200 104 17    0 0    198 18     0.6
demon   text   259 1 131 37    1 0    -4 3       0.75
demon   text   4 37 186 46     0 0    4 38       0.59
demon   text   7 82 157 32.5   0 0    117 39     0.555
demon   text   0 115 57 15.8   0 0    4 67.5     0.6
demon   text   0 131 57 15.8   0 0    45.4 67.5  0.6
demon   text   0 147 57 15.8   0 0    86.9 67.5  0.6
demon   text   0 163 57 15.8   0 0    128.3 67.5 0.6
demon   text   0 179 57 15.8   0 0    169.8 67.5 0.6
demon   0 0 320 221            0 0    4 79.5     0.625  clear
demon   0 221 320 19           0 0    4 221      0.7    clear
demon   speech 0 0 400 240     1 1    0 0        0.66
# the camp menu's skills, and its status and stock: over a town's painting too, with no 3D in it, the
# page is what comes past the grid
skills  scene 0 1 0 past 2C6B92B0F090CA8A
skills  hints 955D7158A86EF9A9
skills  frame  0 0 400 219     0 0    0 0        1      wide
skills  frame  100 219 60 17   0 0    0 0        1      band
skills  art    0 0 400 240     1 0    0 0        1
skills  text   0 0 255 35      0 0    0 0        1
skills  text   6 200 104 17    0 0    198 18     0.6
skills  text   259 1 131 37    1 0    -4 3       0.75
skills  text   4 37 186 46     0 0    4 38       0.59
skills  text   7 82 157 32.5   0 0    117 39     0.555
skills  text   0 115 57 15.8   0 0    4 67.5     0.6
skills  text   0 131 57 15.8   0 0    45.4 67.5  0.6
skills  text   0 147 57 15.8   0 0    86.9 67.5  0.6
skills  text   0 163 57 15.8   0 0    128.3 67.5 0.6
skills  text   0 179 57 15.8   0 0    169.8 67.5 0.6
skills  0 0 320 221            0 0    4 79.5     0.625  clear
skills  0 221 320 19           0 0    4 221      0.7    clear
skills  speech 0 0 400 240     1 1    0 0        0.66
status  scene 0 1 0 past 2C6B92B0F090CA8A
status  hints 955D7158A86EF9A9
status  frame  0 0 400 219     0 0    0 0        1      wide
status  frame  100 219 60 17   0 0    0 0        1      band
status  art    0 0 400 240     1 0    0 0        1
status  text   0 0 255 35      0 0    0 0        1
status  text   6 200 104 17    0 0    198 18     0.6
status  text   259 1 131 37    1 0    -4 3       0.75
status  text   4 37 186 46     0 0    4 38       0.59
status  text   7 82 157 32.5   0 0    117 39     0.555
status  text   0 115 57 15.8   0 0    4 67.5     0.6
status  text   0 131 57 15.8   0 0    45.4 67.5  0.6
status  text   0 147 57 15.8   0 0    86.9 67.5  0.6
status  text   0 163 57 15.8   0 0    128.3 67.5 0.6
status  text   0 179 57 15.8   0 0    169.8 67.5 0.6
status  0 0 320 221            0 0    4 79.5     0.625  clear
status  0 221 320 19           0 0    4 221      0.7    clear
status  speech 0 0 400 240     1 1    0 0        0.66
# equipment, in the camp menu and at the blacksmith's, and the camp menu's saves: the same, the hero's
# model at the right (it is part of the scene), what a choice would change next to each stat
equip   scene 0 1 0
equip   hints 955D7158A86EF9A9
equip   backdrop fill
equip   frame  0 0 230 38      0 0    0 -1       0.96
equip   frame  6 200 104 17    0 0    152 18     0.6
equip   frame  4 37 186 46     0 0    4 38       0.59
equip   frame  7 82 157 32.5   0 0    117 39     0.555
equip   frame  0 115 57 15.8   0 0    4 67.5     0.6
equip   frame  181 118 36 14.5 0 0    38 69.3    0.6
equip   frame  0 131 57 15.8   0 0    62 67.5    0.6
equip   frame  181 134 36 14.5 0 0    96 69.3    0.6
equip   frame  0 147 57 15.8   0 0    120 67.5   0.6
equip   frame  181 150 36 14.5 0 0    154 69.3   0.6
equip   frame  0 163 57 15.8   0 0    178 67.5   0.6
equip   frame  181 166 36 14.5 0 0    212 69.3   0.6
equip   frame  0 179 57 15.8   0 0    236 67.5   0.6
equip   frame  181 182 36 14.5 0 0    270 69.3   0.6
equip   0 0 320 221            0 0    4 79.5     0.625  clear
equip   0 221 320 19           0 0    4 221      0.7    clear
# the camp menu's quests: the quest's title, client and task all across the top, the list under them
# at the left, what it is about at the right. over a painting, what comes past the grid
quest   scene 0 0.8 0 past 2C6B92B0F090CA8A
quest   hints 955D7158A86EF9A9
quest   backdrop fill
quest   frame  0 0 400 81      0 0    0 0        1      wide
quest   frame  6 82 390 158    1 0    -5 85      0.55   narrow
quest   0 0 320 221            0 0    5 85       0.61   clear narrow
quest   0 221 320 19           1 0    -2 221     0.8    clear
# the Cathedral of Shadows: its menu or a list at the left, its room moved over so that Mido stands
# clear of it, and what he says at the bottom right
cathedral scene 110 1 0
cathedral hints 955D7158A86EF9A9
cathedral frame  0 0 400 240   0 0    0 0        1      wide
cathedral 0 0 320 240          0 0    6 10       0.74   clear
cathedral speech 0 0 400 240   1 1    0 0        0.66
# a fusion going on, and the new demon's greeting: the top screen has it all
fusing  hide
# a shop: what it sells or buys at the left, under its name; its picture, wider than the screen,
# moved over so that the keeper stands clear of the list, and what they say at the bottom right
shop    scene 56 1 0 painted E7473AD18D63C365
shop    hints 955D7158A86EF9A9
shop    backdrop fill
shop    top    0 0 400 40      0 0    0 0        1      wide
shop    speech 0 150 400 90    1 1    0 0        0.66
shop    0 0 320 240            0 0    4 26       0.66   clear
# choosing where to go in a town: the places down the left edge under the town's name, the chosen one's
# picture and what it is below them, and the town's art, wider than the screen, moved over so that it
# stands clear of them. OK and Back on the game's own bar along the foot
place   scene 56 1 0
place   hints 955D7158A86EF9A9
place   backdrop fill
place   over list
place   frame 0 0 400 240      0 0    0 0        1      wide
place   151 51 164 101         0 0    5 125      0.66   under clear
place   4 190 312 30           0 0    4 195      0.7    under clear
place   0 10 212 178           0 0    0 20       0.75   over
place   214 222 106 18         1 1    -4 -3      0.75
# a battle's results: the top screen says it all; only the reserve demons' EXP, small at the bottom left
results 10 9 148 32     0 1     4 -4     0.5
# the title screen's menu: its items (New Game to Exit Game) in a column in the middle of the
# screen, in the black below Shin Megami Tensei, clear of the IV at the right and the copyright
# at the bottom; a row each, closer together than the game spaces them (the highlight's dark band
# is lost in the black, the chosen one green); its description and button bar left out. Its text,
# drawn near black for the grey backdrop left out, turns light (lift)
title   40 54 240 18   0.5 0   0 168  0.55
title   40 81 240 18   0.5 0   0 179  0.55
title   40 108 240 18   0.5 0   0 190  0.55
title   40 135 240 18   0.5 0   0 201  0.55
title   40 162 240 18   0.5 0   0 212  0.55
title   lift 433DBBC0F17E0AF3
# the grey panel the menu is drawn on (drawn with no texture, -) and the highlight's band (a white
# sheet the game tints) left out too: the items float by themselves over the black, the chosen one green
title   backdrop 955D7158A86EF9A9 -
# the title screen's Load list, the camp menu's own page: laid out as that one, see equip
load     scene 0 1 0
load     hints 955D7158A86EF9A9
load     backdrop fill
load     frame  0 0 230 38      0 0    0 -1       0.96
load     frame  6 200 104 17    0 0    152 18     0.6
load     frame  4 37 186 46     0 0    4 38       0.59
load     frame  7 82 157 32.5   0 0    117 39     0.555
load     frame  0 115 57 15.8   0 0    4 67.5     0.6
load     frame  181 118 36 14.5 0 0    38 69.3    0.6
load     frame  0 131 57 15.8   0 0    62 67.5    0.6
load     frame  181 134 36 14.5 0 0    96 69.3    0.6
load     frame  0 147 57 15.8   0 0    120 67.5   0.6
load     frame  181 150 36 14.5 0 0    154 69.3   0.6
load     frame  0 163 57 15.8   0 0    178 67.5   0.6
load     frame  181 166 36 14.5 0 0    212 69.3   0.6
load     frame  0 179 57 15.8   0 0    236 67.5   0.6
load     frame  181 182 36 14.5 0 0    270 69.3   0.6
load     0 0 320 221            0 0    4 79.5     0.625  clear
load     0 221 320 19           0 0    4 221      0.7    clear
# a slot with nothing saved in it, there and in the camp menu's saves: the top screen only says so,
# in a bar over the middle, and so does the list, which stays where it is: nothing of it but the scene
empty    scene 0 1 0
empty    hints 955D7158A86EF9A9
empty    backdrop fill
empty    0 0 320 221            0 0    4 79.5     0.625  clear
empty    0 221 320 19           0 0    4 221      0.7    clear
# the title screen's Audio Settings: the volumes in the middle of the title, which is darkened and out
# of focus behind them, their description and the buttons below
sound   scene 0 0.5 4 painted 1
sound   hints 955D7158A86EF9A9
sound   28 18 264 168          0.5 0  0 22       0.98   clear
sound   0 188 320 33           0.5 0  0 190      0.8    clear
sound   0 221 320 19           1 0    -2 221     0.8    clear
# the title screen's intro, before its menu comes up: nothing below (it is black until then)
intro   hide
# a level up, laid out as a page about a demon is, see there: LEVEL UP at the bottom left, and the
# list of the bottom screen, which has every stat before and after, in place of the top screen's own;
# what the chosen stat does under it, and the Equal, Reset and Allot buttons at the bottom right
levelup scene 0 1 0
levelup hints 955D7158A86EF9A9
levelup frame 0 0 400 219      0 0    0 0        1      wide
levelup text 1 216 12 24       0 0    0 0        1      band
levelup text 14 216 386 24     0 1    0 -1       0.72
levelup art 0 0 400 240        1 0    0 0        1
levelup text 0 0 255 35        0 0    0 0        1
levelup text 4 37 186 46       0 0    4 38       0.59
levelup text 7 82 157 32.5     0 0    117 39     0.555
levelup speech 0 0 400 240     1 1    0 0        0.66
levelup over 45 163
levelup 0 0 320 221            0 0    4 68       0.67   clear under
levelup 160 222 158 17         1 1    -4 -4      0.75
# a level up with a message of the game's, or Burroughs speaking: the same, that at the bottom right
levelask scene 0 1 0
levelask hints 955D7158A86EF9A9
levelask frame 0 0 400 219      0 0    0 0        1      wide
levelask text 1 216 12 24       0 0    0 0        1      band
levelask text 14 216 386 24     0 1    0 -1       0.72
levelask art 0 0 400 240        1 0    0 0        1
levelask text 0 0 255 35        0 0    0 0        1
levelask text 4 37 186 46       0 0    4 38       0.59
levelask text 7 82 157 32.5     0 0    117 39     0.555
levelask speech 0 0 400 240     1 1    0 0        0.66
levelask over 45 163
levelask 0 0 320 180            0 0    4 68       0.67   clear under
levelask message 0 178 400 62   1 1    0 0        0.66
# then its Yes and No, above what they are asked with
levelchoice scene 0 1 0
levelchoice hints 955D7158A86EF9A9
levelchoice frame 0 0 400 219      0 0    0 0        1      wide
levelchoice text 1 216 12 24       0 0    0 0        1      band
levelchoice text 14 216 386 24     0 1    0 -1       0.72
levelchoice art 0 0 400 240        1 0    0 0        1
levelchoice text 0 0 255 35        0 0    0 0        1
levelchoice text 4 37 186 46       0 0    4 38       0.59
levelchoice text 7 82 157 32.5     0 0    117 39     0.555
levelchoice speech 0 0 400 240     1 1    0 0        0.66
levelchoice over 45 163
levelchoice 0 0 320 180            0 0    4 68       0.67   clear under
levelchoice 0 42 320 124           1 1    0 -47      0.8    over rows plate
levelchoice message 0 178 400 62   1 1    0 0        0.66
# the App Points it brings, over the top screen's own stats
points  scene 0 1 0
points  hints 955D7158A86EF9A9
points  frame 0 0 400 219      0 0    0 0        1      wide
points  text 1 216 12 24       0 0    0 0        1      band
points  text 14 216 386 24     0 1    0 -1       0.72
points  art 0 0 400 240        1 0    0 0        1
points  text 0 0 255 35        0 0    0 0        1
points  text 4 37 186 46       0 0    4 38       0.59
points  text 7 82 157 32.5     0 0    117 39     0.555
points  speech 0 0 400 240     1 1    0 0        0.66
points  over 45 163
points  text 0 115 217 82      0 0    0 88       0.9
points  61 89 197 19           0 0    4 68       0.75   clear under
points  message 0 178 400 62   1 1    0 0        0.66
# a demon's level up: the top screen says it all
raised  hide
# a demon telling of a new skill, and one teaching its own to Flynn: the demon and the room behind
# it moved to the right, the skills at the left, what it says at the bottom right
newskill scene 110 1 0 painted DD2EB446ED1BD22F
newskill hints 955D7158A86EF9A9
newskill 0 0 320 221           0 0    4 14       0.625  clear
newskill 0 221 320 19          0 0    4 154      0.7    clear
newskill speech 0 0 400 240    1 1    0 0        0.66
whisper  scene 110 1 0 painted DD2EB446ED1BD22F
whisper  hints 955D7158A86EF9A9
whisper  0 0 320 221           0 0    4 14       0.625  clear
whisper  0 221 320 19          0 0    4 154      0.7    clear
whisper  speech 0 0 400 240    1 1    0 0        0.66
# talking, on the field, in a town or at a shop: whom to talk to or what to answer, a bar for each at
# the left above the speech bubble; the scene moved over so that whoever speaks stands clear of them,
# the bubble's tail with it
talk    scene 56 1 0 painted E7473AD18D63C365 36
talk    hints 955D7158A86EF9A9
talk    backdrop fill
talk    over 45 163
talk    frame 0 0 400 240      0 0    0 0        1      wide
talk    speech 0 0 400 240     0 0    0 0        1      wide
talk    0 42 320 124           0 1    0 -84      0.85   over rows plate
# what is asked for and how many there are of it, above the bubble at the other side
talk    148 0 172 24           1 1    -4 -66     0.8    over fit
# the name entry as a new game begins: the name so far over the keyboard, the one it is for beside it
naming  scene 110 1 0
naming  backdrop fill
naming  hints 955D7158A86EF9A9
naming  frame 100 63 200 56    0   0   4 2     1
naming  0 27 320 195     0   0   4 57    0.625 clear
naming  0 221 320 19     0   0   4 221   0.7 clear
# the Gauntlet asking to be touched, in the story's beginning: its icon over the scene. the A button
# touches it, see touched_by_button
engage  backdrop fill
engage  0 84 320 96     0.5 0   0 56    1 clear
";

/// [MIKADO] HUD: config\hud_layouts.txt, written with the defaults the
/// first time.
fn hud_layouts() -> HudLayouts {
    HudLayouts::parse(&hud_config("hud_layouts.txt", HUD_LAYOUTS))
}

#[cfg(test)]
mod hud_layout_tests {
    use super::*;
    use zakuro_gpu::hud::Shows;
    use zakuro_gpu::PieceSource;

    #[test]
    fn a_report_pressed_twice_in_a_second_gets_a_folder_of_its_own() {
        let captures = std::env::temp_dir().join(format!("zakuro-hud-reports-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&captures);
        assert_eq!(free_report_dir(&captures, 7), captures.join("report-7"));
        std::fs::create_dir_all(captures.join("report-7")).unwrap();
        assert_eq!(free_report_dir(&captures, 7), captures.join("report-7-2"));
        std::fs::create_dir_all(captures.join("report-7-2")).unwrap();
        assert_eq!(free_report_dir(&captures, 7), captures.join("report-7-3"));
        assert_eq!(free_report_dir(&captures, 8), captures.join("report-8"));
        let _ = std::fs::remove_dir_all(&captures);
    }

    #[test]
    fn a_report_writes_both_screens_the_state_and_its_meta() {
        let dir = std::env::temp_dir().join(format!("zakuro-hud-report-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let screen = |width: u32, height: u32| (std::sync::Arc::new(vec![255u8; (width * height * 4) as usize]), width, height);
        write_hud_report(&dir, &screen(4, 3), &screen(5, 3), Ok(vec![1, 2, 3]), "kind=menu\n").unwrap();
        assert_eq!(image::open(dir.join("bottom.png")).unwrap().width(), 4);
        assert_eq!(image::open(dir.join("top.png")).unwrap().width(), 5);
        assert_eq!(std::fs::read(dir.join("game.state")).unwrap(), [1, 2, 3]);
        let meta = std::fs::read_to_string(dir.join("meta.txt")).unwrap();
        assert!(meta.starts_with("bottom=4x3\ntop=5x3\nstate=game.state, 3 bytes\nkind=menu\n"), "{meta}");
        let _ = std::fs::remove_dir_all(&dir);
        write_hud_report(&dir, &screen(4, 3), &screen(5, 3), Err("no memory".into()), "").unwrap();
        assert!(!dir.join("game.state").exists());
        assert!(std::fs::read_to_string(dir.join("meta.txt")).unwrap().contains("state=not saved: no memory\n"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_layouts_written_read_back() {
        let layouts = HudLayouts::parse(HUD_LAYOUTS);
        let count = |shows| layouts.pieces(shows).len();
        assert_eq!((count(Shows::Map), count(Shows::Menu), count(Shows::Battle), count(Shows::Action)), (1, 1, 14, 9));
        assert_eq!((count(Shows::Target), count(Shows::Title), count(Shows::Load), count(Shows::LevelUp)), (11, 5, 16, 10));
        assert_eq!((count(Shows::Ally), count(Shows::Empty)), (19, 2));
        for shows in Shows::ALL {
            let party = layouts.pieces(shows).iter().any(|piece| piece.src == [3.0, 2.0, 76.0, 37.0]);
            assert_eq!(layouts.plan(shows, false, true, true, [0.0; 4]).glow.is_some(), party, "{}: no slivers of the frame around a card", shows.name());
        }
        assert_eq!(layouts.lifts.get(&Shows::Title), Some(&vec![0x433DBBC0F17E0AF3]), "the title's text lifted");
        assert_eq!(layouts.plan(Shows::Title, false, true, true, [0.0; 4]).lift, vec![0x433DBBC0F17E0AF3]);
        assert!(layouts.plan(Shows::Title, false, true, false, [0.0; 4]).lift.is_empty(), "only while floating");
        assert_eq!(layouts.pieces(Shows::Menu)[0].src, [0.0, 0.0, 320.0, 240.0]);
        assert_eq!(layouts.pieces(Shows::Battle)[9].align, [1.0, 1.0], "the commands at the bottom right");
        assert_eq!(count(Shows::Other), 1, "a screen no rule knows floats in the middle");
        assert_eq!(layouts.pieces(Shows::Other)[0].src, [0.0, 0.0, 320.0, 240.0]);
        assert!(layouts.pieces(Shows::Other)[0].plate, "on a plate");
        let plated: Vec<Shows> = Shows::ALL.into_iter().filter(|&shows| layouts.pieces(shows).iter().any(|piece| piece.plate && !piece.rows)).collect();
        assert_eq!(plated, [Shows::BigMap, Shows::Other], "no other kind has a plate");
        for shows in Shows::ALL {
            let choice = [Shows::Talk, Shows::Parley, Shows::LevelChoice].contains(&shows);
            let rows: Vec<_> = layouts.pieces(shows).into_iter().filter(|piece| piece.rows).collect();
            assert_eq!(rows.len(), choice as usize, "{}: a choice to make is a bar for each row", shows.name());
            assert!(rows.iter().all(|piece| piece.plate && piece.layer == 2 && layouts.splits.get(&shows) == Some(&zakuro_gpu::hud::Split::Bar(45, 163))), "dark, from its panel on");
        }
        assert_eq!(layouts.splits.get(&Shows::Place), Some(&zakuro_gpu::hud::Split::List));
        assert!(layouts.split.is_empty(), "one screen, never two side by side");
        assert_eq!(layouts.hide, vec![Shows::MapLoading, Shows::Effects, Shows::Explain, Shows::Fusing, Shows::Intro, Shows::Raised]);
        for shows in Shows::ALL {
            assert!(count(shows) > 0 || layouts.hide.contains(&shows), "{} has no line: its whole bottom screen would show in a corner", shows.name());
            let scene = layouts.scenes.contains_key(&shows);
            assert!(scene || layouts.pieces(shows).iter().all(|piece| piece.source == PieceSource::Bottom), "{} takes the top screen apart with no scene", shows.name());
        }
        assert_eq!(count(Shows::Talk), 4);
        assert_eq!(layouts.backdrops, vec![0x6C4E5237A71752C1]);
        assert_eq!(layouts.keys.get(&Shows::Battle), Some(&(0xBDBEBD, Some((148, 188)))), "the commands' grey bar, its rows only");
        assert!(layouts.pieces(Shows::Battle)[10].fit, "the skill list fitted to where it is");
        assert_eq!(layouts.splits.get(&Shows::Battle), Some(&zakuro_gpu::hud::Split::Bar(148, 188)), "the menus apart, from their grey bar on");
        let layers: Vec<u8> = layouts.pieces(Shows::Battle).iter().map(|piece| piece.layer).collect();
        assert_eq!(layers, [1, 1, 1, 1, 1, 1, 1, 1, 1, 2, 2, 0, 0, 0], "the party under the split, the commands and the skill list over it");
        assert_eq!(layouts.speech, 0xDD2EB446ED1BD22F);
        assert_eq!(layouts.solid, vec![Shows::Apps], "every kind floats but the Burroughs App list");
    }

    #[test]
    fn odd_lines_are_skipped_and_pieces_kept_on_the_screen() {
        let layouts = HudLayouts::parse("map 1 2 3\nfoo 0 0 1 1 0 0 0 0 1\nmenu 300 0 100 10 0 0 0 0 1 # a comment\n# map hide\n");
        assert!(layouts.pieces(Shows::Map).is_empty(), "a short line");
        assert!(layouts.hide.is_empty(), "a comment");
        assert_eq!(layouts.pieces(Shows::Menu)[0].src, [300.0, 0.0, 20.0, 10.0]);
    }

    #[test]
    fn a_piece_ending_in_plate_gets_one() {
        let layouts = HudLayouts::parse("other 0 0 320 240 0.5 0 0 22 0.8 plate\nbattle 0 39 320 92 1 1 -4 -33 0.8 over fit plate\nmenu 0 0 320 240 0.5 0 0 22 0.88\n");
        let other = layouts.pieces(Shows::Other)[0];
        assert!(other.plate && !other.fit && other.layer == 0);
        assert_eq!(other.scale, 0.8, "the word after the numbers isn't one of them");
        let battle = layouts.pieces(Shows::Battle)[0];
        assert!(battle.plate && battle.fit && battle.layer == 2, "with the other words");
        assert!(!layouts.pieces(Shows::Menu)[0].plate, "none without the word");
    }
}

const HUD_MODES: &str = "\
# [MIKADO] HUD: which screen the bottom one shows, by what the game's own code runs, a line each:
#   <kind> <task|sheet|caller> <hex> [top]
#     task: a draw callback of the game's task loop; sheet: a sprite sheet drawn from;
#     caller: a place in the game's code that draws sprites (all v1.0.0 addresses);
#     a sheet or caller counts when drawn on the bottom screen, or with top, on the top one
# the first of these kinds marked shows: engage explain naming levelup whisper points results cathedral
# title menu newskill raised battle shop talk place map (explain only without talk: a choice to make
# goes before it); the other kinds are steps of these, and more marks
# tell those apart (commands ready minimap titlemenu plain goods quests info); with none marked, the whole
# bottom screen shows. config\\hud_modes_log.txt records what ran when, and F12 writes a line there
# to find a moment by.
# the Cathedral of Shadows (opened from the camp menu): its draw routines
cathedral task 1ADC98
cathedral task 17FE9C
# its pages about a demon: the sheet its stats come from, on the top screen
demon   sheet 1A top
# a fusion going on, and the new demon's greeting: a place in the code drawing the bottom screen's program
fusing  caller 241050
# a shop's list (with the sheet of the demon pages on the top screen it is laid out as equip), and
# what it sells drawn there: without that the shop's keeper is talked to
shop    sheet 2B
goods   caller 230F7C
goods   caller 2312F0
# the camp menu (Burroughs, skills, items, ...): its draw routines
menu    task 18B1A4
menu    task 1A001C
menu    task 1C3ED4
menu    task 21243C
menu    task 32CB08
# the camp menu's skills: places in the code drawing the skill list (the top screen shows the chosen
# demon's stats and art)
skills  caller 1AEC58
skills  caller 1AEC78
skills  caller 1AED14
# the camp menu's status: a place in the code drawing it (the top screen shows the chosen one's stats)
status  caller 2515C4
# the title screen's menu there to choose from
titlemenu caller 2CA860
# the camp menu's equipment, and the blacksmith's: places in the code drawing what there is to wear
equip   caller 1AE4C4
equip   caller 1AEA08
equip   caller 2DB150
equip   caller 214A30
# the camp menu's quests
quest   caller 290CAC
quest   caller 290CDC
# the list of quests itself, which also opens where they are given and delivered (a tavern), with no
# camp menu
quests  caller 1A6CFC
# the camp menu's Burroughs App list (it runs the quest list's code too)
apps    caller 33171C
# the Play Log, shown like the menu though it runs the quest list's code too
plain   caller 194A7C
plain   caller 194B20
# choosing where to go in a town
place   caller 22AFF0
place   caller 22B024
# a battle's results: the sprite sheet only they draw from, on either screen
results sheet 28
results sheet 28 top
# a battle (commands, skills, targets, every turn): its draw routines
battle  task 1B55F0
battle  task 1E49C4
# a battle's command menu open (commands, skills, targets): places in the code drawing its sprites;
# a battle with none of them is playing its attacks, and shows only the HP bars
commands caller 25D65C
commands caller 25D680
commands caller 25F12C
commands caller 25F618
commands caller 2181D0
commands caller 2602DC
# a battle's target choice (the target grid): places in the code drawing its sprites
target  caller 2F159C
target  caller 2F15BC
target  caller 2F1DBC
target  caller 2F1DD8
# whom of the party something is for: places in the code drawing the party's cards for that
ally    caller 25CFBC
ally    caller 25D2D8
# its commands all there, one of them lit up; before that they are still coming up
ready   caller 2181D0
# and a level up all there: LEVEL UP come to rest on the top screen
ready   caller 1A3A18 top
# a battle stopped for something said (a demon talked over): the message's draw routine
parley  task 1F417C
# or a boss says something by itself: the place in the code drawing the speech bubble (its sheet
# also has the bar with an attack's name)
parley  caller 1B7494 top
# a battle's table of who is under what effect, on the top screen
effects caller 33CA4C top
# the game's own line of news along the foot of the top screen, which what lies there makes room for
info    caller 11AEE4 top
# the title screen: its draw routines (only there), and its Load list's (also in the camp menu)
title   task 2CA7A8
title   task 1E989C
# its Audio Settings
sound   task 2CAFD0
load    task 18F560
load    task 1CDDF8
# a slot with nothing saved in it, on the top screen: there and in the camp menu's saves
empty   caller 1ED9E0 top
# a level up (after a battle's results): places in the code drawing its sprites
levelup caller 3B7460
levelup caller 3B7484
levelup caller 3B780C
levelup caller 3B7AF4
# a level up with a message or with Burroughs speaking (on the top screen), then with its Yes or No to
# choose from
levelask caller 2B9C50 top
levelask caller 2B9C6C top
levelchoice caller 116E40 top
levelchoice caller 116E90 top
# the App Points a level up brings: places in the code drawing them
points  caller 3B6CCC
points  caller 3B6CF4
# a demon's level up: LEVEL UP on the top screen; without that, the demon speaking of a new skill,
# its skills being drawn from here
raised  caller 1A38DC top
newskill caller 187630
newskill caller 188294
# and with the cursor on the new skill itself
newskill caller 187E3C
# the same list for a demon that changes one of its skills
newskill caller 1870C4
# a demon teaching its skills to Flynn: places in the code drawing both their lists
whisper caller 3B4C94
whisper caller 3B5804
# talking on the field: whom to talk to, then what to answer
talk    caller 10A9F4
# the game explaining something in a window of its own: places in the code drawing it on the top screen
explain caller 116AB0 top
explain caller 116C4C top
explain caller 116C74 top
# and the list of what was found (Relics Found), over the foot of the field
explain caller 2CA248 top
explain caller 2CA480 top
explain caller 2CA524 top
# the field (exploring): its draw routines
map     task 1E9414
map     task 1B7E78
# the field's minimap drawn: it starts about a second after a battle or a load, and until then
# the field shows nothing of the bottom screen
minimap task 1D9198
# the name entry's keyboard, as a new game begins
naming  caller 39750C
# the Gauntlet asking to be touched as the story begins
engage  task 2ED5D0
";

/// [MIKADO] HUD: config\hud_modes.txt, written with the defaults the
/// first time.
fn hud_modes() -> HudModes {
    HudModes::parse(&hud_config("hud_modes.txt", HUD_MODES))
}

#[cfg(test)]
mod hud_mode_tests {
    use super::*;
    use zakuro_gpu::hud::config::HudMark;
    use zakuro_gpu::hud::{Shows, TOP};

    #[test]
    fn the_game_s_routines_tell_the_screens_apart() {
        let modes = HudModes::parse(HUD_MODES);
        let field = [0x1E9414, 0x1B7E78, 0x107CCC, 0x1D9198];
        assert_eq!(modes.sort(&field, &[0x11], &[]), Shows::Map);
        assert_eq!(modes.sort(&field[..3], &[0x11], &[]), Shows::MapLoading, "the field before its minimap");
        assert_eq!(modes.sort(&[0x1E9414, 0x18B1A4], &[], &[]), Shows::Menu, "the camp menu over the field");
        assert_eq!(modes.sort(&[0x107CCC], &[0x11], &[]), Shows::Other);
        assert_eq!(modes.sort(&[0x1E9414, 0x1B55F0], &[], &[0x2181D0]), Shows::Battle, "a battle on the field, commands asked");
        assert_eq!(modes.sort(&[0x1E9414, 0x1B55F0], &[], &[0x25D65C]), Shows::Opening, "its commands still coming up");
        assert_eq!(modes.sort(&[0x1B55F0, 0x1F417C], &[], &[0x2181D0]), Shows::Parley, "a demon talked over");
        assert_eq!(modes.sort(&[0x1B55F0], &[], &[0x2181D0, 0x33CA4C | TOP]), Shows::Effects, "who is under what effect");
        assert_eq!(modes.sort(&[0x1B55F0], &[], &[0x11AEE4]), Shows::Action, "attacks playing");
        assert_eq!(modes.sort(&[0x1B55F0], &[0xE | TOP], &[0x1B7494 | TOP]), Shows::Parley, "a boss talking");
        assert_eq!(modes.sort(&[0x1B55F0], &[0xE | TOP], &[0x11A738 | TOP]), Shows::Action, "an attack's name");
        assert_eq!(modes.sort(&[0x18B1A4, 0x1ADC98], &[], &[]), Shows::Cathedral, "the Cathedral, from the camp menu");
        assert_eq!(modes.sort(&[0x18B1A4, 0x1ADC98], &[0x1A | TOP], &[]), Shows::Demon, "its pages about a demon");
        assert_eq!(modes.sort(&[0x18B1A4, 0x1ADC98], &[0x1A | TOP], &[0x241050]), Shows::Fusing, "a fusion going on");
        assert_eq!(modes.sort(&[0x1B55F0], &[], &[0x25D65C, 0x2F159C]), Shows::Target, "choosing a target");
        assert_eq!(modes.sort(&[0x1B55F0], &[], &[0x2181D0, 0x2602DC, 0x25CFBC, 0x25D2D8]), Shows::Ally, "choosing whom of the party to heal");
        assert_eq!(modes.sort(&[0x1B55F0], &[], &[0x2F159C]), Shows::Action, "the target marks without the command menu's");
        assert_eq!(modes.sort(&[0x2CA7A8, 0x1E989C], &[], &[0x2CA860]), Shows::Title, "the title menu");
        assert_eq!(modes.sort(&[0x2CA7A8, 0x1E989C], &[], &[]), Shows::Intro, "the title's intro, before its menu");
        assert_eq!(modes.sort(&[0x18B1A4], &[], &[0x290CAC]), Shows::Quest, "the camp menu's quests");
        assert_eq!(modes.sort(&[], &[0x29, 0x29 | TOP], &[0x290CAC, 0x1A6CFC]), Shows::Quest, "a tavern's quests, to deliver what they ask for");
        assert_eq!(modes.sort(&[], &[], &[0x290CAC]), Shows::Other, "some other list");
        assert_eq!(modes.sort(&[0x18B1A4], &[], &[0x290CAC, 0x33171C]), Shows::Apps, "the Burroughs App list");
        assert_eq!(modes.sort(&[0x18B1A4], &[], &[0x290CAC, 0x194A7C]), Shows::Menu, "the Play Log");
        assert_eq!(modes.sort(&[0x18B1A4], &[], &[0x1AE4C4]), Shows::Equip, "the camp menu's equipment to choose from");
        assert_eq!(modes.sort(&[0x18B1A4], &[0x1A | TOP], &[0x290CAC]), Shows::Status, "a demon's profile, which runs the quest list's code too");
        assert_eq!(modes.sort(&[0x107CCC], &[0x2B], &[0x230F7C]), Shows::Shop, "what a shop sells");
        assert_eq!(modes.sort(&[0x107CCC], &[0x2B, 0x1A | TOP], &[0x230F7C]), Shows::Equip, "what the blacksmith sells, with who would wear it");
        assert_eq!(modes.sort(&[0x107CCC], &[0x2B], &[0x10A9F4]), Shows::Talk, "a choice at the shop, its list sliding out");
        assert_eq!(modes.sort(&[0x107CCC], &[0x11], &[0x22AFF0]), Shows::Place, "choosing where to go in a town");
        assert_eq!(modes.sort(&[0x2CA7A8, 0x18F560], &[], &[]), Shows::Load, "the title's Load list");
        assert_eq!(modes.sort(&[0x2CA7A8, 0x18F560], &[], &[0x214A30, 0x1ED9E0 | TOP]), Shows::Empty, "an empty slot of it");
        assert_eq!(modes.sort(&[0x18B1A4, 0x18F560], &[], &[0x214A30]), Shows::Equip, "the camp menu's saves");
        assert_eq!(modes.sort(&[0x18B1A4, 0x18F560], &[], &[0x214A30, 0x1ED9E0 | TOP]), Shows::Empty, "an empty slot of those");
        assert_eq!(modes.sort(&[0x2CA7A8, 0x18F560], &[], &[0x116BDC | TOP]), Shows::Load, "and with a message on it");
        assert_eq!(modes.sort(&[0x2CA7A8, 0x2CAFD0], &[], &[0x2CA860]), Shows::Sound, "the title's Audio Settings");
        assert_eq!(modes.sort(&[0x1B55F0, 0x18F560], &[0x28], &[0x3B7460, 0x1A3A18 | TOP]), Shows::LevelUp, "a level up, over the results");
        assert_eq!(modes.sort(&[0x1B55F0], &[0x28], &[0x3B7460]), Shows::LevelAsk, "a level up still coming in");
        assert_eq!(modes.sort(&[0x1B55F0], &[0x28], &[0x3B7460, 0x1A3A18 | TOP, 0x2B9C50 | TOP]), Shows::LevelAsk, "a level up asking to proceed");
        assert_eq!(modes.sort(&[0x1B55F0], &[0x28], &[0x3B7460, 0x1A3A18 | TOP, 0x2B9C6C | TOP]), Shows::LevelAsk, "Burroughs speaking over a level up");
        assert_eq!(modes.sort(&[0x1B55F0], &[0x28], &[0x3B7460, 0x1A3A18 | TOP, 0x2B9C6C | TOP, 0x116C4C | TOP]), Shows::Explain, "and explaining it");
        assert_eq!(modes.sort(&[0x1B55F0], &[0x1A | TOP], &[0x1A3224 | TOP]), Shows::Raised, "its page opening, its list not there yet");
        assert_eq!(modes.sort(&[0x1B55F0, 0x1F417C], &[], &[0x2181D0, 0x116AB0 | TOP]), Shows::Explain, "a battle explained");
        assert_eq!(modes.sort(&[0x1B55F0, 0x1F417C], &[], &[0x10A9F4, 0x116AB0 | TOP]), Shows::Parley, "with something to answer, that");
        assert_eq!(modes.sort(&[0x1B55F0], &[0x28], &[0x3B7460, 0x116E40 | TOP]), Shows::LevelChoice, "a level up's Yes or No");
        assert_eq!(modes.sort(&[0x1B55F0], &[0x28], &[0x3B6CCC]), Shows::Points, "the App Points it brings");
        assert_eq!(modes.sort(&[0x107CCC], &[], &[0x187630, 0x1A38DC | TOP]), Shows::Raised, "a demon's level up");
        assert_eq!(modes.sort(&[0x107CCC], &[], &[0x187630]), Shows::NewSkill, "then its new skill");
        assert_eq!(modes.sort(&[0x107CCC], &[], &[0x3B4C94, 0x187630]), Shows::Whisper, "a demon teaching its own to Flynn");
        assert_eq!(modes.sort(&[0x107CCC], &[], &[0x39750C]), Shows::Naming, "the name entry");
        assert_eq!(modes.sort(&[0x107CCC, 0x2ED5D0], &[], &[]), Shows::Engage, "the Gauntlet asking to be touched");
        assert_eq!(modes.sort(&[0x1E9414, 0x1D9198], &[], &[0x232070, 0x2CA248 | TOP]), Shows::Explain, "relics found, no map over them");
        assert_eq!(modes.sort(&[0x18B1A4], &[], &[0x116BDC | TOP]), Shows::Menu, "a message in the camp menu");
        assert_eq!(modes.sort(&[0x18B1A4, 0x18F560], &[], &[]), Shows::Menu, "the camp menu, with the same list's routines");
        assert_eq!(modes.sort(&[0x2F159C], &[], &[0x2F159C]), Shows::Other, "the target mark alone is no battle");
        assert_eq!(modes.sort(&[0x1B55F0], &[0x11, 0x28], &[]), Shows::Results, "the battle's results");
        assert_eq!(modes.sort(&[0x107CCC], &[0x12], &[0x10A9F4, 0x19115C]), Shows::Talk, "whom to talk to");
        assert_eq!(modes.sort(&[0x107CCC], &[0x12], &[0x10A9F4, 0x116E40 | TOP, 0x116E90 | TOP]), Shows::Talk, "what to answer");
        assert_eq!(modes.sort(&[0x1B55F0], &[0x11, 0x28 | TOP], &[]), Shows::Results, "the results' sheet on the top screen");
    }

    #[test]
    fn sprites_count_only_on_the_screen_their_rule_says() {
        let modes = HudModes::parse(HUD_MODES);
        assert_eq!(modes.sort(&[0x1B55F0], &[], &[0x25D65C | TOP]), Shows::Action, "the command menu's place drawing on the top screen");
        assert_eq!(modes.sort(&[0x18B1A4, 0x1ADC98], &[0x1A], &[]), Shows::Cathedral, "the demon pages' sheet on the bottom screen");
        assert_eq!(modes.sort(&[0x107CCC], &[], &[0x10A9F4 | TOP]), Shows::Other, "the talk mark on the top screen");
        let modes = HudModes::parse("map sheet 11 top\nmenu task 18B1A4 top\nbattle caller 25D65C left\n");
        assert_eq!(modes.rules, vec![(HudMark::Screen(Shows::Map), 1, 0x11 | TOP)], "top is for sheets and callers only");
    }


    #[test]
    fn rules_read_from_their_lines() {
        let modes = HudModes::parse("battle sheet 1D # a comment\nfoo task 1\nmap task\nminimap task 1D9198\ncommands caller 25D65C\n");
        assert_eq!(modes.rules, vec![(HudMark::Screen(Shows::Battle), 1, 0x1D), (HudMark::Minimap, 0, 0x1D9198), (HudMark::Commands, 2, 0x25D65C)]);
        assert_eq!(modes.sort(&[], &[0x1D], &[]), Shows::Action, "a battle with a command rule but none of its marks");
        // without a minimap rule, the field shows its map as soon as it's up
        assert_eq!(HudModes::parse("map task 1E9414\n").sort(&[0x1E9414], &[], &[]), Shows::Map);
    }
}
