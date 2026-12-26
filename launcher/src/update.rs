//! [MIKADO] New versions of the port. Each release on GitHub has, next to its zip, a small update.toml that says what's
//! new. The launcher asks for it when it opens, in the background, and says nothing when there's nothing new or no
//! internet. The Update button downloads the zip, checks it, puts its files in the port's folder and starts the new
//! launcher, which builds the game again. The files from before are kept until the build is done, and go back if it isn't.
//!
//! version.txt is the version of the files, target\release\.mikado-version (tools/build writes it) the one the game was
//! built from. They differ after a new version's files were put in, by this or by hand: the game is to be built again.
//!
//! cache\update\ holds an update while it lasts: `Mikado-Single-Screen.zip`, `new\` (what was in it), `before\` (the files
//! replaced), `placed.txt` (which ones) and `mikado.exe` (the game from before).

use super::*;
use std::sync::mpsc;

const PAGE: &str = "https://github.com/jim7687/Mikado-Single-Screen/releases";
const ZIP: &str = "Mikado-Single-Screen.zip";
const LAUNCHER: &str = "SMTIV_PC.exe";
/// the player's own, and what's made on their PC: an update never touches these
const THEIRS: [&str; 8] = ["save", "code", "target", "cache", "build", "backup", "mods", "reports"];
/// folders the build takes everything in: a file the new version doesn't have mustn't stay
const WHOLE: [&str; 1] = ["overrides"];

/// what a release says about itself
#[derive(Clone, Debug, PartialEq)]
pub struct News {
    pub version: String,
    size: u64,
    sha256: String,
    changes: Vec<String>,
    /// the game's code is to be converted again: as long as a first install
    long: bool,
}

#[derive(Default)]
pub struct Update {
    /// the check running, and whether the player asked for it
    pub asked: Option<(mpsc::Receiver<Option<News>>, bool)>,
    pub news: Option<News>,
    /// "Later": not again until the launcher opens again
    pub later: bool,
    /// the game is from another version than the files
    pub outdated: bool,
}

fn numbers(version: &str) -> Option<Vec<u32>> {
    let numbers: Vec<u32> = version.split('.').map(|n| n.parse().ok()).collect::<Option<_>>()?;
    (2..=4).contains(&numbers.len()).then_some(numbers)
}

pub fn read_news(text: &str) -> Option<News> {
    let table: toml::Table = text.parse().ok()?;
    let version = table.get("version")?.as_str()?.to_owned();
    numbers(&version)?;
    let sha256 = table.get("sha256")?.as_str()?.to_lowercase();
    if sha256.len() != 64 || !sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let changes = table.get("changes").and_then(|c| c.as_array()).into_iter().flatten().filter_map(|c| c.as_str());
    Some(News {
        size: table.get("size")?.as_integer()?.try_into().ok()?,
        changes: changes.take(6).map(|c| c.chars().take(200).collect()).collect(),
        long: table.get("long").and_then(|l| l.as_bool()).unwrap_or(false),
        version,
        sha256,
    })
}

fn newer(news: &str, than: &str) -> bool {
    matches!((numbers(news), numbers(than)), (Some(news), Some(than)) if news > than)
}

fn word(path: PathBuf) -> Option<String> {
    std::fs::read_to_string(path).ok().map(|t| t.trim().to_owned()).filter(|t| !t.is_empty())
}

/// the version of the port's files
pub fn installed(root: &Path) -> Option<String> {
    word(root.join("version.txt"))
}

/// the game is there, but built from another version than the files are
pub fn outdated(root: &Path) -> bool {
    let release = root.join("target").join("release");
    release.join("mikado.exe").is_file() && installed(root).is_some_and(|v| word(release.join(".mikado-version")) != Some(v))
}

/// where the releases are: GitHub, or a folder's address to try an update with
fn addresses(version: &str) -> (String, String) {
    match std::env::var("MIKADO_UPDATE_URL") {
        Ok(base) => (format!("{base}/update.toml"), format!("{base}/{ZIP}")),
        Err(_) => (format!("{PAGE}/latest/download/update.toml"), format!("{PAGE}/download/v{version}/{ZIP}")),
    }
}

/// what the latest release says, or None without internet, or when it says nothing
fn ask() -> Option<News> {
    let mut curl = Command::new(system32("curl.exe"));
    curl.args(["-s", "-L", "--fail", "--connect-timeout", "5", "--max-time", "10", "--max-filesize", "65536"]).arg(addresses("").0);
    curl.stdin(std::process::Stdio::null());
    no_window(&mut curl);
    let out = curl.output().ok()?;
    out.status.success().then(|| read_news(&String::from_utf8_lossy(&out.stdout)))?
}

fn dir(root: &Path) -> PathBuf {
    root.join("cache").join("update")
}

/// an update's files went in, or were going in, and its game isn't built yet
fn placed(root: &Path) -> bool {
    dir(root).join("placed.txt").is_file()
}

/// every file under a folder, by its path from it
fn files_under(base: &Path) -> std::io::Result<Vec<PathBuf>> {
    let (mut files, mut dirs) = (Vec::new(), vec![base.to_path_buf()]);
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(dir)? {
            let entry = entry?;
            if entry.file_type()?.is_dir() {
                dirs.push(entry.path());
            } else {
                files.push(entry.path().strip_prefix(base).unwrap().to_path_buf());
            }
        }
    }
    files.sort();
    Ok(files)
}

fn is_theirs(rel: &Path) -> bool {
    let first = rel.components().next().map(|c| c.as_os_str().to_string_lossy().to_lowercase()).unwrap_or_default();
    THEIRS.contains(&&first[..])
}

/// moves a file, making its folder. A program that runs can be moved too, though not written over
fn move_file(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to.parent().unwrap())?;
    std::fs::rename(from, to)
}

/// cargo goes by a file's time, and one out of a zip can be older than the last build
fn touch(file: &Path) -> std::io::Result<()> {
    std::fs::File::options().write(true).open(file)?.set_modified(std::time::SystemTime::now())
}

/// puts the files in cache\update\new in the port's folder. All of them, or it's as before
fn place(root: &Path, version: &str) -> Result<(), String> {
    let new = dir(root).join("new");
    let before = dir(root).join("before");
    if installed(&new).as_deref() != Some(version) || !new.join(LAUNCHER).is_file() {
        return Err("version.txt".into());
    }
    let result = (|| -> std::io::Result<()> {
        let _ = std::fs::remove_dir_all(&before);
        let same = |rel: &PathBuf| matches!((std::fs::read(new.join(rel)), std::fs::read(root.join(rel))), (Ok(a), Ok(b)) if a == b);
        let mut files: Vec<PathBuf> = files_under(&new)?.into_iter().filter(|rel| !is_theirs(rel) && !same(rel)).collect();
        // version.txt last: it's there when all the others are
        files.sort_by_key(|rel| rel == Path::new("version.txt"));
        let mut gone = Vec::new();
        for folder in WHOLE.iter().filter(|f| root.join(f).is_dir()) {
            gone.extend(files_under(&root.join(folder))?.into_iter().map(|rel| Path::new(folder).join(rel)).filter(|rel| !new.join(rel).is_file()));
        }
        let list: String = gone.iter().chain(&files).map(|rel| format!("{}{}\n", if root.join(rel).exists() { "" } else { "+" }, rel.display())).collect();
        std::fs::write(dir(root).join("placed.txt"), list)?;
        let old = installed(root).unwrap_or_default();
        for rel in gone.iter().chain(&files) {
            let file = root.join(rel);
            if file.exists() {
                // the layouts can be the player's own work: a copy stays
                if rel.starts_with("config") {
                    let keep = root.join("config").join("old").join(format!("v{old}"));
                    std::fs::create_dir_all(&keep)?;
                    std::fs::copy(&file, keep.join(rel.file_name().unwrap()))?;
                }
                move_file(&file, &before.join(rel))?;
            }
            if new.join(rel).is_file() {
                move_file(&new.join(rel), &file)?;
                touch(&file)?;
            }
        }
        Ok(())
    })();
    result.map_err(|error| {
        put_back(root);
        error.to_string()
    })
}

/// the version from before again: the files replaced, and the game
fn put_back(root: &Path) -> bool {
    let dir = dir(root);
    let mut ok = true;
    // version.txt first this time, so that a stop in the middle isn't taken for a finished update
    let list = std::fs::read_to_string(dir.join("placed.txt")).unwrap_or_default();
    for (at, line) in list.lines().rev().enumerate() {
        let rel = line.trim_start_matches('+');
        let (file, old) = (root.join(rel), dir.join("before").join(rel));
        if old.is_file() || line.starts_with('+') {
            // moved away, not deleted: the launcher that runs can be one of them
            if file.exists() {
                ok &= move_file(&file, &dir.join("failed").join(at.to_string())).is_ok();
            }
            if old.is_file() {
                ok &= move_file(&old, &file).and_then(|()| touch(&file)).is_ok();
            }
        }
    }
    ok &= game_back(root);
    if ok {
        let _ = std::fs::remove_file(dir.join("placed.txt"));
        let _ = std::fs::remove_dir_all(dir.join("before"));
        let _ = std::fs::remove_dir_all(dir.join("new"));
        let _ = std::fs::remove_dir_all(dir.join("failed"));
    }
    ok
}

fn kept_game(root: &Path) -> PathBuf {
    dir(root).join("mikado.exe")
}

/// before the game is built again: the one there is kept (cargo writes over it), and cargo is made to look at everything
/// when the files came in by hand, with the times they had in the zip
pub fn before_build(root: &Path) -> Result<(), String> {
    if !outdated(root) {
        return Ok(());
    }
    let exe = root.join("target").join("release").join("mikado.exe");
    let kept = kept_game(root);
    if !kept.is_file() {
        std::fs::create_dir_all(dir(root)).map_err(|e| e.to_string())?;
        let part = kept.with_extension("part");
        std::fs::copy(&exe, &part).and_then(|_| std::fs::rename(&part, &kept)).map_err(|e| e.to_string())?;
    }
    if !placed(root) {
        for target in [root.join("target"), root.join("tools").join("build").join("target")] {
            let _ = std::fs::remove_dir_all(target.join("release").join(".fingerprint"));
        }
    }
    Ok(())
}

fn game_back(root: &Path) -> bool {
    let (kept, exe) = (kept_game(root), root.join("target").join("release").join("mikado.exe"));
    if !kept.is_file() {
        return true;
    }
    // cargo's own copy is the same file by another name: this one is removed, not written over
    let _ = std::fs::remove_file(&exe);
    move_file(&kept, &exe).is_ok()
}

/// after an install, however it ended. True: the version from before is back
pub fn after_build(root: &Path, built: bool) -> bool {
    let update = placed(root);
    if built && !outdated(root) {
        let _ = std::fs::remove_dir_all(dir(root));
        return false;
    }
    if built {
        return false;
    }
    if update {
        return put_back(root);
    }
    game_back(root);
    false
}

/// an update stopped while its files were going in or back (the PC went off): the version from before again. version.txt
/// goes in last and back first, so its places tell
pub fn mend(root: &Path) {
    if !placed(root) {
        return;
    }
    if installed(&dir(root).join("new")).is_some() || installed(&dir(root).join("before")).is_none() {
        put_back(root);
    } else if !outdated(root) {
        let _ = std::fs::remove_dir_all(dir(root));
    }
}

/// the game is open: its program can't be replaced
fn game_open(root: &Path) -> bool {
    let exe = root.join("target").join("release").join("mikado.exe");
    exe.is_file() && std::fs::File::options().write(true).open(exe).is_err()
}

impl Launcher {
    /// asks GitHub in the background
    pub fn check_updates(&mut self, ctx: &egui::Context, by_hand: bool) {
        let (send, asked) = mpsc::channel();
        self.update.asked = Some((asked, by_hand));
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = send.send(ask());
            ctx.request_repaint();
        });
    }

    /// the answer, when it's there
    pub fn poll_update(&mut self, wait: bool) {
        let Some((asked, by_hand)) = &self.update.asked else { return };
        let answer = if wait { asked.recv().ok() } else { asked.try_recv().ok() };
        let Some(answer) = answer else { return };
        let by_hand = *by_hand;
        self.update.asked = None;
        let installed = installed(&self.root).unwrap_or_default();
        let answered = answer.is_some();
        self.update.news = answer.filter(|n| newer(&n.version, &installed));
        if by_hand {
            self.update.later = false;
            self.status = match (&self.update.news, answered) {
                (Some(_), _) => String::new(),
                (None, true) => self.t("Você já tem a versão mais nova.").into(),
                (None, false) => self.t("Não foi possível procurar uma versão nova: confira a internet.").into(),
            };
        }
    }

    fn start_steps(&mut self, steps: Vec<Step>) {
        self.save_launcher();
        let _ = std::fs::create_dir_all(self.root.join("build"));
        let _ = std::fs::write(self.root.join("build").join("install.log"), format!("SMTIV_PC update: steps {steps:?}\n"));
        self.status.clear();
        self.begin(steps, true);
    }

    /// builds the game from the new files, with none of the settings changed
    pub fn finish_update(&mut self) {
        if !matches!(self.rom_check, Some(Ok(()))) {
            self.status = self.t("Escolha o .3ds descriptografado de Shin Megami Tensei IV (EUA).").into();
            return;
        }
        if game_open(&self.root) {
            self.status = self.t("Feche o jogo primeiro.").into();
            return;
        }
        self.tools = Tools::find();
        let mut steps = self.plan(parts(false, false, false, false));
        if self.active_translation().is_some_and(|t| t.title.is_some()) && !have_translate_tool(&self.root) {
            steps.extend([Step::TranslateTool, Step::Translation]);
        }
        self.start_steps(steps);
    }

    pub fn start_update(&mut self) {
        // one whose game is still to be built comes first: its files from before are kept only once
        if self.update.outdated {
            self.finish_update();
            return;
        }
        if game_open(&self.root) {
            self.status = self.t("Feche o jogo primeiro.").into();
            return;
        }
        if !matches!(self.rom_check, Some(Ok(()))) {
            self.status = self.t("Escolha o .3ds descriptografado de Shin Megami Tensei IV (EUA).").into();
            return;
        }
        self.start_steps(vec![Step::GetUpdate, Step::PlaceUpdate]);
    }

    /// Step::GetUpdate: the download (one that's there already and right isn't made again)
    pub fn get_update(&mut self) -> Result<Vec<Command>, String> {
        let news = self.update.news.clone().ok_or("update.toml")?;
        std::fs::create_dir_all(dir(&self.root)).map_err(|e| e.to_string())?;
        let zip = dir(&self.root).join(ZIP);
        if is_the_one(&zip, &news.sha256) {
            return Ok(Vec::new());
        }
        let part = unchecked(&zip);
        let _ = std::fs::remove_file(&part);
        let command = self.logged(curl(&addresses(&news.version).1, &part), Step::GetUpdate.log());
        if let Some(install) = &mut self.install {
            install.download = Some((part, news.size));
        }
        Ok(vec![command])
    }

    /// its check
    pub fn got_update(&self) -> Result<(), String> {
        let bad = || self.t(BAD_DOWNLOAD).to_owned();
        let news = self.update.news.as_ref().ok_or_else(bad)?;
        let zip = dir(&self.root).join(ZIP);
        if is_the_one(&zip, &news.sha256) {
            return Ok(());
        }
        let part = unchecked(&zip);
        if is_the_one(&part, &news.sha256) && std::fs::rename(&part, &zip).is_ok() {
            return Ok(());
        }
        let _ = std::fs::remove_file(&part);
        Err(bad())
    }

    /// Step::PlaceUpdate: the zip opened
    pub fn open_update(&mut self) -> Result<Command, String> {
        let new = dir(&self.root).join("new");
        let _ = std::fs::remove_dir_all(&new);
        std::fs::create_dir_all(&new).map_err(|e| e.to_string())?;
        let mut tar = Command::new(system32("tar.exe"));
        tar.arg("-xf").arg(dir(&self.root).join(ZIP)).arg("-C").arg(&new).args(["--strip-components", "1"]);
        Ok(self.logged(tar, Step::PlaceUpdate.log()))
    }

    /// its files put in, and the new launcher started: it does the rest
    pub fn place_update(&mut self) -> Result<(), String> {
        let version = self.update.news.as_ref().map(|n| n.version.clone()).unwrap_or_default();
        place(&self.root, &version).map_err(|why| format!("{} ({why})", self.t("Os arquivos novos não puderam ser colocados; nada mudou.")))?;
        // all in: from here on it's the build that's left
        let _ = std::fs::remove_dir_all(dir(&self.root).join("new"));
        let mut launcher = Command::new(self.root.join(LAUNCHER));
        launcher.arg("--finish-update").current_dir(&self.root);
        match launcher.spawn() {
            Ok(_) => std::process::exit(0),
            Err(error) => {
                put_back(&self.root);
                Err(format!("{} ({error})", self.t("Os arquivos novos não puderam ser colocados; nada mudou.")))
            }
        }
    }

    /// what's new, over the tabs
    pub fn update_card(&mut self, ui: &mut egui::Ui) {
        if self.update.later || (!self.update.outdated && self.update.news.is_none()) {
            return;
        }
        let free = self.precompile.is_none() && self.job.is_none();
        let installed = installed(&self.root).unwrap_or_default();
        egui::Frame::new()
            .fill(Color32::from_rgb(26, 34, 46))
            .stroke(egui::Stroke::new(1.0, ACCENT))
            .corner_radius(6.0)
            .inner_margin(egui::Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let button = |text: &str| {
                    egui::Button::new(RichText::new(text).size(16.0).strong().color(Color32::WHITE)).fill(Color32::from_rgb(38, 140, 77)).min_size(egui::vec2(140.0, 32.0))
                };
                if self.update.outdated {
                    ui.label(RichText::new(self.t("Falta terminar a atualização")).size(18.0).strong().color(ACCENT));
                    ui.label(format!("{} v{installed}. {}", self.t("Os arquivos já são da versão"), self.t("Falta compilar o jogo de novo no seu PC, o que costuma levar alguns minutos.")));
                    ui.horizontal(|ui| {
                        if ui.add_enabled(free, button(self.t("Terminar"))).clicked() {
                            self.finish_update();
                        }
                        if ui.button(self.t("Depois")).clicked() {
                            self.update.later = true;
                        }
                    });
                    return;
                }
                let Some(news) = self.update.news.clone() else { return };
                ui.label(RichText::new(format!("{}: v{}", self.t("Versão nova"), news.version)).size(18.0).strong().color(ACCENT));
                ui.label(RichText::new(format!("{} v{installed}", self.t("Você tem a"))).weak());
                for change in &news.changes {
                    ui.label(format!("•  {change}"));
                }
                let time = if news.long {
                    "Baixa uns 40 MB e compila o jogo de novo no seu PC: desta vez 20 a 40 minutos, como na primeira. Seus saves e ajustes ficam."
                } else {
                    "Baixa uns 40 MB e compila o jogo de novo no seu PC, o que costuma levar alguns minutos. Seus saves e ajustes ficam."
                };
                ui.label(RichText::new(self.t(time)).weak());
                ui.horizontal(|ui| {
                    if ui.add_enabled(free, button(self.t("Atualizar"))).clicked() {
                        self.start_update();
                    }
                    if ui.button(self.t("Depois")).clicked() {
                        self.update.later = true;
                    }
                    if ui.button(self.t("Ver no GitHub")).clicked() {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(format!("{PAGE}/tag/v{}", news.version)));
                    }
                });
            });
    }

    /// the version there is, and the switch, in the Install tab
    pub fn update_section(&mut self, ui: &mut egui::Ui) {
        section(ui, self.t("Versões novas"));
        ui.horizontal(|ui| {
            ui.label(format!("{} v{}", self.t("Você tem a"), installed(&self.root).unwrap_or_else(|| "?".into())));
            let asking = self.update.asked.is_some();
            if ui.add_enabled(!asking, egui::Button::new(self.t(if asking { "Procurando..." } else { "Procurar agora" }))).clicked() {
                self.check_updates(ui.ctx(), true);
            }
        });
        if ui.checkbox(&mut self.look_for_updates, self.lang.t("Procurar uma versão nova no GitHub ao abrir (nada sobre você é enviado)")).changed() {
            self.save_launcher();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(root: &Path, files: &[(&str, &str)]) {
        for (rel, text) in files {
            let file = root.join(rel);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, text).unwrap();
        }
    }

    fn read(root: &Path, rel: &str) -> String {
        std::fs::read_to_string(root.join(rel)).unwrap_or_else(|_| "-".into())
    }

    /// v1 installed and built, v2 in cache\update\new
    fn port(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("mikado-launcher-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        write(&root, &[
            ("version.txt", "1.0\n"), ("SMTIV_PC.exe", "launcher 1"), ("src/a.rs", "a 1"), ("src/same.rs", "same"), ("overrides/gone.c", "gone"),
            ("config/hud_layouts.txt", "my own"), ("config/settings.toml", "mine"), ("save/slot", "mine"), ("code/lib", "made"),
            ("target/release/mikado.exe", "game 1"), ("target/release/.mikado-version", "1.0\n"),
        ]);
        write(&dir(&root).join("new"), &[
            ("version.txt", "2.0\n"), ("SMTIV_PC.exe", "launcher 2"), ("src/a.rs", "a 2"), ("src/same.rs", "same"), ("src/deep/b.rs", "b 2"),
            ("overrides/new.c", "new"), ("config/hud_layouts.txt", "layouts 2"), ("save/slot", "never"),
        ]);
        root
    }

    fn is_v1(root: &Path) {
        for (rel, text) in [("version.txt", "1.0\n"), ("SMTIV_PC.exe", "launcher 1"), ("src/a.rs", "a 1"), ("src/deep/b.rs", "-"), ("overrides/gone.c", "gone"),
            ("overrides/new.c", "-"), ("config/hud_layouts.txt", "my own"), ("save/slot", "mine"), ("target/release/mikado.exe", "game 1")] {
            assert_eq!(read(root, rel), text, "{rel}");
        }
        assert!(!outdated(root) && !placed(root));
    }

    #[test]
    fn news_is_read_and_compared() {
        let sum = "a".repeat(64);
        let text = format!("version = \"0.1.10\"\nsize = 5\nsha256 = \"{sum}\"\nchanges = [\"one\", \"two\"]\n");
        let news = read_news(&text).unwrap();
        assert_eq!((news.size, news.changes.len(), news.long), (5, 2, false));
        assert!(newer(&news.version, "0.1.9") && !newer("0.1.9", "0.1.10") && !newer("0.1.9", "0.1.9") && !newer("0.2", ""));
        for bad in ["", "<html>", &text.replace("0.1.10", "../../x"), &text.replace("0.1.10", "1"), &text.replace("aa", "zz"), &text.replace("size = 5", "size = -5")] {
            assert_eq!(read_news(bad), None, "{bad}");
        }
    }

    #[test]
    fn an_update_goes_in_and_is_built() {
        let root = port("in");
        place(&root, "2.0").unwrap();
        for (rel, text) in [("version.txt", "2.0\n"), ("SMTIV_PC.exe", "launcher 2"), ("src/a.rs", "a 2"), ("src/deep/b.rs", "b 2"), ("overrides/gone.c", "-"),
            ("overrides/new.c", "new"), ("config/hud_layouts.txt", "layouts 2"), ("config/old/v1.0/hud_layouts.txt", "my own"), ("config/settings.toml", "mine"),
            ("save/slot", "mine"), ("code/lib", "made"), ("target/release/mikado.exe", "game 1")] {
            assert_eq!(read(&root, rel), text, "{rel}");
        }
        std::fs::remove_dir_all(dir(&root).join("new")).unwrap();
        mend(&root);
        assert!(outdated(&root) && placed(&root), "a finished one isn't undone");
        before_build(&root).unwrap();
        write(&root, &[("target/release/mikado.exe", "game 2"), ("target/release/.mikado-version", "2.0\n")]);
        assert!(!after_build(&root, true));
        assert_eq!(read(&root, "target/release/mikado.exe"), "game 2");
        assert!(!outdated(&root) && !dir(&root).exists());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_build_that_fails_brings_the_old_version_back() {
        let root = port("back");
        place(&root, "2.0").unwrap();
        before_build(&root).unwrap();
        write(&root, &[("target/release/mikado.exe", "half")]);
        assert!(after_build(&root, false));
        is_v1(&root);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_file_in_use_or_a_stop_changes_nothing() {
        use std::os::windows::fs::OpenOptionsExt;
        let root = port("stop");
        let held = std::fs::File::options().read(true).share_mode(1).open(root.join("src/a.rs")).unwrap();
        assert!(place(&root, "2.0").is_err());
        drop(held);
        is_v1(&root);
        assert!(place(&port("stop"), "3.0").is_err(), "not the version it says");
        // the PC went off with some of the files in
        let root = port("stop");
        place(&root, "2.0").unwrap();
        write(&dir(&root).join("new"), &[("version.txt", "2.0\n")]);
        std::fs::rename(dir(&root).join("before/version.txt"), root.join("version.txt")).unwrap();
        mend(&root);
        is_v1(&root);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn files_put_in_by_hand_are_built_too() {
        let root = port("hand");
        write(&root, &[("version.txt", "2.0\n"), ("target/release/.fingerprint/x", "x")]);
        assert!(outdated(&root));
        before_build(&root).unwrap();
        assert!(!root.join("target/release/.fingerprint").exists());
        write(&root, &[("target/release/mikado.exe", "half")]);
        assert!(!after_build(&root, false));
        assert_eq!(read(&root, "target/release/mikado.exe"), "game 1");
        std::fs::remove_dir_all(&root).unwrap();
    }
}
