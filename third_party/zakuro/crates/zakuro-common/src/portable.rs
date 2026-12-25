//! [MIKADO] T070: a portable install. Settings, saves, mods and caches live
//! in the project folder, not in the system's folders for them: the folder
//! holding the `.mikado` marker, found from the program upwards (the program
//! is at target/release/ in it), or the one MIKADO_ROOT names.
//!
//!     <root>/config/settings.toml   settings
//!     <root>/save/                  saves, save states, cheats, logs
//!     <root>/mods/<title id>/       texture packs, button icons
//!     <root>/cache/                 compiled pipelines

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// the file that marks the root of a portable install.
pub const MARKER: &str = ".mikado";

/// the root of the portable install this program is in, none when it is not
/// in one, and the system's folders are used.
pub fn root() -> Option<&'static Path> {
    static ROOT: OnceLock<Option<PathBuf>> = OnceLock::new();
    ROOT.get_or_init(|| {
        if let Some(dir) = std::env::var_os("MIKADO_ROOT").filter(|dir| !dir.is_empty()) {
            return Some(PathBuf::from(dir));
        }
        let exe = std::env::current_exe().ok()?;
        find(exe.parent()?)
    })
    .as_deref()
}

/// the nearest folder from dir upwards that holds the marker.
pub fn find(dir: &Path) -> Option<PathBuf> {
    dir.ancestors().find(|dir| dir.join(MARKER).is_file()).map(Path::to_path_buf)
}

/// the folder for settings.
pub fn config() -> Option<PathBuf> {
    root().map(|root| root.join("config"))
}

/// the folder for saves and the rest of the data.
pub fn save() -> Option<PathBuf> {
    root().map(|root| root.join("save"))
}

/// the folder mods go in, by title.
/// [MIKADO] T130: the folder translations go in, each a folder of its own.
pub fn translations() -> Option<PathBuf> {
    root().map(|root| root.join("translations"))
}

pub fn mods() -> Option<PathBuf> {
    root().map(|root| root.join("mods"))
}

/// the folder for caches.
pub fn cache() -> Option<PathBuf> {
    root().map(|root| root.join("cache"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_marker_is_found_from_below() {
        let root = std::env::temp_dir().join(format!("mikado-portable-{}", std::process::id()));
        let below = root.join("target").join("release");
        std::fs::create_dir_all(&below).unwrap();
        assert_eq!(find(&below), None);
        std::fs::write(root.join(MARKER), "").unwrap();
        assert_eq!(find(&below), Some(root.clone()));
        std::fs::remove_dir_all(&root).unwrap();
    }
}
