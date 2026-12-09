//! User settings that survive a restart. Plain `key = value` lines in
//! `<config dir>/equis/settings.txt` (Windows: %APPDATA%\equis, Linux:
//! ~/.config/equis). Small on purpose: no parser dependency.

use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenderMode {
    /// Hardware GPU adapter, Servo frames shared zero-copy with Slint.
    Hardware,
    /// CPU adapter for Slint, Servo frames read back through the CPU.
    Software,
}

impl RenderMode {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "hardware" | "gpu" => Some(Self::Hardware),
            "software" | "cpu" => Some(Self::Software),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Hardware => "hardware",
            Self::Software => "software",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Settings {
    pub render_mode: RenderMode,
}

impl Default for Settings {
    fn default() -> Self {
        Self { render_mode: RenderMode::Hardware }
    }
}

impl Settings {
    fn path() -> Option<PathBuf> {
        Some(dirs::config_dir()?.join("equis").join("settings.txt"))
    }

    /// Missing or unreadable file: defaults.
    pub fn load() -> Self {
        let mut settings = Self::default();
        let Some(text) = Self::path().and_then(|p| std::fs::read_to_string(p).ok()) else {
            return settings;
        };
        for line in text.lines() {
            if let Some((key, value)) = line.split_once('=') {
                if key.trim() == "render_mode" {
                    if let Some(mode) = RenderMode::parse(value) {
                        settings.render_mode = mode;
                    }
                }
            }
        }
        settings
    }

    pub fn save(&self) -> std::io::Result<()> {
        let path = Self::path().ok_or_else(|| std::io::Error::other("no config directory"))?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(path, format!("render_mode = {}\n", self.render_mode.as_str()))
    }
}

/// The browser used to be called tRUST: move its folders to the new names once,
/// so settings and the user's filter lists survive the rename. The old engine
/// cache is only a cache: removed, it is rebuilt under the new name.
/// THREAD: main, at start-up before any other thread (a few renames, once).
pub fn migrate_from_old_name() {
    let moves =
        [(dirs::config_dir(), "tRUST", "equis"), (dirs::data_dir(), "trust-browser", "equis")];
    for (base, old, new) in moves {
        let Some(base) = base else { continue };
        let (old, new) = (base.join(old), base.join(new));
        // Case-insensitive file systems (Windows): "tRUST" and "equis" differ, fine.
        if old.is_dir() && !new.exists() {
            match std::fs::rename(&old, &new) {
                Ok(()) => log::info!("moved {} to {}", old.display(), new.display()),
                Err(e) => log::warn!("cannot move {} to {}: {e}", old.display(), new.display()),
            }
        }
    }
    if let Some(old_cache) = dirs::cache_dir().map(|c| c.join("trust-browser")) {
        if old_cache.is_dir() {
            let _ = std::fs::remove_dir_all(old_cache);
        }
    }
}

/// Sites where the user switched blocking off: one site per line in
/// `<config dir>/equis/shields-off.txt`.
fn disabled_sites_path() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("equis").join("shields-off.txt"))
}

/// Missing or unreadable file: none.
pub fn load_disabled_sites() -> Vec<String> {
    disabled_sites_path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .map(|text| {
            text.lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect()
        })
        .unwrap_or_default()
}

pub fn save_disabled_sites(sites: &[String]) -> std::io::Result<()> {
    let path = disabled_sites_path().ok_or_else(|| std::io::Error::other("no config directory"))?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut text = sites.join("\n");
    text.push('\n');
    std::fs::write(path, text)
}
