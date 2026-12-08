//! tRUST: a privacy-first browser on the Servo engine.
//!
//! Layout of this crate:
//! * `main.rs`    - arguments, paths, start-up.
//! * `app.rs`     - the window and the winit event loop; routes input.
//! * `browser.rs` - two Servo webviews (UI toolbar + page), IPC, blocking.
//! * `keys.rs`    - winit keyboard events to Servo keyboard events.
//!
//! Only `app.rs`, `browser.rs` and `keys.rs` use Servo's API. Lines that do
//! are marked `SERVO-API`: when Servo is upgraded, those are what to check.

mod app;
mod browser;
mod keys;

use std::path::PathBuf;

use anyhow::{Context, Result};
use url::Url;

pub struct Config {
    /// Folder holding `index.html` of the browser UI.
    pub ui_dir: PathBuf,
    /// Folder with downloaded filter lists (`*.txt`).
    pub filters_dir: PathBuf,
    pub start_url: Url,
}

fn main() -> Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    let config = parse_args()?;
    log::info!("UI from {}", config.ui_dir.display());
    app::run(config)
}

/// `trust [--ui <dir>] [--filters <dir>] [url]`
///
/// Defaults look next to the executable first (a downloaded build ships
/// `ui/` and `filters/` beside `trust(.exe)`), then in the repository.
fn parse_args() -> Result<Config> {
    let mut ui_dir = None;
    let mut filters_dir = None;
    let mut start = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--ui" => ui_dir = args.next().map(PathBuf::from),
            "--filters" => filters_dir = args.next().map(PathBuf::from),
            "-h" | "--help" => {
                println!("usage: trust [--ui <dir>] [--filters <dir>] [url]");
                std::process::exit(0);
            }
            other => start = Some(other.to_owned()),
        }
    }
    let ui_dir = match ui_dir {
        Some(dir) => dir,
        None => find_dir("ui").context("cannot find the ui/ folder; pass --ui <dir>")?,
    };
    let filters_dir = filters_dir
        .or_else(|| find_dir("filters/cache"))
        .unwrap_or_else(|| PathBuf::from("filters/cache"));
    let start_url = trust_privacy::resolve_input(start.as_deref().unwrap_or("https://servo.org"));
    // `absolute`, not `canonicalize`: on Windows the latter gives \\?\C:\ paths,
    // which do not convert to a clean file:// URL.
    Ok(Config { ui_dir: std::path::absolute(ui_dir)?, filters_dir, start_url })
}

fn find_dir(name: &str) -> Option<PathBuf> {
    let beside_exe = std::env::current_exe().ok()?.parent()?.join(name);
    let in_repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..").join(name);
    [beside_exe, in_repo].into_iter().find(|p| p.is_dir())
}
