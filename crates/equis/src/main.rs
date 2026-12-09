//! Equis: a privacy-first browser on the Servo engine with a Slint UI.
//!
//! * `ui/browser.slint`  - the window (compiled in by build.rs).
//! * `app.rs`            - start-up: Slint with wgpu, then Servo, wiring.
//! * `privacy.rs`        - filter engine + blocked count for the page.
//! * `webview/`          - Servo inside Slint, zero-copy GPU frames. From
//!   Slint's examples/servo (MIT, SixtyFPS GmbH); files we changed say
//!   "Equis: modified" at the top.

mod app;
mod privacy;
mod settings;
mod tabs;
mod webview;

// GL extension bindings used by the zero-copy texture sharing (webview/rendering_context).
#[cfg(any(target_os = "linux", target_os = "android", target_os = "windows"))]
mod gl_bindings {
    #![allow(unsafe_op_in_unsafe_fn, clippy::all)]
    include!(concat!(env!("OUT_DIR"), "/gl_bindings.rs"));
}

use std::path::PathBuf;

use anyhow::Result;
use url::Url;

slint::include_modules!();

/// The vendored webview module names the window type `MyApp`.
pub type MyApp = BrowserWindow;

pub struct Config {
    /// Folder with downloaded filter lists (`*.txt`).
    pub filters_dir: PathBuf,
    pub start_url: Url,
    /// `--render`: overrides the saved setting for this run only.
    pub render_mode: Option<settings::RenderMode>,
}

fn main() -> Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    // Before anything reads the settings or data folders.
    settings::migrate_from_old_name();
    app::run(parse_args())
}

const USAGE: &str = "usage: equis [--filters <dir>] [--render hardware|software] [url]";

/// `equis [--filters <dir>] [--render hardware|software] [url]`
fn parse_args() -> Config {
    let mut filters_dir = None;
    let mut render_mode = None;
    let mut start = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--filters" => filters_dir = args.next().map(PathBuf::from),
            "--render" => {
                render_mode = args.next().as_deref().and_then(settings::RenderMode::parse);
                if render_mode.is_none() {
                    eprintln!("{USAGE}");
                    std::process::exit(2);
                }
            }
            "-h" | "--help" => {
                println!("{USAGE}");
                std::process::exit(0);
            }
            other => start = Some(other.to_owned()),
        }
    }
    let filters_dir = filters_dir.unwrap_or_else(find_filters_dir);
    let start_url = equis_privacy::resolve_input(start.as_deref().unwrap_or("https://servo.org"));
    Config { filters_dir, start_url, render_mode }
}

/// Where the filter lists are, first match wins:
/// 1. `filters/cache` beside the executable (the portable CI zip);
/// 2. the user's data dir (`~/.local/share/equis/filters`,
///    `%APPDATA%\equis\filters`), for lists the user or the browser adds;
/// 3. on Linux, `$XDG_DATA_DIRS/equis/filters` (installed packages:
///    `/usr/share/equis/filters`);
/// 4. in debug builds only, the repository's `filters/cache`.
fn find_filters_dir() -> PathBuf {
    let mut candidates = Vec::new();
    if let Some(dir) = std::env::current_exe().ok().and_then(|exe| Some(exe.parent()?.to_owned())) {
        candidates.push(dir.join("filters/cache"));
    }
    if let Some(data) = dirs::data_dir() {
        candidates.push(data.join("equis/filters"));
    }
    #[cfg(target_os = "linux")]
    {
        let dirs = std::env::var("XDG_DATA_DIRS")
            .ok()
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
        candidates.extend(dirs.split(':').map(|d| PathBuf::from(d).join("equis/filters")));
    }
    #[cfg(debug_assertions)]
    candidates.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../filters/cache"));

    // A directory with at least one list; otherwise the first candidate, so the
    // "no filter lists" warning names a sensible place.
    let has_lists = |dir: &PathBuf| {
        std::fs::read_dir(dir).is_ok_and(|entries| {
            entries.flatten().any(|e| e.path().extension().is_some_and(|x| x == "txt"))
        })
    };
    candidates.iter().find(|d| has_lists(d)).or(candidates.first()).cloned().unwrap_or_default()
}
