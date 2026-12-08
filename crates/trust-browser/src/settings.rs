//! User settings that survive a restart. Plain `key = value` lines in
//! `<config dir>/tRUST/settings.txt` (Windows: %APPDATA%\tRUST, Linux:
//! ~/.config/tRUST). Small on purpose: no parser dependency.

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
        Some(dirs::config_dir()?.join("tRUST").join("settings.txt"))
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
